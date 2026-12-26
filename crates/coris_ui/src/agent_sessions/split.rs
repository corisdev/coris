//! Splitting work (`090`): an agent's proposal becomes a card once git was
//! read, the user's press becomes worktrees and sessions, and what the parts
//! did goes back once. The rules are [`coris_agent::split`]'s.

use coris_agent::between::{
    self, By, How, KeptWhy, Peer, Receive, SessionCall, StepState, Verdict, Why,
};
use coris_agent::permissions::Mode;
use coris_agent::split::{
    Cannot, ChangeSize, Draft, Ended, Ground, Outcome, PartAgent, PartOf, PartResult, PartState,
    Phase, Proposal, Results, Seen, SetupSeen, Split, last_answer, shared_files,
};
use coris_git::Repository as _;
use gpui_kit::{Subscription, Window};

use super::between::OpenCall;
use super::*;
use crate::Shell;

/// What [`StartSession`] knows of a session that does a part.
pub struct PartStart {
    pub title: String,
    pub of: PartOf,
    pub mode: Mode,
}

/// The card of a proposal, while it waits for the user.
#[derive(Default)]
pub struct SplitCall {
    /// None until git was read: the chat shows nothing before.
    pub draft: Option<Draft>,
    pub edit: Option<PromptEdit>,
    pub menu: Option<SplitMenu>,
}

/// The prompt that is being changed; one at a time.
pub struct PromptEdit {
    pub part: usize,
    pub input: Entity<TextareaState>,
    _changes: Subscription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitMenu {
    Agent(usize),
    Mode,
}

/// What a part changed, measured off this thread.
struct Measured {
    size: ChangeSize,
    files: Vec<PathBuf>,
}

/// Every change of `worktree` since `commit`, committed or not.
fn measure(worktree: &Path, commit: &str) -> Measured {
    let mut out = Measured {
        size: ChangeSize::default(),
        files: Vec::new(),
    };
    if !worktree.is_dir() {
        return out;
    }
    let diff = coris_git::GitRepository::open(worktree).and_then(|r| r.diff_to(commit));
    for file in diff.unwrap_or_default() {
        out.size.added += file.added;
        out.size.removed += file.removed;
        out.files.push(file.path);
    }
    out.size.files = out.files.len();
    out.size.uncommitted = coris_git::changed_files(worktree).unwrap_or(0);
    out
}

impl SessionView {
    /// The first message of a part, as its lead wrote it.
    pub(super) fn prompt_of_part(&self) -> Option<&OutgoingMessage> {
        self.info.part.as_ref()?;
        self.conversation.entries().iter().find_map(|e| match e {
            Entry::User { message, .. } if message.proposed_by.is_some() => Some(message),
            _ => None,
        })
    }
}

impl AgentSessions {
    /// The mode that holds for a session.
    pub(crate) fn mode_of(&self, info: &SessionInfo) -> Mode {
        let policy = self.policies.get(&info.folder).cloned();
        policy.unwrap_or_default().values.at_most(info.mode).mode
    }

    /// The session whose split `id` is a part of.
    pub(crate) fn lead_of(&self, id: &SessionId) -> Option<SessionId> {
        let part = self.session(id)?.info.part.as_ref()?;
        let split = self.session(&part.lead.id)?.info.split.as_ref()?;
        split.part_of(id).map(|_| part.lead.id.clone())
    }

    /// How each part of the split of `lead` stands.
    pub(crate) fn parts_of(&self, lead: &SessionId) -> Vec<PartState> {
        let Some(split) = self.session(lead).and_then(|s| s.info.split.as_ref()) else {
            return Vec::new();
        };
        let parts = split.parts.iter().enumerate();
        parts
            .map(|(i, part)| {
                let session = part.session.as_ref().and_then(|id| self.session(id));
                split.state(
                    i,
                    session.map(|s| Seen {
                        info: &s.info,
                        setup: s.setup.as_ref().filter(|v| !v.setup.is_done()).map(|v| {
                            let (step, of) = v.setup.position();
                            SetupSeen {
                                step,
                                of,
                                waits: v.asking || v.setup.failed().is_some(),
                            }
                        }),
                    }),
                )
            })
            .collect()
    }

    fn split_mut(&mut self, lead: &SessionId) -> Option<&mut Split> {
        self.dirty.insert(lead.clone());
        self.session_mut(lead)?.info.split.as_mut()
    }

    /// A message goes to `id`: if it is a part, it is not over.
    pub(super) fn part_works(&mut self, id: &SessionId) {
        if let Some(lead) = self.lead_of(id)
            && let Some(split) = self.split_mut(&lead)
        {
            split.works_again(id);
        }
    }

    /// A turn of `id` ended, or its message could not go.
    pub(super) fn part_ended(&mut self, id: &SessionId, outcome: coris_agent::TurnOutcome) {
        if let Some(lead) = self.lead_of(id)
            && let Some(split) = self.split_mut(&lead)
            && let Some(part) = split.part_of(id)
        {
            split.parts[part].ended = Some(Ended::of(outcome));
        }
    }

    /// Something of `id` changed: the results of its split may be due.
    pub(super) fn part_moved(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(lead) = self.lead_of(id) {
            self.results_due(&lead, cx);
        }
    }

    /// Sends the results of `lead`'s split when every part is over (FR-011).
    pub(super) fn results_due(&mut self, lead: &SessionId, cx: &mut Context<Self>) {
        let split = self.session(lead).and_then(|s| s.info.split.as_ref());
        if split.is_some_and(|s| s.due(&self.parts_of(lead))) {
            self.collect(lead, false, cx);
        }
    }

    /// "Send Results Now" would send something.
    pub(crate) fn can_send_results(&self, lead: &SessionId) -> bool {
        let Some(info) = self.session(lead).map(|s| &s.info) else {
            return false;
        };
        let states = self.parts_of(lead);
        let split = info.split.as_ref();
        split.is_some_and(|s| !s.to_send(&states).is_empty())
            && !matches!(between::receive(info), Receive::No(_))
    }

    /// "Stop All Parts" would stop something.
    pub(crate) fn can_stop_parts(&self, lead: &SessionId) -> bool {
        self.parts_of(lead).iter().any(|s| !s.is_over())
    }

    /// The sessions "Archive Parts…" would archive.
    pub(crate) fn parts_there(&self, lead: &SessionId) -> Vec<SessionId> {
        let split = self.session(lead).and_then(|s| s.info.split.as_ref());
        let parts = split.into_iter().flat_map(|s| &s.parts);
        parts
            .filter_map(|p| p.session.clone())
            .filter(|id| self.session(id).is_some_and(|s| !s.info.done))
            .collect()
    }

    /// The parts of `lead` are archived: its split is over.
    pub(crate) fn forget_split(&mut self, lead: &SessionId, cx: &mut Context<Self>) {
        if let Some(session) = self.session_mut(lead) {
            session.info.split = None;
            self.dirty.insert(lead.clone());
            cx.notify();
        }
    }

    /// "Send Results Now" (US2.5).
    pub(crate) fn send_results(&mut self, lead: &SessionId, cx: &mut Context<Self>) {
        self.collect(lead, true, cx);
    }

    /// The results of the parts that are over, for what "Send Results Now"
    /// and the end of the last part do.
    fn collect(&mut self, lead: &SessionId, by_user: bool, cx: &mut Context<Self>) {
        let states = self.parts_of(lead);
        let Some(info) = self.session(lead).map(|s| &s.info) else {
            return;
        };
        let Some(split) = &info.split else {
            return;
        };
        let parts = split.to_send(&states);
        // It goes when the session can take it again, or by hand.
        if parts.is_empty() || matches!(between::receive(info), Receive::No(_)) {
            return;
        }
        let (at, commit) = (split.at, split.commit.clone());
        let dirs: Vec<Option<PathBuf>> = parts
            .iter()
            .map(|i| {
                let session = self.session(split.parts[*i].session.as_ref()?)?;
                Some(session.info.workdir.dir().to_path_buf())
            })
            .collect();
        if !self.exchanges.collecting.insert(lead.clone()) {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let measured = dirs
                .iter()
                .map(|dir| measure(dir.as_deref().unwrap_or(Path::new("")), &commit));
            measured.collect::<Vec<_>>()
        });
        let lead = lead.clone();
        cx.spawn(async move |this, cx| {
            let measured = task.await;
            this.update(cx, |this, cx| {
                this.exchanges.collecting.remove(&lead);
                let same = this.session(&lead).is_some_and(|s| {
                    s.info.split.as_ref().is_some_and(|s| {
                        // Not after "Stop All Parts" either.
                        s.at == at && (by_user || s.phase == Phase::Running)
                    })
                });
                if !same {
                    return;
                }
                // A part went on meanwhile: what it has now is measured.
                if this.parts_of(&lead) != states {
                    match by_user {
                        true => this.collect(&lead, true, cx),
                        false => this.results_due(&lead, cx),
                    }
                    return;
                }
                this.deliver_results(&lead, &parts, &states, measured, by_user, cx);
            })
            .ok();
        })
        .detach();
    }

    fn deliver_results(
        &mut self,
        lead: &SessionId,
        parts: &[usize],
        states: &[PartState],
        measured: Vec<Measured>,
        by_user: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.session(lead).map(|s| &s.info) else {
            return;
        };
        let Some(split) = &info.split else {
            return;
        };
        let receive = between::receive(info);
        if let Receive::No(_) = receive {
            return;
        }
        let mut results = Results {
            parts: Vec::new(),
            of: split.parts.len(),
            by_user,
            working: (split.parts.iter().zip(states))
                .filter(|(_, state)| !state.is_over())
                .map(|(part, _)| part.title.clone())
                .collect(),
            shared: Vec::new(),
        };
        let mut files = Vec::new();
        for (i, measured) in parts.iter().zip(measured) {
            let part = &split.parts[*i];
            let Some(outcome) = Outcome::of(&states[*i]) else {
                continue;
            };
            let session = part.session.as_ref().and_then(|id| self.session(id));
            let entries = session.map_or(&[][..], |s| s.conversation.entries());
            let (answer, cut) = last_answer(entries);
            files.push((part.title.clone(), measured.files));
            results.parts.push(PartResult {
                title: part.title.clone(),
                agent: part.agent.clone(),
                session: part.session.clone(),
                outcome,
                branch: part.branch.clone(),
                size: measured.size,
                answer,
                cut,
            });
        }
        results.shared = shared_files(&files);
        // In the same update as the message: never a second time.
        if let Some(split) = self.split_mut(lead) {
            split.went(parts);
        }
        let message = OutgoingMessage::of_results(results);
        let kept = match receive {
            Receive::Now => match self.send_message(lead, message.clone(), false, cx) {
                Ok(()) => return cx.notify(),
                Err(reason) => Some(KeptWhy::NoStart(reason)),
            },
            Receive::Keep => Some(KeptWhy::Closed),
            _ => None,
        };
        if let Some(session) = self.session_mut(lead) {
            match kept {
                Some(why) => session.info.queue.keep(message, why),
                None => session.info.queue.push(message, QueueKind::AfterTurn),
            };
        }
        cx.notify();
    }

    /// The user took these messages out of the queue of `id`: results among
    /// them can still be sent by hand.
    pub(super) fn results_removed(&mut self, id: &SessionId, gone: &[coris_agent::QueuedMessage]) {
        for results in gone.iter().filter_map(|r| r.message.results.as_ref()) {
            if let Some(split) = self.split_mut(id) {
                split.taken_back(results);
            }
        }
    }

    /// "Stop All Parts" (FR-016): turns end, setups stop, and what waits to
    /// go out waits for the user.
    pub(crate) fn stop_parts(&mut self, lead: &SessionId, cx: &mut Context<Self>) {
        let Some(split) = self.split_mut(lead) else {
            return;
        };
        if split.phase == Phase::Running {
            split.phase = Phase::Stopped;
        }
        let parts: Vec<SessionId> = split
            .parts
            .iter()
            .filter_map(|p| p.session.clone())
            .collect();
        for id in parts {
            let Some(session) = self.session_mut(&id) else {
                continue;
            };
            if let Some(setup) = session.setup.take_if(|s| !s.setup.is_done()) {
                if let Some(stopper) = &setup.stopper {
                    stopper.stop();
                }
                for message in setup.held {
                    let row = session.info.queue.push(message, QueueKind::AfterTurn);
                    session.info.queue.send_failed(row);
                }
                self.dirty.insert(id.clone());
            }
            if self
                .session(&id)
                .is_some_and(|s| !s.info.state.is_ended() && s.info.state != SessionState::Idle)
            {
                self.cancel(&id);
            }
        }
        cx.notify();
    }

    /// The card of a proposal can come up, or cannot be: `Err` is why.
    fn split_ready(
        &mut self,
        from: &SessionId,
        request: RequestId,
        draft: Result<Draft, String>,
        cx: &mut Context<Self>,
    ) {
        match draft {
            Err(why) => {
                if let Some(call) = self.take_call(from, request) {
                    let why = StepState::NotDone(Why::NotPossible(why));
                    self.finish(call, why, None, cx);
                }
            }
            Ok(draft) => {
                let shown = cx.background_executor().now();
                let Some(call) = self.open_call_mut(from, request) else {
                    return;
                };
                call.split.draft = Some(draft);
                call.shown = shown;
                let step = call.step.clone();
                if let Some(process) = self.process_of(from) {
                    process.show_step(from, step);
                }
                if self.selected.as_ref() != Some(from) {
                    cx.emit(AgentSessionsEvent::PermissionElsewhere(from.clone()));
                }
            }
        }
        cx.notify();
    }

    /// The user changes the card: `false` when it is gone.
    pub(crate) fn edit_split(
        &mut self,
        from: &SessionId,
        request: RequestId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut SplitCall, &mut Draft),
    ) {
        let Some(call) = self.open_call_mut(from, request) else {
            return;
        };
        if let Some(mut draft) = call.split.draft.take() {
            change(&mut call.split, &mut draft);
            call.split.draft = Some(draft);
            self.remeasure_steps(from);
            cx.notify();
        }
    }

    /// The user pressed Start: the rules again, then the split is the
    /// lead's. None when it was refused.
    fn approve_split(
        &mut self,
        from: &SessionId,
        request: RequestId,
        cx: &mut Context<Self>,
    ) -> Option<(OpenCall, Option<String>)> {
        let ready = self.open_call(from, request)?.split.draft.as_ref()?;
        if !ready.can_start() {
            return None;
        }
        let call = self.take_call(from, request)?;
        let verdict = self.answered(&call, between::Answer::Once);
        if !matches!(verdict, Verdict::Go(_)) {
            self.settle(call, verdict, cx);
            return None;
        }
        let draft = call.split.draft.as_ref()?;
        let changes = match &call.step.call {
            SessionCall::Split(proposal) => draft.changes(proposal),
            _ => None,
        };
        let split = draft.approved(call.step.at);
        self.session_mut(from)?.info.split = Some(split);
        self.dirty.insert(from.clone());
        cx.notify();
        Some((call, changes))
    }

    /// The parts were started, or could not be: the agent is told and the
    /// step says so.
    fn split_started(
        &mut self,
        mut call: OpenCall,
        changed: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let from = call.from.clone();
        let Some(split) = (self.session(&from).and_then(|s| s.info.split.as_ref()))
            .filter(|s| s.at == call.step.at)
        else {
            return self.finish(call, StepState::NotDone(Why::Archived), None, cx);
        };
        let started = split.parts.iter().filter(|p| p.session.is_some()).count();
        let (text, _) = split.started(changed.as_deref());
        if started == 0 {
            let reasons = split.parts.iter().filter_map(|p| p.not_started.clone());
            let why = Why::Failed(format!(
                "Not started: {}",
                reasons
                    .collect::<Vec<_>>()
                    .first()
                    .cloned()
                    .unwrap_or_default()
            ));
            // Nothing is under the session but its rows with "Try Again".
            return self.finish(call, StepState::NotDone(why), None, cx);
        }
        let how = How::Split { started, changed };
        call.step.state = StepState::Done {
            by: By::Once,
            how: how.clone(),
        };
        // The agent may have given up while the worktrees were made.
        self.exchanges.later.push((from, call.step.at, Ok(how)));
        let state = call.step.state.clone();
        self.finish(call, state, Some(text), cx);
    }
}

/// The parts to start for a split, each with its branch and commit.
struct PartJob {
    part: usize,
    branch: String,
    path: PathBuf,
}

fn part_agent(card: &crate::new_session::AgentCard, cx: &gpui_kit::App) -> PartAgent {
    let login = crate::windows::AgentAccount::get(&card.id, cx);
    let left =
        login.is_some_and(|l| l.logged_out || l.state == coris_agent::AccountState::LoggedOut);
    PartAgent {
        id: card.id.clone(),
        name: card.name.clone(),
        cannot: match (card.found, card.chat) {
            (false, _) => Some(Cannot::NotInstalled),
            (_, false) => Some(Cannot::NoChat),
            _ if left => Some(Cannot::NotSignedIn),
            _ => None,
        },
    }
}

/// The agents a part can be given to, and those that cannot take it.
pub(crate) fn part_agents(agents: &AgentSessions, cx: &gpui_kit::App) -> Vec<PartAgent> {
    let cards = crate::new_session::agent_cards(agents);
    cards.iter().map(|c| part_agent(c, cx)).collect()
}

/// The agent a proposal names; its session's own for none, and when two
/// agents have the name.
pub(super) fn split_agent(all: &[PartAgent], name: Option<&str>, own: &str) -> PartAgent {
    let wanted = name.unwrap_or(own);
    let same = |s: &str| s.eq_ignore_ascii_case(wanted);
    let named = |a: &&PartAgent| same(&a.id) || same(&a.name);
    let mine = all.iter().find(|a| a.id == own).filter(named);
    let found = mine.or_else(|| all.iter().find(named));
    found.cloned().unwrap_or_else(|| PartAgent {
        id: wanted.to_owned(),
        name: wanted.to_owned(),
        cannot: Some(Cannot::NotInstalled),
    })
}

impl Shell {
    /// Reads git for the card of a proposal (research R2).
    pub(super) fn look_at_split(
        &mut self,
        from: SessionId,
        request: RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(info) = agents.session(&from).map(|s| s.info.clone()) else {
            return;
        };
        let dir = info.workdir.dir().to_path_buf();
        let task = cx.background_executor().spawn(async move {
            let no_repository = "this folder is not a git repository.".to_owned();
            let repo = coris_git::GitRepository::open(&dir).map_err(|_| no_repository)?;
            let commit = repo
                .head_commit()
                .map_err(|e| e.to_string())?
                .ok_or("this repository has no commit yet.")?
                .0;
            Ok::<_, String>(Ground {
                base: coris_git::checkpoint::current_branch(&dir).unwrap_or_else(|| commit.clone()),
                commit,
                uncommitted: coris_git::changed_files(&dir).unwrap_or(0),
                branches: (repo.branch_choices().unwrap_or_default().into_iter())
                    .filter(|b| !b.remote)
                    .map(|b| b.name)
                    .collect(),
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let ground = task.await;
            this.update(cx, |this, cx| {
                let agents = this.agents.read(cx);
                let Some(proposal) =
                    agents
                        .open_call(&from, request)
                        .and_then(|c| match &c.step.call {
                            SessionCall::Split(proposal) => Some(proposal.clone()),
                            _ => None,
                        })
                else {
                    return;
                };
                let mode = agents.mode_of(&info);
                let draft = ground.map(|g| this.split_draft(&proposal, g, mode, &info, cx));
                this.agents
                    .update(cx, |a, cx| a.split_ready(&from, request, draft, cx));
            })
            .ok();
        })
        .detach();
    }

    fn split_draft(
        &self,
        proposal: &Proposal,
        ground: Ground,
        mode: Mode,
        info: &SessionInfo,
        cx: &gpui_kit::App,
    ) -> Draft {
        let prefix = (self.settings.resolve(Some(&info.folder)).sessions).branch_prefix;
        let all = part_agents(self.agents.read(cx), cx);
        Draft::new(proposal, ground, mode, &prefix, |name| {
            split_agent(&all, name, &info.agent_id)
        })
    }

    /// Opens the prompt of a part to change it, and keeps what is typed.
    pub(crate) fn edit_part(
        &mut self,
        from: &SessionId,
        request: RequestId,
        part: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::AppContext as _;
        use gpui_kit::component::input::InputEvent;
        let agents = self.agents.read(cx);
        let Some(prompt) = agents.open_call(from, request).and_then(|c| {
            let draft = c.split.draft.as_ref()?;
            draft.parts.get(part).map(|p| p.prompt.clone())
        }) else {
            return;
        };
        let input = cx.new(|cx| {
            let mut state =
                TextareaState::new(window, cx).auto_grow(1, crate::theme::SPLIT_EDIT_LINES);
            state.set_value(prompt, window, cx);
            state
        });
        let id = from.clone();
        let changes = cx.subscribe_in(&input, window, move |this, input, event, _, cx| {
            let text = input.read(cx).value().to_string();
            this.agents.update(cx, |a, cx| {
                a.edit_split(&id, request, cx, |call, draft| match event {
                    InputEvent::Change => draft.parts[part].prompt = text,
                    InputEvent::Blur => call.edit = None,
                    _ => {}
                })
            });
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        self.agents.update(cx, |a, cx| {
            a.edit_split(from, request, cx, |call, _| {
                call.menu = None;
                call.edit = Some(PromptEdit {
                    part,
                    input,
                    _changes: changes,
                });
            })
        });
    }

    /// "Start 3 Sessions": the only way a part starts (FR-002).
    pub(crate) fn start_parts(
        &mut self,
        from: &SessionId,
        request: RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let approved = self
            .agents
            .update(cx, |a, cx| a.approve_split(from, request, cx));
        let Some((call, changes)) = approved else {
            return;
        };
        let agents = self.agents.read(cx);
        let split = agents.session(from).and_then(|s| s.info.split.as_ref());
        let all = (0..split.map_or(0, |s| s.parts.len())).collect();
        self.make_parts(from, all, Some((call, changes)), window, cx);
    }

    /// "Try Again" on a part that did not start (US1.9).
    pub(crate) fn try_part_again(
        &mut self,
        lead: &SessionId,
        part: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = self.agents.update(cx, |a, cx| {
            cx.notify();
            let split = a.split_mut(lead)?;
            let part = split.parts.get_mut(part)?;
            part.not_started.take()?;
            part.sent = false;
            Some(())
        });
        if again.is_some() {
            self.make_parts(lead, vec![part], None, window, cx);
        }
    }

    /// Makes a worktree for each of `parts` from the split's commit, then
    /// its session. One that fails does not stop the others.
    fn make_parts(
        &mut self,
        lead: &SessionId,
        parts: Vec<usize>,
        call: Option<(OpenCall, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(info) = agents.session(lead).map(|s| s.info.clone()) else {
            return;
        };
        let Some(split) = info.split.clone() else {
            return;
        };
        let settings = self.settings.resolve(Some(&info.folder)).sessions;
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let location = coris_agent::expand_home(&settings.worktree_location, &home);
        let folder_name = between::folder_name(&info);
        let jobs: Vec<PartJob> = parts
            .into_iter()
            .map(|part| {
                let branch = split.parts[part].branch.clone();
                PartJob {
                    part,
                    path: coris_agent::worktree_dir(&location, &folder_name, &branch),
                    branch,
                }
            })
            .collect();
        let (folder, commit) = (info.folder.clone(), split.commit.clone());
        let task = cx.background_executor().spawn(async move {
            let make = |job: &PartJob| {
                if let Some(parent) = job.path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                coris_git::GitRepository::open(&folder)
                    .and_then(|repo| repo.add_worktree(&job.path, &job.branch, &commit))
                    .map_err(|e| e.to_string())
            };
            let made: Vec<Result<(), String>> = jobs.iter().map(make).collect();
            jobs.into_iter().zip(made).collect::<Vec<_>>()
        });
        let lead = lead.clone();
        cx.spawn_in(window, async move |this, cx| {
            let made = task.await;
            this.update_in(cx, |this, window, cx| {
                this.sync_git(window, cx);
                let mut started = Vec::new();
                for (job, result) in made {
                    let result = result.and_then(|()| {
                        this.start_part(&lead, (split.at, split.phase), &job, window, cx)
                    });
                    if let Ok(id) = &result {
                        started.push(id.clone());
                    }
                    this.agents.update(cx, |a, _| {
                        if let Some(part) = (a.split_mut(&lead).filter(|s| s.at == split.at))
                            .and_then(|s| s.parts.get_mut(job.part))
                        {
                            match result {
                                Ok(id) => part.session = Some(id),
                                Err(reason) => part.not_started = Some(reason),
                            }
                        }
                    });
                }
                this.begin_setup(&started, window, cx);
                this.agents.update(cx, |a, cx| {
                    if let Some((call, changes)) = call {
                        a.split_started(call, changes, cx);
                    }
                    a.results_due(&lead, cx);
                    cx.notify();
                });
            })
            .ok();
        })
        .detach();
    }

    /// The session of a part, in its new worktree.
    fn start_part(
        &mut self,
        lead: &SessionId,
        (at, phase): (u64, Phase),
        job: &PartJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let agents = self.agents.read(cx);
        let ready = agents.session(lead).and_then(|s| {
            let split = s.info.split.clone()?;
            (split.at == at).then(|| (s.info.clone(), split))
        });
        let workdir = |info: &SessionInfo, split: &Split| SessionWorkdir::Worktree {
            project: info.folder.clone(),
            worktree: job.path.clone(),
            branch: job.branch.clone(),
            base: split.base.clone(),
        };
        // Stopped or archived while git worked: nobody has used it.
        let Some((info, split)) = ready.filter(|(_, s)| {
            phase != Phase::Running || matches!(s.phase, Phase::Running | Phase::Sent)
        }) else {
            let folder = agents.session(lead).map(|s| s.info.folder.clone());
            if let Some(folder) = folder {
                self.remove_worktree(folder, job.path.clone(), window, cx);
            }
            return Err("you stopped it".into());
        };
        let part = split.parts[job.part].clone();
        let workdir = workdir(&info, &split);
        let composer = self.new_composer(&part.agent, window, cx);
        let start = StartSession {
            agent_id: part.agent_id.clone(),
            folder: info.folder.clone(),
            setup: self.plan_setup(&info.folder, &workdir),
            workdir,
            run_mode: RunMode::Chat,
            task: part.prompt.clone(),
            attachments: Vec::new(),
            attempt: None,
            choices: Vec::new(),
            folders: Vec::new(),
            part: Some(PartStart {
                title: part.title.clone(),
                of: PartOf {
                    lead: Peer::from(&info),
                    at: split.at,
                    number: job.part + 1,
                    of: split.parts.len(),
                },
                mode: split.mode,
            }),
        };
        let started = self
            .agents
            .update(cx, |agents, cx| agents.start(start, composer, cx));
        if started.is_err() {
            self.remove_worktree(info.folder, job.path.clone(), window, cx);
        }
        started
    }
}
