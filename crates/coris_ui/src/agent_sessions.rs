//! Agent sessions in the window (`027`): the registry, one process per agent,
//! and each session's mirror of its transcript, review and composer.
//!
//! The logic lives in `coris_agent`: the driver owns the protocol and the
//! transcript, this entity only mirrors its events (coalesced per frame),
//! keeps the user's per-session state (draft, scroll, expanded rows) and
//! forwards the user's actions. Reads and writes the agent asks for go to
//! the editor through [`AgentSessionsEvent`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use coris_agent::permissions::Policy;
use coris_agent::{
    AgentDefinition, AgentEvent, AgentProcess, Change, Command, CommandLookup, Conversation, Entry,
    ListedSession, PermissionKind, PermissionOptionKind, PermissionState, ProcessEvent, QuotaPool,
    Registry, RequestId, ReviewStore, RunMode, SavedSession, SessionEvent, SessionId, SessionInfo,
    SessionState, SessionWorkdir, Spawn, builtin_agents, now_millis,
};
use coris_settings::AgentSettings;
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::notification::Notification;
use gpui_kit::{
    Context, Entity, EventEmitter, FollowMode, ListAlignment, ListState, ScrollHandle, px,
};

/// What the window must do for the sessions: the agent's reads and writes go
/// through the editor's buffers (R4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSessionsEvent {
    Read {
        agent: String,
        request: RequestId,
        path: PathBuf,
    },
    Write {
        agent: String,
        request: RequestId,
        path: PathBuf,
        text: String,
    },
    /// A file an agent changed: a clean open tab reloads.
    FileChanged(PathBuf),
    /// A permission request arrived for a session no pane shows (US3.6).
    PermissionElsewhere(SessionId),
    /// The user answered "Allow always" to a command (`015` R9).
    AllowedAlways { folder: PathBuf, command: String },
    /// A session's state changed, each change on its own, for the system
    /// notifications (`014` R9).
    StateChanged {
        id: SessionId,
        prev: SessionState,
        next: SessionState,
    },
}

/// How processes start: the real adapter, or the scripted fake in tests.
pub enum Starter {
    Real,
    #[cfg(test)]
    Fake(Rc<dyn Fn(&AgentDefinition) -> coris_agent::testing::Script>),
}

/// The pinned `npm install` of a built-in; replaced in tests.
pub type Installer = Rc<dyn Fn(&coris_agent::InstallRecipe, &Path, &str) -> Command>;

/// What the New session dialog asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSession {
    pub agent_id: String,
    pub folder: PathBuf,
    pub workdir: SessionWorkdir,
    pub run_mode: RunMode,
    pub task: String,
}

/// One session as the window shows it.
pub struct SessionView {
    pub info: SessionInfo,
    pub conversation: Conversation,
    pub review: ReviewStore,
    /// Where the driver's entry 0 sits in `conversation`: a session reopened
    /// after a restore or a crash continues after the entries it had.
    base: usize,
    /// The latest turn; its changes are the ones Review shows.
    pub turn: u32,
    pub composer: Entity<TextareaState>,
    pub list: ListState,
    /// Entries the user expanded (thoughts, tool output).
    pub expanded: BTreeSet<usize>,
    /// Tool call groups the user opened, by the index of their first call
    /// (`Main.dc.html` @ `33b7fe5`).
    pub groups: BTreeSet<usize>,
    pub running_since: Option<Instant>,
    /// The user confirmed a mode that skips permissions (R6).
    pub skip_confirmed: bool,
    /// The composer popup that is open, if any.
    pub menu: Option<crate::composer::ComposerMenu>,
    /// The outcome line of the latest review decision ("Kept", "Rejected 2
    /// of 5 hunks"), per turn.
    pub review_outcome: BTreeMap<u32, String>,
    /// The composer's row cap, from the chat's height (`COMPOSER_MAX_SHARE`).
    pub composer_rows: usize,
    /// The highlighted row of the commands menu, and its scroll.
    pub command_pick: usize,
    pub command_scroll: ScrollHandle,
}

impl SessionView {
    fn new(info: SessionInfo, entries: Vec<Entry>, composer: Entity<TextareaState>) -> Self {
        // One row more than the entries: the status line under them.
        let list = ListState::new(entries.len() + 1, ListAlignment::Top, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        let turn = entries
            .iter()
            .filter_map(|e| match e {
                Entry::TurnSummary { turn } => Some(*turn),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let base = entries.len();
        Self {
            info,
            conversation: Conversation::from_entries(entries),
            review: ReviewStore::default(),
            base,
            turn,
            composer,
            list,
            expanded: BTreeSet::new(),
            groups: BTreeSet::new(),
            running_since: None,
            skip_confirmed: false,
            menu: None,
            review_outcome: BTreeMap::new(),
            composer_rows: crate::theme::COMPOSER_MIN_ROWS,
            command_pick: 0,
            command_scroll: ScrollHandle::new(),
        }
    }

    /// The first pending permission request, oldest first.
    pub fn pending_request(&self) -> Option<&coris_agent::PermissionRequest> {
        self.conversation.oldest_pending()
    }

    /// Mirrors the driver's changes and keeps the list in step.
    /// The commands of pending requests these changes answer "Allow
    /// always" by the user (not by a policy).
    fn allowed_always(&self, changes: &[(Change, Entry)]) -> Vec<String> {
        changes
            .iter()
            .filter_map(|(change, entry)| match (change, entry) {
                (Change::Changed(i), Entry::Permission(p))
                    if p.kind == PermissionKind::Command
                        && p.reason.is_none()
                        && matches!(
                            p.state,
                            PermissionState::Decided {
                                kind: PermissionOptionKind::AllowAlways,
                                ..
                            }
                        )
                        && matches!(
                            self.conversation.entries().get(self.base.saturating_add(*i)),
                            Some(Entry::Permission(old)) if old.state == PermissionState::Pending
                        ) =>
                {
                    p.command.clone()
                }
                _ => None,
            })
            .collect()
    }

    fn mirror(&mut self, changes: Vec<(Change, Entry)>) -> bool {
        let before = self.conversation.entries().len();
        let mut changed = Vec::new();
        let mut asked = false;
        for (change, entry) in changes {
            if let Entry::Permission(request) = &entry
                && request.state == PermissionState::Pending
                && matches!(change, Change::Appended(_))
            {
                asked = true;
            }
            let change = match change {
                Change::Appended(i) => Change::Appended(self.base.saturating_add(i)),
                Change::Changed(i) => Change::Changed(self.base.saturating_add(i)),
            };
            if let Change::Changed(i) = change
                && i < before
            {
                changed.push(i);
            }
            self.conversation.mirror(change, entry);
        }
        let after = self.conversation.entries().len();
        for i in changed {
            self.list.splice(i..i + 1, 1);
        }
        if after > before {
            self.list.splice(before..before, after - before);
        }
        self.redraw_status();
        asked
    }

    /// Redraws the status line row, which follows the last entry.
    pub fn redraw_status(&self) {
        let at = self.conversation.entries().len();
        self.list.splice(at..at + 1, 1);
    }

    /// The driver starts a new copy of the transcript (a new process or a
    /// reopen): its entries continue after the current ones.
    fn rebase(&mut self) {
        self.base = self.conversation.entries().len();
    }
}

pub struct AgentSessions {
    registry: Registry,
    /// Invalid `agents` entries, for the settings banner (US6.5).
    pub registry_errors: Vec<String>,
    user_agents: BTreeMap<String, AgentSettings>,
    env: Vec<(OsString, OsString)>,
    agents_dir: PathBuf,
    processes: HashMap<String, (AgentProcess, u64)>,
    generation: u64,
    /// Agents whose process has been starting for more than 20 s.
    pub still_starting: BTreeSet<String>,
    pub starter: Starter,
    pub installer: Installer,
    sessions: Vec<SessionView>,
    selected: Option<SessionId>,
    /// Sessions to save, by the debounced save.
    dirty: BTreeSet<SessionId>,
    /// Sessions removed from the list, to delete from the database.
    removed: Vec<SessionId>,
    /// What running agents answered to `session/list`, by agent and
    /// folder (FR-020).
    listed: BTreeMap<(String, PathBuf), Vec<ListedSession>>,
    /// The last quota snapshot of each agent and when it came, in Unix
    /// milliseconds (FR-022). Kept while Coris runs.
    quota: BTreeMap<String, (Vec<QuotaPool>, u64)>,
    /// What each workspace folder's sessions are decided with (`015` R2);
    /// a folder missing here asks for everything.
    policies: BTreeMap<PathBuf, Policy>,
}

impl EventEmitter<AgentSessionsEvent> for AgentSessions {}

impl AgentSessions {
    pub fn new(
        user_agents: BTreeMap<String, AgentSettings>,
        env: Vec<(OsString, OsString)>,
        agents_dir: PathBuf,
    ) -> Self {
        let mut this = Self {
            registry: <Registry as Default>::default(),
            registry_errors: Vec::new(),
            user_agents,
            env,
            agents_dir,
            processes: HashMap::new(),
            generation: 0,
            still_starting: BTreeSet::new(),
            starter: Starter::Real,
            installer: Rc::new(coris_agent::install_command),
            sessions: Vec::new(),
            selected: None,
            dirty: BTreeSet::new(),
            removed: Vec::new(),
            listed: BTreeMap::new(),
            quota: BTreeMap::new(),
            policies: BTreeMap::new(),
        };
        this.rebuild_registry();
        this
    }

    /// Looks the agents up again: after a settings reload, an install, or
    /// once the login environment is known. File checks only (FR-002).
    pub fn rebuild_registry(&mut self) {
        let lookup = CommandLookup::new(&self.env, self.agents_dir.clone());
        let user = self
            .user_agents
            .iter()
            .map(|(id, a)| user_definition(id, a))
            .collect();
        let (registry, errors) = Registry::new(builtin_agents(), user, &lookup);
        self.registry = registry;
        self.registry_errors = errors.iter().map(|e| e.to_string()).collect();
    }

    pub fn set_user_agents(&mut self, agents: BTreeMap<String, AgentSettings>) {
        if agents != self.user_agents {
            self.user_agents = agents;
            self.rebuild_registry();
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    pub fn set_env(&mut self, env: Vec<(OsString, OsString)>) {
        self.env = env;
        self.rebuild_registry();
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn sessions(&self) -> &[SessionView] {
        &self.sessions
    }

    /// Replaces the folders' policies and sends them to every session, so
    /// the next request of a running session follows (US4.7).
    pub fn set_policies(&mut self, policies: BTreeMap<PathBuf, Policy>) {
        self.policies = policies;
        for session in &self.sessions {
            self.send_policy(&session.info);
        }
    }

    fn send_policy(&self, info: &SessionInfo) {
        if info.run_mode != RunMode::Chat {
            return;
        }
        let Some((process, _)) = self.processes.get(&info.agent_id) else {
            return;
        };
        let mut policy = self.policies.get(&info.folder).cloned().unwrap_or_default();
        let dir = info.workdir.dir();
        policy.workdir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        process.set_policy(&info.id, policy);
    }

    pub fn session(&self, id: &SessionId) -> Option<&SessionView> {
        self.sessions.iter().find(|s| s.info.id == *id)
    }

    pub fn session_mut(&mut self, id: &SessionId) -> Option<&mut SessionView> {
        self.sessions.iter_mut().find(|s| s.info.id == *id)
    }

    pub fn selected_id(&self) -> Option<&SessionId> {
        self.selected.as_ref()
    }

    pub fn selected(&self) -> Option<&SessionView> {
        self.selected.as_ref().and_then(|id| self.session(id))
    }

    /// Selects a session; a closed one, opened from the history, comes
    /// back to the sidebar.
    pub fn select(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        if session.info.closed {
            session.info.closed = false;
            self.dirty.insert(id.clone());
        }
        self.selected = Some(id.clone());
        cx.notify();
    }

    /// Makes `id` the selected session as it is: a pane of the split may
    /// show a closed or removed session, or none (`011`).
    pub fn set_selected(&mut self, id: Option<SessionId>, cx: &mut Context<Self>) {
        self.selected = id;
        cx.notify();
    }

    /// The newest session in the sidebar, to select when the selected one
    /// leaves it.
    pub(crate) fn last_open(&self) -> Option<SessionId> {
        self.sessions
            .iter()
            .rev()
            .find(|s| !s.info.closed)
            .map(|s| s.info.id.clone())
    }

    /// Sessions with a turn in progress or still starting (title bar).
    pub fn running_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| s.info.state.is_live_turn() || s.info.state == SessionState::Starting)
            .count()
    }

    /// Pending permission requests across the sessions (title bar).
    pub fn approval_count(&self) -> usize {
        self.sessions
            .iter()
            .map(|s| s.conversation.pending_permissions())
            .sum()
    }

    /// Sessions whose agent process runs and has not ended, for the quit
    /// confirmation.
    pub fn live_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| s.info.connected && !s.info.state.is_ended())
            .filter(|s| s.info.run_mode == RunMode::Chat)
            .count()
    }

    /// The oldest session waiting for a decision.
    pub fn oldest_waiting(&self) -> Option<&SessionId> {
        self.sessions
            .iter()
            .filter_map(|s| s.pending_request().map(|r| (r.id, &s.info.id)))
            .min_by_key(|(request, _)| *request)
            .map(|(_, id)| id)
    }

    /// Starts a session: its agent's process on first use, then
    /// `session/new` and the task as the first prompt. A terminal session
    /// only gets its row; the window opens the terminal.
    pub fn start(
        &mut self,
        start: StartSession,
        composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let entry = self
            .registry
            .get(&start.agent_id)
            .ok_or_else(|| format!("unknown agent: {}", start.agent_id))?
            .clone();
        let id = SessionId::new();
        let title = title_of(&start.task);
        let info = SessionInfo {
            id: id.clone(),
            agent_id: entry.definition.id.clone(),
            agent_name: entry.definition.name.clone(),
            folder: start.folder.clone(),
            workdir: start.workdir.clone(),
            run_mode: start.run_mode,
            title,
            created_at: now_millis(),
            state: match start.run_mode {
                RunMode::Chat => SessionState::Starting,
                RunMode::Terminal => SessionState::Running,
            },
            connected: start.run_mode == RunMode::Chat,
            agent_session_id: None,
            changes: Default::default(),
            modes: Default::default(),
            config: Vec::new(),
            usage: Default::default(),
            closed: false,
            commands: Vec::new(),
        };
        if start.run_mode == RunMode::Chat {
            self.ensure_process(&entry.definition.id, start.workdir.dir(), cx)?;
        }
        self.sessions
            .push(SessionView::new(info, Vec::new(), composer));
        self.selected = Some(id.clone());
        if start.run_mode == RunMode::Chat {
            let process = &self.processes[&entry.definition.id].0;
            process.open(id.clone(), start.workdir.dir().to_path_buf(), None);
            if let Some(session) = self.session(&id) {
                self.send_policy(&session.info);
            }
            let task = start.task.trim();
            if !task.is_empty() {
                process.prompt(&id, task.to_owned());
            }
        }
        self.dirty.insert(id.clone());
        cx.notify();
        Ok(id)
    }

    /// Starts the agent's process unless it runs.
    fn ensure_process(
        &mut self,
        agent_id: &str,
        cwd: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self
            .processes
            .get(agent_id)
            .is_some_and(|(p, _)| p.is_running())
        {
            return Ok(());
        }
        self.processes.remove(agent_id);
        let entry = self
            .registry
            .get(agent_id)
            .ok_or_else(|| format!("unknown agent: {agent_id}"))?;
        let (process, events) = match &self.starter {
            Starter::Real => {
                let command = entry
                    .acp()
                    .ok_or_else(|| format!("{} has no ACP adapter", entry.definition.name))?
                    .clone();
                AgentProcess::start(Spawn {
                    agent: entry.definition.clone(),
                    command,
                    env: self.env.clone(),
                    cwd: cwd.to_path_buf(),
                })
            }
            #[cfg(test)]
            Starter::Fake(script) => {
                AgentProcess::in_process(entry.definition.clone(), script(&entry.definition))
            }
        };
        self.generation += 1;
        let generation = self.generation;
        self.processes
            .insert(agent_id.to_owned(), (process, generation));
        self.pump(agent_id.to_owned(), generation, events, cx);
        Ok(())
    }

    /// Drains a process's events on the foreground, a batch per wake-up so
    /// a burst of chunks costs one frame.
    fn pump(
        &self,
        agent: String,
        generation: u64,
        mut events: UnboundedReceiver<AgentEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(first) = events.next().await {
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let alive = this.update(cx, |this, cx| {
                    for event in batch {
                        this.on_event(&agent, generation, event, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_event(
        &mut self,
        agent: &str,
        generation: u64,
        event: AgentEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentEvent::Process(event) => {
                let current = self
                    .processes
                    .get(agent)
                    .is_some_and(|(_, g)| *g == generation);
                if !current {
                    return;
                }
                match event {
                    ProcessEvent::Starting => {}
                    ProcessEvent::Ready => {
                        self.still_starting.remove(agent);
                    }
                    ProcessEvent::StillStarting => {
                        self.still_starting.insert(agent.to_owned());
                    }
                    ProcessEvent::Stopped { .. } | ProcessEvent::Crashed { .. } => {
                        self.still_starting.remove(agent);
                        self.processes.remove(agent);
                    }
                }
            }
            AgentEvent::Session { session, event } => {
                self.on_session_event(agent, &session, event, cx)
            }
            AgentEvent::Listed { cwd, sessions } => {
                self.listed.insert((agent.to_owned(), cwd), sessions);
            }
            AgentEvent::Quota(pools) => {
                self.quota.insert(agent.to_owned(), (pools, now_millis()));
            }
        }
    }

    fn on_session_event(
        &mut self,
        agent: &str,
        id: &SessionId,
        event: SessionEvent,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected.as_ref() == Some(id);
        let Some(session) = self.sessions.iter_mut().find(|s| s.info.id == *id) else {
            return;
        };
        match event {
            SessionEvent::State(state) => {
                if state.is_live_turn() && session.running_since.is_none() {
                    session.running_since = Some(Instant::now());
                } else if !state.is_live_turn() {
                    session.running_since = None;
                }
                session.redraw_status();
                let turn_ended = session.info.state.is_live_turn() && !state.is_live_turn();
                if turn_ended || state.is_ended() {
                    self.dirty.insert(id.clone());
                }
                let prev = std::mem::replace(&mut session.info.state, state.clone());
                cx.emit(AgentSessionsEvent::StateChanged {
                    id: id.clone(),
                    prev,
                    next: state,
                });
            }
            SessionEvent::Connected(connected) => session.info.connected = connected,
            SessionEvent::Conversation(changes) => {
                let always = session.allowed_always(&changes);
                if session.mirror(changes) && !selected {
                    cx.emit(AgentSessionsEvent::PermissionElsewhere(id.clone()));
                }
                for command in always {
                    cx.emit(AgentSessionsEvent::AllowedAlways {
                        folder: session.info.folder.clone(),
                        command,
                    });
                }
            }
            SessionEvent::Modes(modes) => session.info.modes = modes,
            SessionEvent::Config(config) => session.info.config = config,
            SessionEvent::FileReadRequested { request, path } => {
                cx.emit(AgentSessionsEvent::Read {
                    agent: agent.to_owned(),
                    request,
                    path,
                });
            }
            SessionEvent::FileWriteRequested {
                request,
                path,
                text,
            } => {
                cx.emit(AgentSessionsEvent::Write {
                    agent: agent.to_owned(),
                    request,
                    path,
                    text,
                });
            }
            SessionEvent::FileChanged {
                turn,
                path,
                before,
                after,
                source,
            } => {
                session
                    .review
                    .record(turn, &path, before.as_deref(), after.as_deref(), source);
                session.info.changes = session.review.tally();
                cx.emit(AgentSessionsEvent::FileChanged(path));
            }
            SessionEvent::Usage(usage) => {
                let mine = &mut session.info.usage;
                if usage.context.is_some() {
                    mine.context = usage.context;
                }
                if usage.tokens.is_some() {
                    mine.tokens = usage.tokens;
                }
                if usage.cost.is_some() {
                    mine.cost = usage.cost;
                }
                if usage.spent.is_some() {
                    mine.spent = usage.spent;
                }
            }
            SessionEvent::AgentSessionId(agent_id) => {
                session.info.agent_session_id = Some(agent_id);
                self.dirty.insert(id.clone());
            }
            SessionEvent::Title(title) => {
                session.info.title = title;
                self.dirty.insert(id.clone());
            }
            SessionEvent::Commands(commands) => {
                session.info.commands = commands;
                self.dirty.insert(id.clone());
            }
            SessionEvent::TurnStarted(turn) => {
                // A new prompt: unreviewed changes of earlier turns are kept
                // as they are (US3a.7).
                for earlier in session.review.turns() {
                    if earlier < turn {
                        session.review.close_turn(earlier);
                    }
                }
                session.turn = turn;
            }
            SessionEvent::Ended { reason } => {
                let next = match reason {
                    Some(reason) => SessionState::Failed { reason },
                    None => SessionState::Done,
                };
                let prev = std::mem::replace(&mut session.info.state, next.clone());
                cx.emit(AgentSessionsEvent::StateChanged {
                    id: id.clone(),
                    prev,
                    next,
                });
                session.running_since = None;
                session.redraw_status();
                self.dirty.insert(id.clone());
            }
        }
    }

    /// Sends the user's message: on a disconnected or restored session it
    /// first reopens the agent's session (R7), then prompts.
    pub fn send(
        &mut self,
        id: &SessionId,
        text: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.reconnect(id, false, cx)?;
        let session = self.session_mut(id).expect("checked by reconnect");
        // Until the agent titles it, a session without a task is named by
        // its first message.
        if [NEW_SESSION, UNTITLED].contains(&session.info.title.as_str()) {
            session.info.title = title_of(&text);
            self.dirty.insert(id.clone());
        }
        let agent = self
            .session(id)
            .expect("checked by reconnect")
            .info
            .agent_id
            .clone();
        self.processes[&agent].0.prompt(id, text);
        cx.notify();
        Ok(())
    }

    /// Reopens the agent's session when it is not open: after a restore, a
    /// crash, an idle stop or an end (`force` reopens even an open one).
    pub fn reconnect(
        &mut self,
        id: &SessionId,
        force: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(session) = self.session(id) else {
            return Err("no such session".into());
        };
        if session.info.run_mode != RunMode::Chat {
            return Err("this session runs in a terminal".into());
        }
        let agent = session.info.agent_id.clone();
        let dir = session.info.workdir.dir().to_path_buf();
        if !dir.is_dir() {
            return Err("worktree removed".into());
        }
        let needs_open = force
            || !session.info.connected
            || session.info.state.is_ended()
            || !self.processes.contains_key(&agent);
        if needs_open {
            self.ensure_process(&agent, &dir, cx)?;
            let session = self.session_mut(id).expect("looked up above");
            session.rebase();
            session.info.connected = true;
            session.info.state = SessionState::Starting;
            let resume = session.info.agent_session_id.clone();
            let turn = session.turn;
            // A session Coris has no copy of shows the agent's replay.
            let replay = session.conversation.entries().is_empty();
            self.processes[&agent]
                .0
                .open_after(id.clone(), dir, resume, turn, replay);
            if let Some(session) = self.session(id) {
                self.send_policy(&session.info);
            }
            cx.notify();
        }
        Ok(())
    }

    /// Asks every running agent for its sessions in `folders`; the answers
    /// arrive as [`AgentEvent::Listed`]. No process is started (FR-020).
    pub fn request_listings(&self, folders: &[PathBuf]) {
        for (process, _) in self.processes.values() {
            if process.is_running() {
                for folder in folders {
                    process.list_sessions(folder.clone());
                }
            }
        }
    }

    /// The agent's last quota snapshot and when it came (FR-022).
    pub fn quota(&self, agent_id: &str) -> Option<&(Vec<QuotaPool>, u64)> {
        self.quota.get(agent_id)
    }

    /// Asks a running agent for its quota again; no process is started.
    pub fn refresh_quota(&self, agent_id: &str) {
        if let Some((process, _)) = self.processes.get(agent_id)
            && process.is_running()
        {
            process.refresh_quota();
        }
    }

    /// The agent's process is running.
    pub fn is_running(&self, agent_id: &str) -> bool {
        self.processes
            .get(agent_id)
            .is_some_and(|(p, _)| p.is_running())
    }

    /// The sessions agents listed that Coris does not have yet, as
    /// `(agent id, folder, session)`.
    pub fn listed(&self) -> Vec<(String, PathBuf, ListedSession)> {
        let known: BTreeSet<(&str, &str)> = self
            .sessions
            .iter()
            .filter_map(|s| {
                Some((
                    s.info.agent_id.as_str(),
                    s.info.agent_session_id.as_deref()?,
                ))
            })
            .collect();
        self.listed
            .iter()
            .flat_map(|((agent, folder), sessions)| {
                sessions
                    .iter()
                    .filter(|l| !known.contains(&(agent.as_str(), l.agent_session_id.as_str())))
                    .map(|l| (agent.clone(), folder.clone(), l.clone()))
            })
            .collect()
    }

    /// Makes a session an agent listed into a Coris session under `folder`,
    /// selects it and opens it with its agent (US7.7).
    pub fn import(
        &mut self,
        agent_id: &str,
        folder: PathBuf,
        listed: ListedSession,
        composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let agent_name = self
            .registry
            .get(agent_id)
            .ok_or_else(|| format!("unknown agent: {agent_id}"))?
            .definition
            .name
            .clone();
        let id = SessionId::new();
        let info = SessionInfo {
            id: id.clone(),
            agent_id: agent_id.to_owned(),
            agent_name,
            folder,
            workdir: SessionWorkdir::Project(listed.cwd),
            run_mode: RunMode::Chat,
            title: listed.title.unwrap_or_else(|| UNTITLED.to_owned()),
            created_at: listed.updated_at.unwrap_or_else(now_millis),
            state: SessionState::Done,
            connected: false,
            agent_session_id: Some(listed.agent_session_id),
            changes: Default::default(),
            modes: Default::default(),
            config: Vec::new(),
            usage: Default::default(),
            closed: false,
            commands: Vec::new(),
        };
        self.sessions
            .push(SessionView::new(info, Vec::new(), composer));
        self.selected = Some(id.clone());
        self.dirty.insert(id.clone());
        self.reconnect(&id, false, cx)?;
        cx.notify();
        Ok(id)
    }

    fn process_of(&self, id: &SessionId) -> Option<&AgentProcess> {
        let session = self.session(id)?;
        self.processes.get(&session.info.agent_id).map(|(p, _)| p)
    }

    /// Stop: `session/cancel` (US5.1).
    pub fn cancel(&self, id: &SessionId) {
        if let Some(process) = self.process_of(id) {
            process.cancel(id);
        }
    }

    /// The user's decision on a permission request; only the request's own
    /// options are sent (the driver checks again).
    pub fn decide(&self, id: &SessionId, request: RequestId, option: &str) {
        let offered = self
            .session(id)
            .and_then(|s| s.conversation.permission(request))
            .is_some_and(|r| {
                r.state == PermissionState::Pending && r.options.iter().any(|o| o.id == option)
            });
        if offered && let Some(process) = self.process_of(id) {
            process.decide(id, request, option.to_owned());
        }
    }

    pub fn answer_read(&self, agent: &str, request: RequestId, text: Option<String>) {
        if let Some((process, _)) = self.processes.get(agent) {
            process.answer_read(request, text);
        }
    }

    pub fn answer_write(&self, agent: &str, request: RequestId, written: bool) {
        if let Some((process, _)) = self.processes.get(agent) {
            process.answer_write(request, written);
        }
    }

    /// Switches the session's mode. A session that is not open with the
    /// agent (restored, idle-stopped, crashed) is reopened first, without a
    /// prompt; the driver sends the mode once it is open. The menu shows the
    /// choice at once.
    pub fn set_mode(&mut self, id: &SessionId, mode: &str, cx: &mut Context<Self>) {
        if !self.ready_for_changes(id, cx) {
            return;
        }
        if let Some(s) = self.session_mut(id) {
            s.info.modes.current = Some(mode.to_owned());
        }
        if let Some(process) = self.process_of(id) {
            process.set_mode(id, mode.to_owned());
        }
        cx.notify();
    }

    /// Sets one of the agent's options, reopening the session as
    /// [`Self::set_mode`] does.
    pub fn set_config(
        &mut self,
        id: &SessionId,
        option: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.ready_for_changes(id, cx) {
            return;
        }
        if let Some(c) = self
            .session_mut(id)
            .and_then(|s| s.info.config.iter_mut().find(|c| c.id == option))
        {
            c.current = value.to_owned();
        }
        if let Some(process) = self.process_of(id) {
            process.set_config(id, option.to_owned(), value.to_owned());
        }
        cx.notify();
    }

    /// Opens the session with its agent when it is not open; false when it
    /// cannot be (a terminal session, a removed worktree).
    fn ready_for_changes(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let open = self
            .session(id)
            .is_some_and(|s| s.info.connected && !s.info.state.is_ended())
            && self.process_of(id).is_some();
        open || self.reconnect(id, false, cx).is_ok()
    }

    pub fn authenticate(&self, id: &SessionId, method: &str) {
        if let Some(process) = self.process_of(id) {
            process.authenticate(method.to_owned());
        }
    }

    /// End session: closes it on the agent's side; the row stays as Done.
    pub fn end(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(process) = self.process_of(id) {
            process.close(id);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.state = SessionState::Done;
            session.info.connected = false;
            session.running_since = None;
            session.redraw_status();
        }
        self.dirty.insert(id.clone());
        cx.notify();
    }

    /// A terminal session's program ended.
    pub fn terminal_ended(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(id) {
            session.info.state = SessionState::Done;
            self.dirty.insert(id.clone());
            cx.notify();
        }
    }

    /// Close session: leaves the sidebar, stays saved and in the history.
    /// A session still open with its agent is ended first; one in the
    /// middle of a turn is not closed.
    pub fn close(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        if session.info.state.is_live_turn() {
            return;
        }
        if !session.info.state.is_ended() {
            self.end(id, cx);
        }
        if let Some(session) = self.session_mut(id) {
            session.info.closed = true;
            session.menu = None;
        }
        if self.selected.as_ref() == Some(id) {
            self.selected = self.last_open();
        }
        self.dirty.insert(id.clone());
        cx.notify();
    }

    /// Delete session (ended sessions): gone with its saved chat.
    pub fn delete(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.sessions.retain(|s| s.info.id != *id);
        if self.selected.as_ref() == Some(id) {
            self.selected = self.last_open();
        }
        self.dirty.remove(id);
        self.removed.push(id.clone());
        cx.notify();
    }

    /// Stops the processes idle for `limit` whose agent can reload its
    /// sessions; their sessions reconnect on the next message (US5.10).
    pub fn stop_idle(&mut self, limit: Duration, cx: &mut Context<Self>) {
        let idle: Vec<String> = self
            .processes
            .iter()
            .filter(|(_, (p, _))| p.idle_for() >= limit)
            .map(|(agent, _)| agent.clone())
            .collect();
        for agent in idle {
            if let Some((process, _)) = self.processes.remove(&agent) {
                process.stop_idle();
            }
            for session in self
                .sessions
                .iter_mut()
                .filter(|s| s.info.agent_id == agent)
            {
                session.info.connected = false;
            }
        }
        cx.notify();
    }

    /// Quit: every process gets the stop sequence.
    pub fn shutdown_all(&mut self) {
        for (_, (process, _)) in self.processes.drain() {
            process.shutdown();
        }
    }

    /// The redacted traffic of a session's agent process (R16).
    pub fn traffic(&self, id: &SessionId) -> Vec<String> {
        self.process_of(id).map(|p| p.traffic()).unwrap_or_default()
    }

    /// The sessions changed since the last call, as `(id, position, json)`,
    /// and the ids removed from the list.
    pub fn take_dirty(&mut self) -> (Vec<(String, i64, String)>, Vec<String>) {
        let dirty = std::mem::take(&mut self.dirty);
        let saved = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| dirty.contains(&s.info.id))
            .map(|(position, s)| {
                let saved = SavedSession::from_live(&s.info, &s.conversation, &s.review);
                (s.info.id.0.clone(), position as i64, saved.to_json())
            })
            .collect();
        let removed = std::mem::take(&mut self.removed)
            .into_iter()
            .map(|id| id.0)
            .collect();
        (saved, removed)
    }

    /// Marks every session for saving (at quit).
    pub fn mark_all_dirty(&mut self) {
        self.dirty = self.sessions.iter().map(|s| s.info.id.clone()).collect();
    }

    pub fn has_dirty(&self) -> bool {
        !self.dirty.is_empty() || !self.removed.is_empty()
    }

    /// Restores saved sessions as Done, shown from the saved copy without
    /// contacting an agent (SC-011). Unreadable ones are skipped.
    pub fn restore(
        &mut self,
        saved: Vec<(String, String)>,
        mut composer: impl FnMut() -> Entity<TextareaState>,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for (id, json) in saved {
            match SavedSession::from_json(&json) {
                Ok(saved) => {
                    let mut view = SessionView::new(saved.info, saved.entries, composer());
                    view.review = saved.review;
                    view.info.connected = false;
                    self.sessions.push(view);
                }
                Err(e) => errors.push(format!("session {id}: {e}")),
            }
        }
        if self.selected.is_none() {
            self.selected = self.last_open();
        }
        errors
    }

    /// The pinned install of a built-in, to run on the background
    /// executor: `Err` holds the last lines of npm's output.
    pub fn install_job(
        &self,
        id: &str,
    ) -> Option<impl std::future::Future<Output = Result<(), String>> + Send + 'static> {
        let recipe = self.registry.get(id)?.definition.install.clone()?;
        let command = (self.installer)(&recipe, &self.agents_dir, id);
        let env = self.env.clone();
        let dir = self.agents_dir.join(id);
        Some(async move {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let output = std::process::Command::new(&command.program)
                .args(&command.args)
                .env_clear()
                .envs(env)
                .current_dir(&dir)
                .stdin(std::process::Stdio::null())
                .output()
                .map_err(|e| format!("{}: {e}", command.program))?;
            if output.status.success() {
                return Ok(());
            }
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            let tail = lines[lines.len().saturating_sub(6)..].join("\n");
            Err(if tail.is_empty() {
                format!("npm exited with {}", output.status)
            } else {
                tail
            })
        })
    }

    pub(crate) fn mark_dirty(&mut self, id: &SessionId) {
        self.dirty.insert(id.clone());
    }
}

/// The title of a listed session the agent gave none.
pub const UNTITLED: &str = "Untitled session";

/// The title of a session started without a task.
pub const NEW_SESSION: &str = "New session";

/// A user `agents.<id>` entry as an agent definition.
fn user_definition(id: &str, agent: &AgentSettings) -> AgentDefinition {
    let command = |c: &coris_settings::CommandSettings| Command {
        program: c.program.clone(),
        args: c.args.clone(),
    };
    AgentDefinition {
        id: id.to_owned(),
        name: agent.name.clone(),
        acp: agent.acp.as_ref().map(command),
        cli: agent.cli.as_ref().map(command),
        env: agent.env.clone(),
        install: None,
    }
}

/// The row's title: the task's first line, shortened; "New session" when
/// there is no task.
pub fn title_of(task: &str) -> String {
    let line = task.lines().map(str::trim).find(|l| !l.is_empty());
    match line {
        None => NEW_SESSION.into(),
        Some(line) if line.chars().count() > 60 => {
            let cut: String = line.chars().take(59).collect();
            format!("{}\u{2026}", cut.trim_end())
        }
        Some(line) => line.to_owned(),
    }
}

/// "45s", "4m 5s", "1h 5m 3s": how long a turn has run.
pub fn elapsed(since: Instant) -> String {
    duration_text(since.elapsed().as_secs())
}

fn duration_text(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    match secs {
        0..60 => format!("{s}s"),
        60..3600 => format!("{m}m {s}s"),
        _ => format!("{h}h {m}m {s}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_time_shows_the_seconds_after_minutes_and_hours() {
        assert_eq!(duration_text(45), "45s");
        assert_eq!(duration_text(65), "1m 5s");
        assert_eq!(duration_text(3600 + 5 * 60 + 3), "1h 5m 3s");
    }

    #[test]
    fn titles_come_from_the_first_line_of_the_task() {
        assert_eq!(title_of(""), "New session");
        assert_eq!(title_of("\n  Fix the bug\nmore"), "Fix the bug");
        let long = "a".repeat(80);
        let title = title_of(&long);
        assert_eq!(title.chars().count(), 60);
        assert!(title.ends_with('\u{2026}'));
    }

    #[test]
    fn user_entries_become_definitions_without_an_install() {
        let settings = AgentSettings {
            name: "Mine".into(),
            acp: Some(coris_settings::CommandSettings {
                program: "/bin/mine".into(),
                args: vec!["--acp".into()],
            }),
            cli: None,
            env: BTreeMap::from([("A".into(), "1".into())]),
        };
        let def = user_definition("mine", &settings);
        assert_eq!(def.id, "mine");
        assert_eq!(def.acp.unwrap().args, ["--acp"]);
        assert!(def.install.is_none());
        assert_eq!(def.env["A"], "1");
    }
}

/// How long a burst of changes waits before it is saved.
const SAVE_DELAY: Duration = Duration::from_millis(800);
/// How often idle agents are looked at, and how long they may idle (US5.10).
const IDLE_CHECK: Duration = Duration::from_secs(60);
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);

impl crate::Shell {
    /// Sends the staged changes of a repository to the selected session,
    /// when it works in that repository's folder, asking for a commit
    /// message; the turn shows in the chat like any other (`004` FR-014).
    pub(crate) fn ask_for_message(
        &mut self,
        ask: &crate::git_panel::AskForMessage,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let session = self
            .agents
            .read(cx)
            .selected()
            .filter(|s| s.info.folder == ask.folder)
            .map(|s| (s.info.id.clone(), s.conversation.entries().len()));
        let Some((id, from)) = session else {
            let text = format!("Select a session in {} to write the message", ask.name);
            window.push_notification(Notification::warning(text), cx);
            return;
        };
        let prompt = coris_agent::commit_message_prompt(&ask.patch);
        let sent = self
            .agents
            .update(cx, |agents, cx| agents.send(&id, prompt, cx));
        match sent {
            Ok(()) => self.asked_message = Some((id, ask.root.clone(), from)),
            Err(error) => window.push_notification(Notification::warning(error), cx),
        }
    }

    /// Fills the commit field once the asked session's turn has ended.
    fn take_asked_message(&mut self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        let Some((id, root, from)) = &self.asked_message else {
            return;
        };
        let reply = match self.agents.read(cx).session(id) {
            Some(session) => {
                let entries = session.conversation.entries();
                match coris_agent::commit_message_reply(entries.get(*from..).unwrap_or_default()) {
                    Some(reply) => reply,
                    None => return,
                }
            }
            None => String::new(),
        };
        let root = root.clone();
        self.asked_message = None;
        if !reply.is_empty() {
            self.git
                .update(cx, |git, cx| git.fill_message(&root, &reply, window, cx));
        }
    }

    /// The sessions entity, the editor bridge, the restore and the timers.
    pub(crate) fn init_agents(
        agents: &Entity<AgentSessions>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(agents, window, Self::on_agent_event)
            .detach();
        cx.observe(agents, |this, _, cx| {
            this.schedule_save(cx);
            this.save_split_on_focus_change(cx);
            cx.notify();
        })
        .detach();
        cx.observe_in(agents, window, |this, _, window, cx| {
            this.take_asked_message(window, cx)
        })
        .detach();
        #[cfg(not(test))]
        {
            // The login shell runs once, off the foreground (R13).
            let task = cx
                .background_executor()
                .spawn(async { coris_terminal::login_environment().to_vec() });
            let agents = agents.downgrade();
            cx.spawn(async move |_, cx| {
                let env = task.await;
                agents
                    .update(cx, |agents, cx| {
                        agents.set_env(env);
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
        }
        // The clocks of running turns (status line, sidebar) count every
        // second. The sessions entity is notified, not only the window:
        // the chat's rows are kept while nothing they read changes.
        let running = agents.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticked = running.update(cx, |agents, cx| {
                    let mut tick = false;
                    for s in &agents.sessions {
                        if s.running_since.is_some() {
                            s.redraw_status();
                            tick = true;
                        }
                    }
                    if tick {
                        cx.notify();
                    }
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
        .detach();
        let agents = agents.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(IDLE_CHECK).await;
                if agents
                    .update(cx, |agents, cx| agents.stop_idle(IDLE_LIMIT, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// The environment agents are looked up in before the login shell has
    /// answered; in tests, an empty `PATH` so no real agent is found.
    pub(crate) fn initial_agent_env() -> Vec<(OsString, OsString)> {
        if cfg!(test) {
            vec![("PATH".into(), "".into())]
        } else {
            std::env::vars_os().collect()
        }
    }

    /// Lists the saved sessions of the open workspace, shown as Done; not
    /// when Restore sessions is off, which keeps them saved (`014` R11).
    pub(crate) fn restore_sessions(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.resolve(None).startup.restore_sessions {
            return;
        }
        let Some(key) = self.workspace.key() else {
            return;
        };
        let saved = self.state.load_sessions(&key).unwrap_or_default();
        if saved.is_empty() {
            return;
        }
        let names: Vec<String> = saved
            .iter()
            .map(|(_, json)| {
                SavedSession::from_json(json)
                    .map(|s| s.info.agent_name)
                    .unwrap_or_default()
            })
            .collect();
        let mut composers: Vec<Entity<TextareaState>> = names
            .iter()
            .map(|name| self.new_composer(name, window, cx))
            .collect();
        composers.reverse();
        let errors = self.agents.update(cx, |agents, _| {
            agents.restore(saved, || composers.pop().expect("one composer per session"))
        });
        self.notices.extend(errors);
    }

    /// A composer for one session: ⏎ sends, ⇧⏎ adds a line (R15).
    pub(crate) fn new_composer(
        &mut self,
        agent_name: &str,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        use gpui_kit::AppContext as _;
        use gpui_kit::component::input::InputEvent;
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(format!("Ask {agent_name}"))
                // The chat raises the cap once it knows its height.
                .auto_grow(
                    crate::theme::COMPOSER_MIN_ROWS,
                    crate::theme::COMPOSER_MIN_ROWS,
                )
                .submit_on_enter(true)
        });
        cx.subscribe_in(
            &composer,
            window,
            |this, composer, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => {
                    this.send_from(composer, window, cx);
                }
                InputEvent::Change => this.composer_changed(composer, cx),
                _ => {}
            },
        )
        .detach();
        composer
    }

    /// Sends the composer's text to its session.
    pub(crate) fn send_from(
        &mut self,
        composer: &Entity<TextareaState>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let text = composer.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let found = self
            .agents
            .read(cx)
            .sessions()
            .iter()
            .find(|s| s.composer == *composer)
            .map(|s| (s.info.id.clone(), s.info.state.clone()));
        let Some((id, state)) = found else { return };
        // While a turn runs, Send is Stop. A prompt sent while the session
        // opens is queued by the driver.
        if state.is_live_turn() {
            return;
        }
        let result = self
            .agents
            .update(cx, |agents, cx| agents.send(&id, text, cx));
        match result {
            Ok(()) => composer.update(cx, |c, cx| c.set_value("", window, cx)),
            Err(message) => window.push_notification(Notification::warning(message), cx),
        }
    }

    fn on_agent_event(
        &mut self,
        _: &Entity<AgentSessions>,
        event: &AgentSessionsEvent,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentSessionsEvent::StateChanged { id, prev, next } => {
                self.notify_state_change(id, prev, next, window, cx)
            }
            AgentSessionsEvent::Read {
                agent,
                request,
                path,
            } => {
                // The unsaved text of an open buffer, else the disk (R4).
                let editors = self.editors.read(cx);
                let text = editors
                    .find(path)
                    .filter(|id| editors.is_modified(*id))
                    .and_then(|id| editors.text(id, cx));
                self.agents.read(cx).answer_read(agent, *request, text);
            }
            AgentSessionsEvent::Write {
                agent,
                request,
                path,
                text,
            } => {
                let open = self.editors.read(cx).find(path);
                let written = match open {
                    Some(id) => self
                        .editors
                        .update(cx, |e, cx| e.write_through(id, text.clone(), window, cx))
                        .is_ok(),
                    None => false,
                };
                self.agents.read(cx).answer_write(agent, *request, written);
            }
            AgentSessionsEvent::FileChanged(path) => {
                let editors = self.editors.read(cx);
                if let Some(id) = editors.find(path)
                    && !editors.is_modified(id)
                {
                    self.editors.update(cx, |e, cx| e.reload(id, window, cx));
                }
            }
            AgentSessionsEvent::PermissionElsewhere(id) => {
                self.show_permission_elsewhere(id.clone(), window, cx)
            }
            AgentSessionsEvent::AllowedAlways { folder, command } => {
                self.add_always_rules(folder, command, window, cx)
            }
        }
    }

    /// The dialog for a request no pane shows; one at a time (US3.6).
    fn show_permission_elsewhere(
        &mut self,
        id: SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        // A pane of the split shows its card (`011` FR-008).
        if window.has_active_dialog(cx) || self.shows_session(&id, cx) {
            return;
        }
        let Some((title, detail, request, allow, deny)) =
            self.agents.read(cx).session(&id).and_then(|s| {
                let r = s.pending_request()?;
                let allow = r
                    .options
                    .iter()
                    .find(|o| o.kind == coris_agent::PermissionOptionKind::AllowOnce)
                    .map(|o| o.id.clone());
                let deny = r
                    .options
                    .iter()
                    .find(|o| !o.kind.allows())
                    .map(|o| o.id.clone());
                let detail = r
                    .command
                    .clone()
                    .or_else(|| r.diffs.first().map(|d| d.path.display().to_string()));
                Some((
                    format!("{} \u{b7} {}", s.info.agent_name, r.title),
                    detail,
                    r.id,
                    allow,
                    deny,
                ))
            })
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        let decide = |option: Option<String>| -> Option<crate::dialog::Action> {
            let option = option?;
            let (shell, id) = (shell.clone(), id.clone());
            Some(Rc::new(move |_, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.agents.read(cx).decide(&id, request, &option);
                    })
                    .ok();
            }))
        };
        let on_open: crate::dialog::Action = {
            let (shell, id) = (shell.clone(), id.clone());
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| this.select_session(&id, window, cx))
                    .ok();
            })
        };
        crate::dialog::agent_permission(
            crate::dialog::AgentPermission {
                title: title.into(),
                detail: detail.map(Into::into),
                on_open,
                on_deny: decide(deny),
                on_allow: decide(allow),
            },
            window,
            cx,
        );
    }

    pub(crate) fn select_session(
        &mut self,
        id: &SessionId,
        _: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |agents, cx| agents.select(id, cx));
        self.session_menu = None;
        self.select_center(crate::CenterTab::Chat, cx);
    }

    /// The approval counter: the oldest session waiting for a decision.
    pub(crate) fn select_oldest_waiting(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.agents.read(cx).oldest_waiting().cloned() {
            self.select_session(&id, window, cx);
        }
    }

    pub(crate) fn toggle_session_menu(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.session_menu = if self.session_menu.as_ref() == Some(id) {
            None
        } else {
            Some(id.clone())
        };
        cx.notify();
    }

    pub(crate) fn session_menu_action(
        &mut self,
        id: &SessionId,
        action: crate::sessions::MenuAction,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use crate::sessions::MenuAction;
        use gpui_kit::component::WindowExt as _;
        match action {
            MenuAction::OpenInTerminal => self.open_cli_terminal(id, None, window, cx),
            MenuAction::ShowLog => self.show_acp_log(id, window, cx),
            MenuAction::End => self.agents.update(cx, |a, cx| a.end(id, cx)),
            MenuAction::Reconnect => {
                let result = self.agents.update(cx, |a, cx| a.reconnect(id, true, cx));
                if let Err(message) = result {
                    window.push_notification(Notification::warning(message), cx);
                }
            }
            MenuAction::RemoveWorktree => self.confirm_remove_worktree(id, window, cx),
            MenuAction::Close => self.remove_session(id, false, cx),
            MenuAction::Delete => self.remove_session(id, true, cx),
        }
        cx.notify();
    }

    /// The redacted traffic of the session's agent process (R16).
    fn show_acp_log(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let lines = self.agents.read(cx).traffic(id);
        let details = if lines.is_empty() {
            "No traffic: the agent's process is not running.".to_owned()
        } else {
            lines.join("\n")
        };
        crate::dialog::failure(
            crate::dialog::Failure {
                title: "ACP log".into(),
                message: "What Coris and the agent exchanged, with secrets removed.".into(),
                details: details.into(),
                next: None,
            },
            window,
            cx,
        );
    }

    /// Remove worktree: confirmed, refused while it has changes; the branch
    /// is kept (US4.8, FR-014).
    fn confirm_remove_worktree(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(SessionWorkdir::Worktree {
            project,
            worktree,
            branch,
            ..
        }) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.workdir.clone())
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        crate::dialog::destructive(
            crate::dialog::Destructive {
                title: "Remove worktree?".into(),
                names: vec![worktree.display().to_string().into()],
                consequence: format!(" will be deleted. The branch {branch} is kept.").into(),
                confirm: "Remove".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let (project, worktree) = (project.clone(), worktree.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.remove_worktree(project, worktree, window, cx)
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    pub(crate) fn remove_worktree(
        &mut self,
        project: PathBuf,
        worktree: PathBuf,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        use gpui_kit::component::WindowExt as _;
        let task = cx.background_executor().spawn(async move {
            coris_git::GitRepository::open(&project)
                .and_then(|repo| repo.remove_worktree(&worktree))
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = task.await {
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::warning(format!("Could not remove the worktree: {error}")),
                        cx,
                    )
                })
                .ok();
            }
        })
        .detach();
    }

    /// Opens the New session dialog.
    pub(crate) fn open_new_session(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::AppContext as _;
        use gpui_kit::component::WindowExt as _;
        use gpui_kit::{ParentElement as _, Styled as _};
        let cards = crate::new_session::agent_cards(self, cx);
        let folders = crate::new_session::folder_choices(self, cx);
        let selected_folder = self
            .agents
            .read(cx)
            .selected()
            .map(|s| s.info.folder.clone());
        let folder = selected_folder
            .and_then(|f| folders.iter().position(|c| c.root == f))
            .unwrap_or(0);
        let first = folders.first().map(|f| f.root.clone());
        let settings = self.settings.resolve(first.as_deref()).sessions;
        let shell = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            crate::new_session::NewSession::new(shell, cards, folders, folder, settings, window, cx)
        });
        let focus = gpui_kit::Focusable::focus_handle(dialog.read(cx).task.read(cx), cx);
        window.open_dialog(cx, move |d, _, _| {
            d.w(crate::theme::size(crate::theme::NEW_SESSION_WIDTH))
                .p_0()
                .close_button(false)
                .bg(crate::theme::color(crate::theme::PANEL))
                .child(dialog.clone())
        });
        window.focus(&focus, cx);
    }

    /// Start session from the dialog: a worktree first when asked, then the
    /// session. Any failure keeps the dialog open and creates nothing.
    pub(crate) fn start_session_request(
        &mut self,
        request: crate::new_session::Request,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        let Some((branch, base, path)) = request.worktree.clone() else {
            let workdir = SessionWorkdir::Project(request.folder.clone());
            // The dialog's own update is still running: finish on the next
            // turn of the loop.
            cx.spawn_in(window, async move |this, cx| {
                this.update_in(cx, |this, window, cx| {
                    this.finish_start(request, workdir, dialog, window, cx)
                })
                .ok();
            })
            .detach();
            return;
        };
        // Creating a worktree runs git in the folder: the trust check of
        // `004` FR-019 comes first.
        if !self.state.is_trusted(&request.folder).unwrap_or(false) {
            let name = request
                .folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let shell = cx.entity().downgrade();
            let retry = request.clone();
            let dialog_again = dialog.clone();
            cx.defer_in(window, move |_, window, cx| {
                dialog_again
                    .update(cx, |d, cx| {
                        d.failed("Trust the folder to create a worktree in it.".into(), cx)
                    })
                    .ok();
                crate::dialog::trust_git(
                    name.into(),
                    Rc::new(move |window, cx| {
                        let (retry, dialog) = (retry.clone(), dialog_again.clone());
                        shell
                            .update(cx, |this, cx| {
                                let _ = this.state.set_trusted(&retry.folder, true);
                                this.sync_git(window, cx);
                                dialog.update(cx, |d, _| d.busy = true).ok();
                                this.start_session_request(retry, dialog, window, cx)
                            })
                            .ok();
                    }),
                    window,
                    cx,
                );
            });
            return;
        }
        let folder = request.folder.clone();
        let (b, p, base2) = (branch.clone(), path.clone(), base.clone());
        let task = cx.background_executor().spawn(async move {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| coris_git::GitError::Command(e.to_string()))?;
            }
            coris_git::GitRepository::open(&folder)
                .and_then(|repo| repo.add_worktree(&p, &b, &base2))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    let workdir = SessionWorkdir::Worktree {
                        project: request.folder.clone(),
                        worktree: path,
                        branch,
                        base,
                    };
                    this.finish_start(request, workdir, dialog, window, cx)
                }
                Err(error) => {
                    dialog
                        .update(cx, |d, cx| d.failed(error.to_string(), cx))
                        .ok();
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish_start(
        &mut self,
        request: crate::new_session::Request,
        workdir: SessionWorkdir,
        dialog: gpui_kit::WeakEntity<crate::new_session::NewSession>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let name = self
            .agents
            .read(cx)
            .registry()
            .get(&request.agent_id)
            .map(|e| e.definition.name.clone())
            .unwrap_or_default();
        let composer = self.new_composer(&name, window, cx);
        let run_mode = request.run_mode;
        let start = StartSession {
            agent_id: request.agent_id.clone(),
            folder: request.folder.clone(),
            workdir: workdir.clone(),
            run_mode,
            task: request.task.clone(),
        };
        let result = self
            .agents
            .update(cx, |agents, cx| agents.start(start, composer, cx));
        match result {
            Ok(id) => {
                window.close_dialog(cx);
                self.select_center(crate::CenterTab::Chat, cx);
                if run_mode == RunMode::Terminal {
                    let task = request.task.trim().to_owned();
                    self.open_cli_terminal(&id, (!task.is_empty()).then_some(task), window, cx);
                }
            }
            Err(message) => {
                if let SessionWorkdir::Worktree {
                    project, worktree, ..
                } = workdir
                {
                    self.remove_worktree(project, worktree, window, cx);
                }
                dialog.update(cx, |d, cx| d.failed(message, cx)).ok();
            }
        }
    }

    /// The agent's CLI in a terminal tab, in the session's directory; the
    /// task as an argument for Claude Code and Codex (US6.3).
    pub(crate) fn open_cli_terminal(
        &mut self,
        id: &SessionId,
        task: Option<String>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return;
        };
        let Some(entry) = agents.registry().get(&session.info.agent_id) else {
            return;
        };
        let Some(program) = entry.cli().map(Path::to_path_buf) else {
            window.push_notification(
                Notification::warning(format!(
                    "{} has no command-line program",
                    entry.definition.name
                )),
                cx,
            );
            return;
        };
        let mut args = entry
            .definition
            .cli
            .as_ref()
            .map(|c| c.args.clone())
            .unwrap_or_default();
        if let Some(task) = task
            && matches!(entry.definition.id.as_str(), "claude-code" | "codex")
        {
            args.push(task);
        }
        // The terminal has the login environment already; the entry's
        // own variables go on top.
        let env = entry.definition.env.clone();
        let terminal = session.info.run_mode == RunMode::Terminal;
        let command = coris_terminal::SpawnCommand {
            program: Some(program.to_string_lossy().into_owned()),
            args,
            cwd: Some(session.info.workdir.dir().to_path_buf()),
            env,
        };
        let id = id.clone();
        if let Some(pane) = self.open_terminal_with(command, window, cx)
            && terminal
        {
            if let Some(tab) = self.terminals.tabs.last_mut() {
                tab.session = Some(id.clone());
            }
            // The row follows the terminal's process.
            cx.observe(&pane, move |this, pane, cx| {
                if pane.read(cx).terminal.exit().is_some() {
                    this.agents.update(cx, |a, cx| a.terminal_ended(&id, cx));
                }
            })
            .detach();
        }
    }

    /// A login method that runs in a terminal: the agent's command with the
    /// method's arguments (R9). Coris never sees the secret.
    pub(crate) fn login_in_terminal(
        &mut self,
        id: &SessionId,
        args: Vec<String>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return;
        };
        let Some(acp) = agents
            .registry()
            .get(&session.info.agent_id)
            .and_then(|e| e.acp().cloned())
        else {
            return;
        };
        let env = agents
            .registry()
            .get(&session.info.agent_id)
            .map(|e| e.definition.env.clone())
            .unwrap_or_default();
        let mut all = acp.args.clone();
        all.extend(args);
        let command = coris_terminal::SpawnCommand {
            program: Some(acp.program.to_string_lossy().into_owned()),
            args: all,
            cwd: Some(session.info.workdir.dir().to_path_buf()),
            env,
        };
        self.open_terminal_with(command, window, cx);
    }

    /// Saves the changed sessions after a short pause, off the hot path.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.save_task.is_some() || !self.agents.read(cx).has_dirty() {
            return;
        }
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| {
                this.save_task = None;
                this.flush_sessions(cx);
            })
            .ok();
        }));
    }

    /// Writes the changed sessions to the state database now.
    pub(crate) fn flush_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.workspace.key() else {
            // No workspace to save under: drop the marks.
            self.agents.update(cx, |a, _| a.take_dirty());
            return;
        };
        let (saved, removed) = self.agents.update(cx, |a, _| a.take_dirty());
        for (id, position, json) in saved {
            if let Err(e) = self.state.save_session(&key, &id, position, &json) {
                self.notices.push(format!("Could not save a session: {e}"));
            }
        }
        for id in removed {
            let _ = self.state.delete_session(&key, &id);
        }
    }

    /// Quit with live sessions: asks once, then saves them and stops every
    /// agent's process (US5.6, FR-008). Returns whether the window may
    /// close now.
    pub(crate) fn confirm_agents_then_quit(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let live = self.agents.read(cx).live_count();
        if live == 0 {
            self.stop_agents(cx);
            return self.confirm_terminals_then_quit(window, cx);
        }
        let shell = cx.entity().downgrade();
        crate::dialog::quit_with_agents(
            live,
            Rc::new(move |window, cx| {
                let close = shell
                    .update(cx, |this, cx| {
                        this.stop_agents(cx);
                        this.confirm_terminals_then_quit(window, cx)
                    })
                    .unwrap_or(true);
                if close {
                    window.remove_window();
                }
            }),
            window,
            cx,
        );
        false
    }

    /// Saves every session, then gives each agent the stop sequence.
    pub(crate) fn stop_agents(&mut self, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, _| a.mark_all_dirty());
        self.flush_sessions(cx);
        self.agents.update(cx, |a, _| a.shutdown_all());
    }
}

gpui_kit::actions!(agent, [KeepAgentHunk, RejectAgentHunk, NewSession]);

/// Keep / Reject the agent's hunk at the editor's cursor (US3a.4).
#[cfg(target_os = "macos")]
const KEEP_KEY: &str = "cmd-y";
#[cfg(target_os = "macos")]
const REJECT_KEY: &str = "cmd-n";
#[cfg(not(target_os = "macos"))]
const KEEP_KEY: &str = "ctrl-shift-y";
#[cfg(not(target_os = "macos"))]
const REJECT_KEY: &str = "ctrl-shift-n";
#[cfg(target_os = "macos")]
pub(crate) const KEEP_HINT: &str = "\u{2318}Y";
#[cfg(target_os = "macos")]
pub(crate) const REJECT_HINT: &str = "\u{2318}N";
#[cfg(not(target_os = "macos"))]
pub(crate) const KEEP_HINT: &str = "Ctrl+Shift+Y";
#[cfg(not(target_os = "macos"))]
pub(crate) const REJECT_HINT: &str = "Ctrl+Shift+N";

pub fn init(cx: &mut gpui_kit::App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new(KEEP_KEY, KeepAgentHunk, Some(crate::editing::CONTEXT)),
        gpui_kit::KeyBinding::new(REJECT_KEY, RejectAgentHunk, Some(crate::editing::CONTEXT)),
    ]);
}

/// A pending hunk of one session in an open file.
pub(crate) struct AgentHunk {
    session: SessionId,
    path: PathBuf,
    pub hunk: coris_agent::PendingHunk,
}

impl crate::Shell {
    /// Every session's pending hunks in `path`, in row order. The review
    /// store keys files by the path the agent gave, which may be the
    /// canonical form of the path the editor opened.
    pub(crate) fn agent_hunks(&self, path: &Path, cx: &gpui_kit::App) -> Vec<AgentHunk> {
        let canonical = std::fs::canonicalize(path).ok();
        let paths: Vec<&Path> = std::iter::once(path)
            .chain(canonical.as_deref().filter(|c| *c != path))
            .collect();
        let mut out = Vec::new();
        for s in self.agents.read(cx).sessions() {
            for p in &paths {
                out.extend(s.review.pending_hunks(p).into_iter().map(|hunk| AgentHunk {
                    session: s.info.id.clone(),
                    path: p.to_path_buf(),
                    hunk,
                }));
            }
        }
        out.sort_by_key(|h| h.hunk.rows.start);
        out
    }

    /// The hunk the cursor is in, else the next one, else the first; with
    /// its place "K of N".
    pub(crate) fn current_agent_hunk(
        &self,
        cx: &gpui_kit::App,
    ) -> Option<(AgentHunk, usize, usize)> {
        let id = self.active_doc()?;
        let editors = self.editors.read(cx);
        let path = editors.doc(id)?.path.clone();
        let row = editors.cursor_line(id, cx) as usize;
        let mut hunks = self.agent_hunks(&path, cx);
        let total = hunks.len();
        if total == 0 {
            return None;
        }
        let index = hunks
            .iter()
            .position(|h| h.hunk.rows.end > row)
            .unwrap_or(0);
        Some((hunks.swap_remove(index), index + 1, total))
    }

    /// Keeps the hunk at the cursor; false when there is none.
    pub(crate) fn keep_agent_hunk(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((h, _, _)) = self.current_agent_hunk(cx) else {
            return false;
        };
        self.keep_review(&h.session, h.hunk.turn, Some(h.path), Some(h.hunk.hunk), cx);
        true
    }

    /// Rejects the hunk at the cursor; false when there is none.
    pub(crate) fn reject_agent_hunk(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((h, _, _)) = self.current_agent_hunk(cx) else {
            return false;
        };
        let path = Some(h.path);
        self.reject_review(&h.session, h.hunk.turn, path, Some(h.hunk.hunk), window, cx);
        true
    }
}

#[cfg(test)]
pub(crate) mod window_tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use coris_agent::testing::{Script, Step};
    use coris_agent::{
        Notice, PermissionOptionKind, PermissionState, PlanStatus, ToolKind, ToolStatus,
    };
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    const FAKE: &str = r#""agents": { "fake": { "name": "Fake", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } }"#;

    /// A folder with the fake agent in the user settings, served by
    /// `script` in process. `settings` holds more members of the user
    /// settings object, or is empty.
    pub(crate) fn open_with(
        cx: &mut TestAppContext,
        script: Script,
        settings: &str,
        setup: impl FnOnce(&Path),
    ) -> Opened {
        let settings = if settings.is_empty() {
            format!("{{ {FAKE} }}")
        } else {
            format!("{{ {FAKE}, {settings} }}")
        };
        let o = open_proj(cx, |proj| {
            setup(proj);
            let user = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&user).unwrap();
            std::fs::write(user.join("settings.json"), settings).unwrap();
        });
        let agents = cx.update(|cx| o.shell.read(cx).agents.clone());
        let user = cx.update(|cx| o.shell.read(cx).settings.agents());
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.set_user_agents(user);
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()));
            })
        });
        // The folder is the user's own: requests ask rather than being
        // refused as a restricted folder's (`015` R8).
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, true).unwrap();
                s.refresh_policies(cx);
            })
        });
        o
    }

    pub(crate) fn wait_until(
        cx: &mut TestAppContext,
        what: &str,
        cond: impl Fn(&mut TestAppContext) -> bool,
    ) {
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            if cond(cx) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn agents(cx: &mut TestAppContext, o: &Opened) -> Entity<AgentSessions> {
        cx.update(|cx| o.shell.read(cx).agents.clone())
    }

    pub(crate) fn selected(cx: &mut TestAppContext, o: &Opened) -> SessionId {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).selected_id().cloned().expect("a session"))
    }

    pub(crate) fn state(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> SessionState {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().info.state.clone())
    }

    pub(crate) fn entries(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<Entry> {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents
                .read(cx)
                .session(id)
                .unwrap()
                .conversation
                .entries()
                .to_vec()
        })
    }

    pub(crate) fn index_of(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
        pred: impl Fn(&Entry) -> bool,
    ) -> usize {
        entries(cx, o, id).iter().position(pred).expect("the entry")
    }

    /// Saves the sessions and empties the list, as after a restart.
    pub(crate) fn forget_sessions(cx: &mut TestAppContext, o: &Opened) {
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
    }

    pub(crate) fn wait_idle(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        wait_until(cx, "the turn to end", |cx| {
            state(cx, o, id) == SessionState::Idle
        });
    }

    pub(crate) fn type_task(cx: &mut TestAppContext, window: WindowHandle<Root>, text: &str) {
        let text = text.to_owned();
        with(cx, window, |w, cx| w.input(&text, cx));
        cx.run_until_parked();
    }

    /// New session → Fake → in the folder → the task → Start.
    pub(crate) fn start(cx: &mut TestAppContext, o: &Opened, task: &str) -> SessionId {
        click(cx, o.window, "new-session");
        assert!(present(cx, o.window, "new-session-dialog"));
        click(cx, o.window, "agent-card-fake");
        click(cx, o.window, "where-folder");
        type_task(cx, o.window, task);
        click(cx, o.window, "start-session");
        wait_until(cx, "the dialog to close", |cx| {
            !present(cx, o.window, "new-session-dialog")
        });
        selected(cx, o)
    }

    pub(crate) fn focus_composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        let agents = agents(cx, o);
        let composer = cx.update(|cx| agents.read(cx).session(id).unwrap().composer.clone());
        with(cx, o.window, |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(composer.read(cx), cx);
            w.focus(&handle, cx);
        });
    }

    pub(crate) fn send(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
        focus_composer(cx, o, id);
        let text = text.to_owned();
        with(cx, o.window, |w, cx| w.input(&text, cx));
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
    }

    fn streaming() -> Script {
        Script::new().on_prompt(
            "hello",
            vec![
                Step::think(&["Looking ", "around."]),
                Step::plan(&[("Say hello", PlanStatus::InProgress)]),
                Step::say("m1", &["Hello ", "there."]),
            ],
        )
    }

    #[gpui_kit::test]
    fn the_dialog_lists_agents_and_starts_a_streaming_session(cx: &mut TestAppContext) {
        let o = open_with(cx, streaming(), "", |_| {});
        click(cx, o.window, "new-session");
        // The built-ins are not on this PATH: dimmed, not selectable.
        let agents_entity = agents(cx, &o);
        assert!(cx.update(|cx| {
            !agents_entity
                .read(cx)
                .registry()
                .get("claude-code")
                .unwrap()
                .is_found()
        }));
        assert!(present(cx, o.window, "agent-card-claude-code"));
        assert!(!present(cx, o.window, "agent-install-claude-code"));
        click(cx, o.window, "new-session-cancel");
        assert!(!present(cx, o.window, "new-session-dialog"));

        let id = start(cx, &o, "hello");
        assert!(present(cx, o.window, &format!("session-{}", id.0)));
        wait_idle(cx, &o, &id);
        let all = entries(cx, &o, &id);
        assert!(matches!(&all[0], Entry::User { text } if text == "hello"));
        assert!(all.iter().any(|e| matches!(e, Entry::Thought { .. })));
        assert!(all.iter().any(|e| matches!(e, Entry::Plan { .. })));
        assert!(
            all.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "Hello there."))
        );
        let thought = index_of(cx, &o, &id, |e| matches!(e, Entry::Thought { .. }));
        assert!(!present(cx, o.window, &format!("thought-text-{thought}")));
        click(cx, o.window, &format!("thought-{thought}"));
        assert!(present(cx, o.window, &format!("thought-text-{thought}")));
        assert_eq!(cx.update(|cx| agents_entity.read(cx).running_count()), 0);
    }

    #[gpui_kit::test]
    fn escape_closes_the_dialog_and_no_agent_means_no_start(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        click(cx, o.window, "new-session");
        assert!(present(cx, o.window, "new-session-summary"));
        click(cx, o.window, "start-session");
        assert!(present(cx, o.window, "new-session-dialog"));
        let agents = agents(cx, &o);
        assert!(cx.update(|cx| agents.read(cx).sessions().is_empty()));
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "new-session-dialog"));
        // The close button does the same.
        click(cx, o.window, "new-session");
        click(cx, o.window, "new-session-close");
        assert!(!present(cx, o.window, "new-session-dialog"));
    }

    #[gpui_kit::test]
    fn an_empty_task_leaves_the_session_idle(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(entries(cx, &o, &id).is_empty());
        let agents = agents(cx, &o);
        let title = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.title.clone());
        assert_eq!(title, "New session");
    }

    pub(crate) fn asking() -> Script {
        Script::new().on_prompt(
            "go",
            vec![
                Step::tool("t1", ToolKind::Read, "Read a.txt", ToolStatus::Running),
                Step::update("t1", Some(ToolStatus::Completed), Some(&["one", "two"])),
                Step::ask_command("t2", "cargo test")
                    .then_on(
                        Some(PermissionOptionKind::AllowOnce),
                        vec![Step::say("ok", &["ran"])],
                    )
                    .then_on(
                        Some(PermissionOptionKind::RejectOnce),
                        vec![Step::say("no", &["skipped"])],
                    ),
            ],
        )
    }

    #[gpui_kit::test]
    fn tool_calls_show_in_place_and_a_number_key_decides(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).approval_count()), 1);
        assert!(present(cx, o.window, &format!("session-approve-{}", id.0)));
        let tool = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(_)));
        assert!(
            matches!(&entries(cx, &o, &id)[tool], Entry::Tool(t) if t.status == ToolStatus::Completed)
        );
        // The group's line; its rows once open.
        assert!(present(cx, o.window, &format!("tool-group-{tool}")));
        assert!(!present(cx, o.window, &format!("tool-{tool}")));
        click(cx, o.window, &format!("tool-group-{tool}"));
        click(cx, o.window, &format!("tool-{tool}"));
        assert!(present(cx, o.window, &format!("tool-output-{tool}")));
        click(cx, o.window, &format!("tool-{tool}"));
        assert!(!present(cx, o.window, &format!("tool-output-{tool}")));
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("permission-{ask}-1")));

        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("1", cx));
        wait_idle(cx, &o, &id);
        assert!(
            log.calls().iter().any(|c| c == "permission:AllowOnce"),
            "{:?}",
            log.calls()
        );
        assert!(present(cx, o.window, &format!("permission-outcome-{ask}")));
        assert_eq!(cx.update(|cx| agents_entity.read(cx).approval_count()), 0);
    }

    fn decided(
        cx: &mut TestAppContext,
        o: &Opened,
        id: &SessionId,
    ) -> coris_agent::PermissionRequest {
        entries(cx, o, id)
            .into_iter()
            .find_map(|e| match e {
                Entry::Permission(p) => Some(p),
                _ => None,
            })
            .expect("a recorded request")
    }

    #[gpui_kit::test]
    fn a_deny_rule_answers_without_a_card(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let rules = r#""permissions": { "rules": [{ "kind": "deny", "pattern": "cargo *" }] }"#;
        let o = open_with(cx, script, rules, |_| {});
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:RejectOnce"));
        let request = decided(cx, &o, &id);
        assert_eq!(request.reason.as_deref(), Some("Refused by rule `cargo *`"));
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("permission-outcome-{ask}")));
        assert!(!present(cx, o.window, &format!("permission-{ask}-1")));
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).approval_count()), 0);
    }

    #[gpui_kit::test]
    fn a_restricted_folder_refuses_commands(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, r#""permissions": { "mode": "auto" }"#, |_| {});
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, false).unwrap();
                s.refresh_policies(cx);
            })
        });
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:RejectOnce"));
        let reason = decided(cx, &o, &id).reason.unwrap();
        assert!(
            reason.ends_with("is restricted. Trust it in Settings › Permissions"),
            "{reason}"
        );
    }

    #[gpui_kit::test]
    fn allow_always_on_a_card_adds_a_rule(cx: &mut TestAppContext) {
        let script = asking();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        let ask = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        // The second option is "Always allow cargo test".
        click(cx, o.window, &format!("permission-{ask}-1"));
        cx.run_until_parked();
        let user = o.dir.path().join("user").join("settings.json");
        let text = std::fs::read_to_string(user).unwrap();
        assert!(text.contains("\"pattern\": \"cargo test *\""), "{text}");
        assert!(text.contains("\"folder\""), "{text}");
    }

    #[gpui_kit::test]
    fn consecutive_tool_calls_share_one_line_on_the_timeline(cx: &mut TestAppContext) {
        let done = ToolStatus::Completed;
        let script = Script::new().on_prompt(
            "go",
            vec![
                Step::tool("t1", ToolKind::Read, "Read a.txt", done),
                Step::tool("t2", ToolKind::Run, "Run ls", done)
                    .command("ls")
                    .output(&["a.txt"]),
                Step::tool("t3", ToolKind::Run, "Run false", ToolStatus::Failed).command("false"),
                Step::say("m1", &["Now again."]),
                Step::tool("t4", ToolKind::Run, "Run ls", done).command("ls"),
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        let tools: Vec<usize> = entries(cx, &o, &id)
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::Tool(_)))
            .map(|(i, _)| i)
            .collect();
        let [first, second, third, fourth] = tools[..] else {
            panic!("four tool calls: {tools:?}");
        };
        // Two groups, split by the agent's text; the first reports its failure.
        assert!(present(cx, o.window, &format!("tool-group-{first}")));
        assert!(present(cx, o.window, &format!("tool-group-failed-{first}")));
        assert!(!present(cx, o.window, &format!("tool-group-{second}")));
        assert!(present(cx, o.window, &format!("tool-group-{fourth}")));
        assert!(!present(
            cx,
            o.window,
            &format!("tool-group-failed-{fourth}")
        ));
        // Closed, no rows; open, a row per call, and a row opens its output.
        assert!(!present(cx, o.window, &format!("tool-{second}")));
        click(cx, o.window, &format!("tool-group-{first}"));
        for ix in [first, second, third] {
            assert!(present(cx, o.window, &format!("tool-{ix}")), "row {ix}");
        }
        assert!(!present(cx, o.window, &format!("tool-{fourth}")));
        click(cx, o.window, &format!("tool-{second}"));
        assert!(present(cx, o.window, &format!("tool-output-{second}")));
        click(cx, o.window, &format!("tool-group-{first}"));
        assert!(!present(cx, o.window, &format!("tool-{third}")));
    }

    #[gpui_kit::test]
    fn escape_denies_and_a_click_on_a_button_decides(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "go");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        wait_idle(cx, &o, &id);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("permission:Reject")),
            "{:?}",
            log.calls()
        );

        send(cx, &o, &id, "go");
        wait_until(cx, "the second request", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Permission(r) if r.state == PermissionState::Pending))
        });
        let ask = entries(cx, &o, &id)
            .iter()
            .rposition(|e| matches!(e, Entry::Permission(_)))
            .unwrap();
        click(cx, o.window, &format!("permission-{ask}-0"));
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c == "permission:AllowOnce"));
    }

    #[gpui_kit::test]
    fn a_request_in_another_session_opens_the_dialog(cx: &mut TestAppContext) {
        let script = asking().on_prompt("quiet", vec![Step::say("q", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let first = start(cx, &o, "quiet");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        click(cx, o.window, &format!("session-{}", first.0));
        // The prompt goes to the second session while the first is shown.
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.send(&second, "go".into(), cx).unwrap()));
        wait_until(cx, "the dialog", |cx| present(cx, o.window, "dialog-allow"));
        click(cx, o.window, "dialog-deny");
        wait_idle(cx, &o, &second);
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("permission:Reject"))
        );
    }

    #[gpui_kit::test]
    fn a_write_lands_and_reject_all_reverts_it(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let _ = dir;
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.txt", "old\n"));
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![
                Step::Write {
                    path: path.clone(),
                    text: "new\n".into(),
                },
                Step::say("d", &["done"]),
            ],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        let summary = index_of(cx, &o, &id, |e| matches!(e, Entry::TurnSummary { .. }));
        let review = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .review
                .files(1)
                .len()
        });
        assert_eq!(review, 1);
        assert!(present(cx, o.window, &format!("turn-summary-{summary}")));
        // Under the turn, when it ended.
        let end = index_of(cx, &o, &id, |e| matches!(e, Entry::TurnEnd { .. }));
        assert_eq!(end, summary + 1);
        let time = label(cx, o.window, &format!("turn-time-{end}"));
        // Its label is the tooltip's: the date and the zone.
        assert!(time.contains(", 20") && time.contains("UTC"), "{time:?}");
        click(cx, o.window, &format!("summary-review-{summary}"));
        assert!(present(
            cx,
            o.window,
            &format!("review-reject-{summary}-0-0")
        ));
        click(cx, o.window, &format!("summary-reject-{summary}"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old\n");
        assert!(present(cx, o.window, &format!("summary-outcome-{summary}")));
        let outcome = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .review_outcome
                .get(&1)
                .cloned()
        });
        assert_eq!(outcome.as_deref(), Some("Rejected 1 of 1 hunks"));
    }

    #[gpui_kit::test]
    fn the_editor_marks_agent_hunks_and_keeps_or_rejects_at_the_cursor(cx: &mut TestAppContext) {
        let before: String = (1..=30).map(|n| format!("{n}\n")).collect();
        let after = before
            .replacen("\n2\n", "\ntwo\n", 1)
            .replacen("\n14\n", "\nfourteen\n", 1)
            .replacen("\n26\n", "\ntwenty-six\n", 1);
        let initial = before.clone();
        let o = open_with(cx, Script::new(), "", move |proj| {
            write(proj, "a.txt", &initial)
        });
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![Step::Write {
                path: path.clone(),
                text: after.clone(),
            }],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "agent-hunk-bar"));

        let shell = o.shell.clone();
        let p = path.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(p, w, cx))
        });
        cx.run_until_parked();
        let rows = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                shell
                    .agent_hunks(&path, cx)
                    .into_iter()
                    .map(|h| h.hunk.rows)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(rows(cx), vec![1..2, 13..14, 25..26]);
        assert!(present(cx, o.window, "agent-hunk-bar"));
        let place = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .current_agent_hunk(cx)
                    .map(|(_, k, n)| (k, n))
            })
        };
        assert_eq!(place(cx), Some((1, 3)));

        // Reject in place undoes only the hunk at the cursor, in the buffer
        // and on disk.
        click(cx, o.window, "agent-hunk-reject");
        cx.run_until_parked();
        let expected = after.replacen("\ntwo\n", "\n2\n", 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        let text = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.text(editors.find(&path).unwrap(), cx).unwrap()
        });
        assert_eq!(text, expected);
        assert_eq!(rows(cx), vec![13..14, 25..26]);

        // The shortcut keeps the next one and leaves the file as it is.
        let key = KEEP_KEY;
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
        assert_eq!(rows(cx), vec![25..26]);
        assert_eq!(place(cx), Some((1, 1)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);

        click(cx, o.window, "agent-hunk-keep");
        cx.run_until_parked();
        assert!(rows(cx).is_empty());
        assert!(!present(cx, o.window, "agent-hunk-bar"));
    }

    #[gpui_kit::test]
    fn an_open_dirty_buffer_receives_the_write(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.txt", "old\n"));
        let path = o.proj().join("a.txt");
        let script = Script::new().on_prompt(
            "edit",
            vec![Step::Write {
                path: path.clone(),
                text: "agent\n".into(),
            }],
        );
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let shell = o.shell.clone();
        let p = path.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(p, w, cx))
        });
        cx.run_until_parked();
        let id = start(cx, &o, "edit");
        wait_idle(cx, &o, &id);
        let text = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            let doc = editors.find(&path).unwrap();
            editors.text(doc, cx).unwrap()
        });
        assert_eq!(text, "agent\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "agent\n");
    }

    #[gpui_kit::test]
    fn stop_ends_the_turn_and_end_session_disables_the_composer(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("wait", vec![Step::say("w", &["Waiting"]), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "wait");
        wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
        let agents_entity = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents_entity.read(cx).running_count()), 1);
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Notice(Notice::Stopped)))
        );

        send(cx, &o, &id, "wait");
        wait_until(cx, "the second turn", |cx| {
            state(cx, &o, &id).is_live_turn()
        });
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        wait_idle(cx, &o, &id);

        click(cx, o.window, &format!("session-{}", id.0));
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", id.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-end");
        assert_eq!(state(cx, &o, &id), SessionState::Done);
        assert!(present(cx, o.window, "composer-hint"));
    }

    #[gpui_kit::test]
    fn the_composer_grows_with_its_text_up_to_a_share_of_the_chat(cx: &mut TestAppContext) {
        use gpui_kit::{Bounds, Pixels, px, size};
        let o = open_with(cx, streaming(), "", |_| {});
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(900.)));
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
        let field: gpui_kit::ElementId = ("input", composer.entity_id()).into();
        let bounds = |cx: &mut TestAppContext, id: gpui_kit::ElementId| -> Bounds<Pixels> {
            cx.run_until_parked();
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                w.find(id).bounds()
            })
        };
        let field_height = |cx: &mut TestAppContext| bounds(cx, field.clone()).size.height;
        // The text field stays inside the composer, within its share.
        let fits = |cx: &mut TestAppContext| {
            let text = bounds(cx, field.clone());
            let frame = bounds(cx, "composer".into());
            let chat = bounds(cx, "chat-view".into()).size.height;
            assert!(
                text.bottom() <= frame.bottom(),
                "{text:?} spills out of {frame:?}"
            );
            let rows = cx.update(|cx| composer.read(cx).input_bounds().size.height);
            assert!(
                rows <= chat * crate::theme::COMPOSER_MAX_SHARE,
                "{rows:?} in {chat:?}"
            );
            cx.update(|cx| {
                let state = composer.read(cx);
                let (caret, _) = state.cursor_layout().expect("a laid-out caret");
                let top = caret.top() + state.scroll_offset().y;
                let view = state.input_bounds();
                assert!(top >= view.top() && top + caret.size.height <= view.bottom());
            });
        };
        let line = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| {
                w.press("shift-enter", cx);
                w.input("more", cx);
            });
        };
        focus_composer(cx, &o, &id);
        let empty = field_height(cx);
        with(cx, o.window, |w, cx| w.input("one", cx));
        line(cx);
        assert_eq!(field_height(cx), empty, "two rows fit");
        line(cx);
        let three = field_height(cx);
        assert!(three > empty, "a third row grows it");
        for _ in 0..60 {
            line(cx);
        }
        let tall = field_height(cx);
        assert!(tall > three);
        fits(cx);
        // A shorter window lowers the cap, a taller one raises it again.
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(500.)));
        let short = field_height(cx);
        assert!(short < tall, "{short:?} < {tall:?}");
        fits(cx);
        cx.simulate_window_resize(o.window.into(), size(px(1200.), px(900.)));
        assert_eq!(field_height(cx), tall);
        fits(cx);
        // Sending empties it back to two rows.
        with(cx, o.window, |w, cx| w.press("enter", cx));
        assert_eq!(field_height(cx), empty);
    }

    #[gpui_kit::test]
    fn the_status_line_shows_while_a_turn_runs_and_stops_it(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "run",
                vec![
                    Step::tool("t1", ToolKind::Run, "Run cargo test", ToolStatus::Running)
                        .command("cargo test"),
                    Step::WaitCancel,
                ],
            )
            .on_prompt("think", vec![Step::think(&["Hmm"]), Step::WaitCancel])
            .on_prompt("say", vec![Step::say("s", &["Typing"]), Step::WaitCancel])
            .on_prompt("ask", vec![Step::ask_command("t2", "ls"), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        // A running tool call: still the turn's verb, the group line names
        // the command, and the clock right after it; Stop ends the turn.
        let id = start(cx, &o, "run");
        wait_until(cx, "the verb", |cx| present(cx, o.window, "status-verb"));
        let verb = label(cx, o.window, "status-verb");
        assert!(
            verb.ends_with('\u{2026}') && !verb.contains("cargo"),
            "{verb}"
        );
        assert!(label(cx, o.window, "status-elapsed").ends_with('s'));
        assert!(!present(cx, o.window, "status-stop"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "chat-status"));
        // Also under reduce motion.
        cx.update(|cx| cx.set_reduce_motion(true));
        send(cx, &o, &id, "think");
        wait_until(cx, "the verb", |cx| present(cx, o.window, "status-verb"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        // Hidden while the agent's text streams in and while a card waits.
        send(cx, &o, &id, "say");
        wait_until(cx, "the text", |cx| {
            matches!(entries(cx, &o, &id).last(), Some(Entry::Agent { .. }))
        });
        assert!(!present(cx, o.window, "chat-status"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "ask");
        wait_until(cx, "the card", |cx| {
            state(cx, &o, &id) == SessionState::NeedsApproval
        });
        assert!(!present(cx, o.window, "chat-status"));
    }

    #[gpui_kit::test]
    fn the_status_line_sits_under_the_last_entry(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "run",
            vec![
                Step::tool("t1", ToolKind::Run, "Run cargo test", ToolStatus::Running)
                    .command("cargo test"),
                Step::WaitCancel,
            ],
        );
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "run");
        wait_until(cx, "the status line", |cx| {
            present(cx, o.window, "chat-status")
        });
        let (status, composer) = with(cx, o.window, |w, _| {
            (
                w.find("chat-status".to_owned()).bounds(),
                w.find("composer".to_owned()).bounds(),
            )
        });
        // A short transcript leaves room: the line follows the text, not
        // the composer.
        assert!(
            composer.top() - status.bottom() > gpui_kit::px(100.),
            "{status:?} {composer:?}"
        );
        // The clock counts while the turn runs.
        let before = label(cx, o.window, "status-elapsed");
        std::thread::sleep(Duration::from_millis(1100));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let after = label(cx, o.window, "status-elapsed");
        assert_ne!(before, after);
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "chat-status"));
    }

    fn title(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().info.title.clone())
    }

    #[gpui_kit::test]
    fn the_first_message_names_a_session_until_the_agent_titles_it(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "Fix tax rounding\nin the invoice",
                vec![Step::say("", &["ok"])],
            )
            .on_prompt("go on", vec![Step::Title("Tax rounding fix".into())])
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), NEW_SESSION);
        send(cx, &o, &id, "Fix tax rounding\nin the invoice");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), "Fix tax rounding");
        // The agent's title wins, and later messages keep it.
        send(cx, &o, &id, "go on");
        wait_until(cx, "the agent's title", |cx| {
            title(cx, &o, &id) == "Tax rounding fix"
        });
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "more");
        wait_idle(cx, &o, &id);
        assert_eq!(title(cx, &o, &id), "Tax rounding fix");
    }

    #[gpui_kit::test]
    fn a_slash_lists_the_agents_commands_and_picks_one(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "hi",
                vec![Step::Commands(vec![
                    ("review".into(), "Review the changes".into(), None),
                    (
                        "speckit-plan".into(),
                        "Plan a feature".into(),
                        Some("feature".into()),
                    ),
                    ("init".into(), "Write CLAUDE.md".into(), None),
                ])],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        // No commands yet, no button.
        assert!(!present(cx, o.window, "composer-commands"));
        send(cx, &o, &id, "hi");
        wait_idle(cx, &o, &id);
        // The update and the end of the turn arrive by different paths, in
        // either order.
        wait_until(cx, "the commands", |cx| {
            present(cx, o.window, "composer-commands")
        });
        let agents = agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
        let text = |cx: &mut TestAppContext| cx.update(|cx| composer.read(cx).value().to_string());
        let type_text = |cx: &mut TestAppContext, t: &str| {
            let t = t.to_owned();
            with(cx, o.window, |w, cx| w.input(&t, cx));
            cx.run_until_parked();
        };
        let clear = |cx: &mut TestAppContext| {
            let composer = composer.clone();
            with(cx, o.window, move |w, cx| {
                composer.update(cx, |c, cx| c.set_value("", w, cx))
            });
        };
        let press = |cx: &mut TestAppContext, key: &str| {
            let key = key.to_owned();
            with(cx, o.window, |w, cx| w.press(&key, cx));
            cx.run_until_parked();
        };

        // A slash opens the menu with every command; more text filters it
        // and ⏎ puts the command in, without sending.
        focus_composer(cx, &o, &id);
        type_text(cx, "/");
        assert!(present(cx, o.window, "commands-menu"));
        assert!(present(cx, o.window, "command-2"));
        type_text(cx, "pl");
        assert!(present(cx, o.window, "command-0"));
        assert!(!present(cx, o.window, "command-1"));
        press(cx, "enter");
        assert_eq!(text(cx), "/speckit-plan ");
        assert!(!present(cx, o.window, "commands-menu"));
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        let sent = entries(cx, &o, &id)
            .iter()
            .filter(|e| matches!(e, Entry::User { .. }))
            .count();
        assert_eq!(sent, 1);

        // The arrows move the highlight, wrapping; ⇥ picks too.
        clear(cx);
        type_text(cx, "/");
        press(cx, "up");
        press(cx, "tab");
        assert_eq!(text(cx), "/init ");

        // Esc closes the menu and keeps the text.
        clear(cx);
        type_text(cx, "/re");
        press(cx, "escape");
        assert!(!present(cx, o.window, "commands-menu"));
        assert_eq!(text(cx), "/re");

        // The button opens it over typed text; a click puts the command
        // before that text.
        clear(cx);
        type_text(cx, "the tax code");
        click(cx, o.window, "composer-commands");
        assert!(present(cx, o.window, "commands-menu"));
        click(cx, o.window, "command-0");
        assert_eq!(text(cx), "/review the tax code");

        // On an empty composer the button types the slash.
        clear(cx);
        click(cx, o.window, "composer-commands");
        assert_eq!(text(cx), "/");
        assert!(present(cx, o.window, "commands-menu"));

        // ⏎ with nothing listed sends the text as typed.
        type_text(cx, "zz");
        assert!(present(cx, o.window, "commands-menu"));
        press(cx, "enter");
        wait_until(cx, "the message", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::User { text } if text == "/zz"))
        });
        assert_eq!(text(cx), "");
    }

    #[gpui_kit::test]
    fn the_sidebar_shows_each_agents_tightest_limit_and_its_popover(cx: &mut TestAppContext) {
        let mut script = streaming();
        script.quota = Some(vec![(
            "Plan usage".into(),
            vec![
                ("5-hour limit".into(), 38, Some(8_040)),
                ("Weekly limit".into(), 82, None),
            ],
        )]);
        let o = open_with(cx, script, "", |_| {});
        // No process yet: no meter, and nothing is started to get one.
        assert!(present(cx, o.window, "agent-usage-fake"));
        assert!(!present(cx, o.window, "agent-usage-percent-fake"));
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        wait_until(cx, "the meter", |cx| {
            present(cx, o.window, "agent-usage-percent-fake")
        });
        click(cx, o.window, "agent-usage-fake");
        assert!(present(cx, o.window, "agent-usage-popover"));
        assert!(present(cx, o.window, "agent-usage-limits"));
        assert!(present(cx, o.window, "agent-usage-local"));
        // A built-in that is not installed says so on its row and its tab.
        click(cx, o.window, "agent-usage-tab-claude-code");
        assert!(present(cx, o.window, "agent-usage-missing"));
        assert!(!present(cx, o.window, "agent-usage-limits"));
        click(cx, o.window, "agent-usage-close");
        assert!(!present(cx, o.window, "agent-usage-popover"));
        focus_composer(cx, &o, &id);
        click(cx, o.window, "agent-usage-fake");
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "agent-usage-popover"));
        // Esc closed the popover only; the session is still idle.
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
    }

    #[gpui_kit::test]
    fn sessions_are_saved_restored_and_continue_without_duplicates(cx: &mut TestAppContext) {
        let script = streaming()
            .on_prompt("more", vec![Step::say("m2", &["More."])])
            .supports_load(true, vec![Step::say("m1", &["Hello there."])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "hello");
        wait_idle(cx, &o, &id);
        let before = entries(cx, &o, &id).len();
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
        // A fresh list, as after a restart: shown from the saved copy.
        let agents_entity = agents(cx, &o);
        cx.update(|cx| {
            agents_entity.update(cx, |a, _| {
                a.shutdown_all();
                a.sessions.clear();
                a.selected = None;
            })
        });
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        cx.run_until_parked();
        assert_eq!(state(cx, &o, &id), SessionState::Done);
        assert_eq!(entries(cx, &o, &id).len(), before);
        assert!(present(cx, o.window, &format!("session-{}", id.0)));

        send(cx, &o, &id, "more");
        wait_idle(cx, &o, &id);
        let all = entries(cx, &o, &id);
        let hellos = all
            .iter()
            .filter(|e| matches!(e, Entry::Agent { text, .. } if text == "Hello there."))
            .count();
        assert_eq!(hellos, 1, "{all:#?}");
        assert!(
            all.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "More."))
        );
        assert!(
            log.calls().iter().any(|c| c.starts_with("session/load")),
            "{:?}",
            log.calls()
        );
        // FR-018: prompts only for what the user sent.
        let prompts: Vec<_> = log
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt"))
            .collect();
        assert_eq!(prompts, ["session/prompt:hello", "session/prompt:more"]);
    }

    #[gpui_kit::test]
    fn quitting_with_a_live_session_asks_and_saves(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let shell = o.shell.clone();
        let close = with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.begin_quit(w, cx))
        });
        assert!(!close);
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-confirm");
        let key = cx.update(|cx| shell.read(cx).workspace.key().unwrap());
        let saved = cx.update(|cx| shell.read(cx).state.load_sessions(&key).unwrap());
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].0, id.0);
    }

    #[gpui_kit::test]
    fn the_history_lists_sessions_and_opens_one_an_agent_listed(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let root = cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone());
        let mut script = Script::new().supports_load(true, vec![Step::say("", &["from the CLI"])]);
        script.listed = vec![(
            "cli-1".into(),
            root.clone(),
            "Fix tax rounding".into(),
            "2026-12-01T10:00:00Z".into(),
        )];
        let calls = script.clone();
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()));
            })
        });

        // Without a running agent, only Coris's own sessions; nothing starts.
        click(cx, o.window, "session-history");
        assert!(present(cx, o.window, "session-history-popover"));
        assert!(present(cx, o.window, "history-none"));
        assert!(calls.calls().is_empty(), "{:?}", calls.calls());
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "session-history-popover"));

        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        click(cx, o.window, "session-history");
        wait_until(cx, "the agent's list", |cx| {
            present(cx, o.window, "history-row-1")
        });
        assert!(calls.calls().contains(&"session/list".to_owned()));
        // Search keeps the matching row only.
        with(cx, o.window, |w, cx| w.input("tax", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "history-row-0"));
        assert!(!present(cx, o.window, "history-row-1"));
        click(cx, o.window, "history-row-0");
        assert!(!present(cx, o.window, "session-history-popover"));
        let imported = selected(cx, &o);
        assert_ne!(imported, first);
        wait_idle(cx, &o, &imported);
        assert!(calls.calls().contains(&"session/load:cli-1".to_owned()));
        let text: Vec<Entry> = entries(cx, &o, &imported);
        assert!(
            text.iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "from the CLI")),
            "{text:?}"
        );
        let info = cx.update(|cx| agents.read(cx).session(&imported).unwrap().info.clone());
        assert_eq!(info.title, "Fix tax rounding");
        assert_eq!(info.folder, root);

        // Listed again, it is not offered twice; a click beside closes.
        click(cx, o.window, "session-history");
        wait_until(cx, "the list", |cx| present(cx, o.window, "history-row-1"));
        assert!(!present(cx, o.window, "history-row-2"));
        click(cx, o.window, "history-backdrop");
        assert!(!present(cx, o.window, "session-history-popover"));
    }

    #[gpui_kit::test]
    fn close_keeps_a_session_in_the_history_and_delete_removes_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        let menu = |cx: &mut TestAppContext, id: &SessionId| {
            let row = format!("session-{}", id.0);
            with(cx, o.window, |w, cx| w.right_click(row, cx));
            cx.run_until_parked();
        };
        let row = |id: &SessionId| format!("session-{}", id.0);

        // Close: ended with its agent, out of the sidebar, still saved.
        menu(cx, &second);
        assert!(!present(cx, o.window, "menu-delete"), "only ended sessions");
        click(cx, o.window, "menu-close");
        assert!(!present(cx, o.window, &row(&second)));
        assert_eq!(selected(cx, &o), first);
        assert_eq!(state(cx, &o, &second), SessionState::Done);
        let agents = agents(cx, &o);
        assert!(cx.update(|cx| agents.read(cx).session(&second).unwrap().info.closed));

        // The history opens it again, back in the sidebar.
        click(cx, o.window, "session-history");
        click(cx, o.window, "history-row-0");
        assert_eq!(selected(cx, &o), second);
        assert!(present(cx, o.window, &row(&second)));

        // Delete: gone, from the history too.
        menu(cx, &second);
        click(cx, o.window, "menu-close");
        click(cx, o.window, "session-history");
        click(cx, o.window, "history-row-0");
        menu(cx, &second);
        click(cx, o.window, "menu-delete");
        assert!(cx.update(|cx| agents.read(cx).session(&second).is_none()));
        click(cx, o.window, "session-history");
        assert!(present(cx, o.window, "history-row-0"));
        assert!(!present(cx, o.window, "history-row-1"));
    }

    #[gpui_kit::test]
    fn the_usage_popover_shows_what_the_agent_reported(cx: &mut TestAppContext) {
        let mut script = Script::new().on_prompt(
            "go",
            vec![Step::Usage {
                used: 29_000,
                size: 200_000,
                cost_cents: Some(84),
            }],
        );
        script.turn_usage = Some((184_000, 12_000));
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "session-usage");
        assert!(present(cx, o.window, "usage-popover"));
        assert!(!present(cx, o.window, "usage-context"), "not reported yet");
        click(cx, o.window, "composer-menu-backdrop");
        assert!(!present(cx, o.window, "usage-popover"));

        send(cx, &o, &id, "go");
        let agents = agents(cx, &o);
        wait_until(cx, "the turn's usage", |cx| {
            cx.update(|cx| {
                agents
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .usage
                    .tokens
                    .is_some()
            })
        });
        let usage = cx.update(|cx| agents.read(cx).session(&id).unwrap().info.usage.clone());
        assert_eq!(
            usage,
            coris_agent::SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: Some((184_000, 12_000)),
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
            }
        );
        click(cx, o.window, "session-usage");
        assert!(present(cx, o.window, "usage-context"));
    }

    #[gpui_kit::test]
    fn terminal_mode_opens_the_cli_in_a_terminal_tab(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        click(cx, o.window, "new-session");
        click(cx, o.window, "agent-card-fake");
        click(cx, o.window, "run-terminal");
        click(cx, o.window, "where-folder");
        click(cx, o.window, "start-session");
        wait_until(cx, "the terminal", |cx| {
            present(cx, o.window, "terminal-view")
        });
        let id = selected(cx, &o);
        let agents = agents(cx, &o);
        assert_eq!(
            cx.update(|cx| agents.read(cx).session(&id).unwrap().info.run_mode),
            RunMode::Terminal
        );
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 1);
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub(crate) fn repo(proj: &Path) {
        write(proj, "README.md", "# proj\n");
        git(proj, &["init", "-q", "-b", "main"]);
        git(
            proj,
            &["-c", "user.name=T", "-c", "user.email=t@e", "add", "-A"],
        );
        git(
            proj,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-q",
                "-m",
                "first",
            ],
        );
    }

    fn commit_draft(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let git = o.shell.read(cx).git.read(cx);
            git.repos[0]
                .draft
                .as_ref()
                .map(|d| d.read(cx).value().to_string())
                .unwrap_or_default()
        })
    }

    #[gpui_kit::test]
    fn the_selected_session_writes_the_commit_message(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("*", vec![Step::say("m", &["```\nfeat: add notes\n```"])]);
        let o = open_with(cx, script, "", |proj| {
            repo(proj);
            write(proj, "notes.txt", "remember the milk\n");
            git(proj, &["add", "notes.txt"]);
        });
        click(cx, o.window, "right-tab-Changes");
        wait_until(cx, "the commit field", |cx| {
            present(cx, o.window, "commit-ai-proj")
        });

        // No session yet: nothing is asked.
        click(cx, o.window, "commit-ai-proj");
        assert_eq!(commit_draft(cx, &o), "");
        assert!(cx.update(|cx| o.shell.read(cx).asked_message.is_none()));

        let id = start(cx, &o, "hi");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the message", |cx| {
            commit_draft(cx, &o) == "feat: add notes"
        });

        // The ask is a visible turn carrying the staged diff.
        let asked = entries(cx, &o, &id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::User { text } => Some(text),
                _ => None,
            })
            .next_back()
            .expect("the prompt");
        assert!(asked.contains("commit message"));
        assert!(asked.contains("+++ b/notes.txt\n"));
        assert!(asked.contains("+remember the milk\n"));
        assert!(cx.update(|cx| o.shell.read(cx).asked_message.is_none()));
    }

    #[gpui_kit::test]
    fn worktree_sessions_write_only_into_their_own_worktree(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let settings = format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees_path.display().to_string())
        );
        let one = trees_path.join("proj-agent-one").join("one.txt");
        let two = trees_path.join("proj-agent-two").join("two.txt");
        let script = Script::new()
            .on_prompt(
                "one",
                vec![Step::Write {
                    path: one.clone(),
                    text: "1\n".into(),
                }],
            )
            .on_prompt(
                "two",
                vec![Step::Write {
                    path: two.clone(),
                    text: "2\n".into(),
                }],
            );
        let o = open_with(cx, script, &settings, repo);
        let shell = o.shell.clone();
        let proj = o.proj();
        cx.update(|cx| shell.read(cx).state.set_trusted(&proj, true).unwrap());

        // An invalid name keeps the dialog open and creates nothing.
        click(cx, o.window, "new-session");
        click(cx, o.window, "agent-card-fake");
        type_task(cx, o.window, "one");
        assert!(present(cx, o.window, "branch-field"));
        click(cx, o.window, "start-session");
        wait_until(cx, "the dialog to close", |cx| {
            !present(cx, o.window, "new-session-dialog")
        });
        let first = selected(cx, &o);
        wait_idle(cx, &o, &first);

        click(cx, o.window, "new-session");
        click(cx, o.window, "agent-card-fake");
        type_task(cx, o.window, "two");
        click(cx, o.window, "start-session");
        wait_until(cx, "the dialog to close", |cx| {
            !present(cx, o.window, "new-session-dialog")
        });
        let second = selected(cx, &o);
        wait_idle(cx, &o, &second);

        assert_eq!(std::fs::read_to_string(&one).unwrap(), "1\n");
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "2\n");
        assert!(!one.parent().unwrap().join("two.txt").exists());
        assert!(!proj.join("one.txt").exists());
        let status = std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&proj)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&status.stdout).trim().is_empty());

        // The same name again is refused under the branch field.
        click(cx, o.window, "new-session");
        click(cx, o.window, "agent-card-fake");
        let dialog_branch = "agent/one";
        with(cx, o.window, |w, cx| w.click("branch-field", cx));
        with(cx, o.window, |w, cx| w.press("cmd-a", cx));
        type_task(cx, o.window, dialog_branch);
        click(cx, o.window, "start-session");
        assert!(present(cx, o.window, "new-session-error"));
        assert!(present(cx, o.window, "new-session-dialog"));
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();

        // Remove worktree: refused while dirty, then done; the branch stays.
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.end(&first, cx)));
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", first.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-remove-worktree");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the refusal", |_| one.parent().unwrap().exists());
        std::fs::remove_file(&one).unwrap();
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", first.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "menu-remove-worktree");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the removal", |_| !one.parent().unwrap().exists());
        let branches = std::process::Command::new("git")
            .args(["branch", "--list", "agent/one"])
            .current_dir(&proj)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&branches.stdout).contains("agent/one"));
    }

    #[gpui_kit::test]
    fn the_model_and_mode_menus_pick_what_the_agent_offers(cx: &mut TestAppContext) {
        let mut script = Script::new();
        script.modes = vec![
            ("default".into(), "Ask".into()),
            ("acceptEdits".into(), "Accept edits".into()),
            ("plan".into(), "Plan".into()),
        ];
        script.models = vec![
            ("small".into(), "Small".into()),
            ("big".into(), "Big".into()),
        ];
        script.efforts = vec![("low".into(), "Low".into()), ("high".into(), "High".into())];
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let config = |cx: &mut TestAppContext, kind: coris_agent::ConfigKind| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .config
                    .iter()
                    .find(|c| c.kind == kind)
                    .map(|c| c.current.clone())
            })
        };
        let mode = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                agents_entity
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .info
                    .modes
                    .current
                    .clone()
            })
        };
        assert_eq!(mode(cx).as_deref(), Some("default"));

        // The model menu lists the models and the Effort row; a model closes
        // it, an effort step keeps it open.
        click(cx, o.window, "composer-model");
        assert!(present(cx, o.window, "model-menu"));
        assert!(present(cx, o.window, "model-1"));
        assert!(present(cx, o.window, "effort"));
        click(cx, o.window, "model-1");
        assert!(!present(cx, o.window, "model-menu"));
        wait_until(cx, "the model", |cx| {
            config(cx, coris_agent::ConfigKind::Model).as_deref() == Some("big")
        });
        click(cx, o.window, "composer-model");
        click(cx, o.window, "effort-1");
        wait_until(cx, "the effort", |cx| {
            config(cx, coris_agent::ConfigKind::Effort).as_deref() == Some("high")
        });
        assert!(present(cx, o.window, "model-menu"));
        assert_eq!(
            config(cx, coris_agent::ConfigKind::Model).as_deref(),
            Some("big")
        );

        // One popup at a time; Esc and a click beside it close it.
        click(cx, o.window, "composer-mode");
        assert!(present(cx, o.window, "mode-menu"));
        assert!(!present(cx, o.window, "model-menu"));
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "mode-menu"));
        click(cx, o.window, "composer-mode");
        click(cx, o.window, "composer-menu-backdrop");
        assert!(!present(cx, o.window, "mode-menu"));

        click(cx, o.window, "composer-mode");
        click(cx, o.window, "mode-1");
        assert!(!present(cx, o.window, "mode-menu"));
        wait_until(cx, "accept edits", |cx| {
            mode(cx).as_deref() == Some("acceptEdits")
        });

        // Shift Tab switches to the next mode, even with a draft, and wraps.
        focus_composer(cx, &o, &id);
        with(cx, o.window, |w, cx| w.input("draft", cx));
        with(cx, o.window, |w, cx| w.press("shift-tab", cx));
        wait_until(cx, "plan", |cx| mode(cx).as_deref() == Some("plan"));
        with(cx, o.window, |w, cx| w.press("shift-tab", cx));
        wait_until(cx, "ask", |cx| mode(cx).as_deref() == Some("default"));
        let draft = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(draft, "draft");
    }

    #[gpui_kit::test]
    fn a_mode_picked_in_a_stopped_session_reopens_it_and_reaches_the_agent(
        cx: &mut TestAppContext,
    ) {
        let mut script = Script::new().supports_load(true, Vec::new());
        script.modes = vec![
            ("default".into(), "Ask".into()),
            ("plan".into(), "Plan".into()),
        ];
        script.models = vec![
            ("small".into(), "Small".into()),
            ("big".into(), "Big".into()),
        ];
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        // The agent stops, as after an idle stop: the session is disconnected.
        cx.update(|cx| agents_entity.update(cx, |a, cx| a.stop_idle(Duration::ZERO, cx)));
        wait_until(cx, "the disconnect", |cx| {
            !cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.connected)
        });

        click(cx, o.window, "composer-mode");
        click(cx, o.window, "mode-1");
        click(cx, o.window, "composer-model");
        click(cx, o.window, "model-1");
        wait_until(cx, "the mode and the model at the agent", |_| {
            let calls = log.calls();
            calls.contains(&"session/set_mode:plan".to_owned())
                && calls.contains(&"session/set_config_option:model=big".to_owned())
        });
        wait_idle(cx, &o, &id);
        let (mode, model) = cx.update(|cx| {
            let s = agents_entity.read(cx).session(&id).unwrap();
            (
                s.info.modes.current.clone(),
                s.info.config.first().map(|c| c.current.clone()),
            )
        });
        assert_eq!(mode.as_deref(), Some("plan"));
        assert_eq!(model.as_deref(), Some("big"));
        // Reopening sent no prompt (FR-018).
        assert!(!log.calls().iter().any(|c| c.starts_with("session/prompt")));
    }

    #[gpui_kit::test]
    fn switching_sessions_keeps_each_draft(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first = start(cx, &o, "");
        wait_idle(cx, &o, &first);
        focus_composer(cx, &o, &first);
        with(cx, o.window, |w, cx| w.input("draft one", cx));
        let second = start(cx, &o, "");
        wait_idle(cx, &o, &second);
        click(cx, o.window, &format!("session-{}", first.0));
        let agents = agents(cx, &o);
        let draft = cx.update(|cx| {
            agents
                .read(cx)
                .session(&first)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(draft, "draft one");
    }
}
