//! One agent process and the sessions it serves (research R2).
//!
//! Each [`AgentProcess`] owns a driver thread that runs the ACP connection
//! with `futures::executor::block_on`. Commands go in through one channel;
//! events come out tagged with Coris's [`SessionId`]. Agent requests are
//! routed by the agent's session id, and handlers never wait on the user:
//! replies are stored and a later command answers them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use futures::future::{AbortHandle, BoxFuture, abortable};
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};

use crate::acp::{self, AcpError, AgentInfo, AgentUpdate, Conn, FsError, Incoming, Opened, Reply};
use crate::conversation::{
    Change, Conversation, Entry, Notice, PermissionKind, PermissionOptionKind, PermissionRequest,
    PermissionState, ToolCallFields, ToolStatus, Update,
};
use crate::permissions::{self, Decision, Policy};
use crate::process::{self, AgentChild, Pipes, Spawn, TrafficLog};
use crate::review::ChangeSource;
use crate::{
    AgentDefinition, ConfigChoice, ListedSession, QuotaPool, RequestId, SessionId, SessionModes,
    SessionState, SessionUsage, SlashCommand, sleep,
};

/// What happens to the agent's process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessEvent {
    Starting,
    Ready,
    /// Still starting after 20 s (R9): "Still starting… · Cancel".
    StillStarting,
    /// Stopped by Coris; `idle` for the idle stop (US5.10).
    Stopped {
        idle: bool,
    },
    /// Failed to start, or exited on its own.
    Crashed {
        reason: String,
        stderr_hint: Option<String>,
    },
}

/// What happens to one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    State(SessionState),
    /// The agent's process stopped or came back; the session reconnects on
    /// demand.
    Connected(bool),
    /// Changed entries of the driver's copy of the transcript, with their
    /// new contents, for [`Conversation::mirror`].
    Conversation(Vec<(Change, Entry)>),
    Modes(SessionModes),
    Config(Vec<ConfigChoice>),
    /// The UI answers with the open buffer's text, or `None`.
    FileReadRequested {
        request: RequestId,
        path: PathBuf,
    },
    /// The UI writes through an open buffer and answers `true`, else
    /// `false` and the core writes the disk.
    FileWriteRequested {
        request: RequestId,
        path: PathBuf,
        text: String,
    },
    /// A file the agent changed, for the review store.
    FileChanged {
        turn: u32,
        path: PathBuf,
        before: Option<String>,
        after: Option<String>,
        source: ChangeSource,
    },
    AgentSessionId(String),
    /// What the agent reported the session uses; a `None` part is
    /// unchanged.
    Usage(SessionUsage),
    /// A turn started: the previous turn's unreviewed hunks count as kept.
    TurnStarted(u32),
    /// The title the agent gave the session.
    Title(String),
    /// The commands the agent offers in the session, all of them.
    Commands(Vec<SlashCommand>),
    Ended {
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    Process(ProcessEvent),
    Session {
        session: SessionId,
        event: SessionEvent,
    },
    /// The agent's sessions in `cwd`, answering
    /// [`AgentProcess::list_sessions`]; empty when it cannot list.
    Listed {
        cwd: PathBuf,
        sessions: Vec<ListedSession>,
    },
    /// The agent's quota snapshot (FR-022), pushed by the agent or
    /// answering [`AgentProcess::refresh_quota`]; it replaces the last one.
    Quota(Vec<QuotaPool>),
}

enum AgentCommand {
    Open {
        session: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        turn: u32,
        replay: bool,
    },
    List {
        cwd: PathBuf,
    },
    Quota,
    Prompt {
        session: SessionId,
        text: String,
    },
    Cancel {
        session: SessionId,
    },
    Decide {
        session: SessionId,
        request: RequestId,
        option: String,
    },
    SetPolicy {
        session: SessionId,
        policy: Box<Policy>,
    },
    AnswerRead {
        request: RequestId,
        text: Option<String>,
    },
    AnswerWrite {
        request: RequestId,
        written: bool,
    },
    SetMode {
        session: SessionId,
        mode: String,
    },
    SetConfig {
        session: SessionId,
        id: String,
        value: String,
    },
    Authenticate {
        method: String,
    },
    Close {
        session: SessionId,
    },
    Shutdown {
        idle: bool,
    },
}

/// The driver's waits, shortened by tests.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timeouts {
    pub still_starting: Duration,
    pub file_answer: Duration,
    pub cancel_end: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            still_starting: Duration::from_secs(20),
            file_answer: Duration::from_secs(2),
            cancel_end: Duration::from_secs(10),
        }
    }
}

/// Time since the last live turn (R9 idle stop).
#[derive(Debug)]
struct IdleClock {
    live: AtomicUsize,
    since: Mutex<Instant>,
}

impl IdleClock {
    fn set_live(&self, live: usize) {
        let before = self.live.swap(live, Ordering::Relaxed);
        if before > 0 && live == 0 {
            *self.since.lock().expect("idle clock lock") = Instant::now();
        }
    }

    fn idle_for(&self) -> Duration {
        if self.live.load(Ordering::Relaxed) > 0 {
            Duration::ZERO
        } else {
            self.since.lock().expect("idle clock lock").elapsed()
        }
    }
}

/// One agent's process, shared by all of its sessions.
pub struct AgentProcess {
    agent: AgentDefinition,
    commands: UnboundedSender<AgentCommand>,
    thread: Option<JoinHandle<()>>,
    traffic: TrafficLog,
    idle: Arc<IdleClock>,
}

impl std::fmt::Debug for AgentProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentProcess")
            .field("agent", &self.agent.id)
            .finish_non_exhaustive()
    }
}

impl AgentProcess {
    /// Spawns the adapter (R1) and drives it on its own thread.
    pub fn start(spawn: Spawn) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        Self::start_with(spawn, Timeouts::default())
    }

    pub(crate) fn start_with(
        spawn: Spawn,
        timeouts: Timeouts,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        let traffic = TrafficLog::new(spawn.agent.env.values().cloned().collect());
        let log = traffic.clone();
        let agent = spawn.agent.clone();
        Self::drive(agent, traffic, timeouts, move || {
            match process::spawn(&spawn, &log) {
                Ok((child, pipes)) => Ok((Some(child), pipes)),
                Err(e) => Err(format!(
                    "failed to start {}: {e}",
                    spawn.command.program.display()
                )),
            }
        })
    }

    /// The scripted fake agent in this process, through the same driver.
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_process(
        agent: AgentDefinition,
        script: crate::testing::Script,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        Self::in_process_with(agent, script, Timeouts::default())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn in_process_with(
        agent: AgentDefinition,
        script: crate::testing::Script,
        timeouts: Timeouts,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        let traffic = TrafficLog::new(Vec::new());
        let log = traffic.clone();
        Self::drive(agent, traffic, timeouts, move || {
            Ok((None, crate::testing::serve_in_process(script, log)))
        })
    }

    fn drive(
        agent: AgentDefinition,
        traffic: TrafficLog,
        timeouts: Timeouts,
        connect: impl FnOnce() -> Result<(Option<AgentChild>, Pipes), String> + Send + 'static,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        let (commands, command_rx) = mpsc::unbounded();
        let (events, event_rx) = mpsc::unbounded();
        let idle = Arc::new(IdleClock {
            live: AtomicUsize::new(0),
            since: Mutex::new(Instant::now()),
        });
        let clock = idle.clone();
        let thread = std::thread::Builder::new()
            .name(format!("coris-acp-{}", agent.id))
            .spawn(move || run(connect, command_rx, events, clock, timeouts))
            .expect("spawn the driver thread");
        (
            AgentProcess {
                agent,
                commands,
                thread: Some(thread),
                traffic,
                idle,
            },
            event_rx,
        )
    }

    pub fn agent(&self) -> &AgentDefinition {
        &self.agent
    }

    fn send(&self, command: AgentCommand) {
        let _ = self.commands.unbounded_send(command);
    }

    /// Whether the driver still runs: false after a crash or a stop.
    pub fn is_running(&self) -> bool {
        !self.commands.is_closed() && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// `session/new` in `workdir`, or with `resume` the agent's session
    /// through `session/load` or `session/resume` (R7).
    pub fn open(&self, session: SessionId, workdir: PathBuf, resume: Option<String>) {
        self.open_after(session, workdir, resume, 0, false);
    }

    /// [`open`](Self::open) for a session whose turns so far end at `turn`,
    /// so new turns continue its numbering. With `replay`, the past
    /// conversation a `session/load` replays is shown (a session Coris has
    /// no copy of); otherwise it is dropped.
    pub fn open_after(
        &self,
        session: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        turn: u32,
        replay: bool,
    ) {
        self.send(AgentCommand::Open {
            session,
            workdir,
            resume,
            turn,
            replay,
        });
    }

    /// `session/list` in `cwd`, answered with [`AgentEvent::Listed`]
    /// (FR-020).
    pub fn list_sessions(&self, cwd: PathBuf) {
        self.send(AgentCommand::List { cwd });
    }

    /// `quota/status`, answered with [`AgentEvent::Quota`] when the agent
    /// reports quota (FR-022); nothing otherwise.
    pub fn refresh_quota(&self) {
        self.send(AgentCommand::Quota);
    }

    pub fn prompt(&self, session: &SessionId, text: String) {
        self.send(AgentCommand::Prompt {
            session: session.clone(),
            text,
        });
    }

    pub fn cancel(&self, session: &SessionId) {
        self.send(AgentCommand::Cancel {
            session: session.clone(),
        });
    }

    pub fn decide(&self, session: &SessionId, request: RequestId, option: String) {
        self.send(AgentCommand::Decide {
            session: session.clone(),
            request,
            option,
        });
    }

    /// What Coris answers on the session's behalf from now on (`015` R2).
    pub fn set_policy(&self, session: &SessionId, policy: Policy) {
        self.send(AgentCommand::SetPolicy {
            session: session.clone(),
            policy: Box::new(policy),
        });
    }

    pub fn answer_read(&self, request: RequestId, text: Option<String>) {
        self.send(AgentCommand::AnswerRead { request, text });
    }

    pub fn answer_write(&self, request: RequestId, written: bool) {
        self.send(AgentCommand::AnswerWrite { request, written });
    }

    pub fn set_mode(&self, session: &SessionId, mode: String) {
        self.send(AgentCommand::SetMode {
            session: session.clone(),
            mode,
        });
    }

    pub fn set_config(&self, session: &SessionId, id: String, value: String) {
        self.send(AgentCommand::SetConfig {
            session: session.clone(),
            id,
            value,
        });
    }

    /// `authenticate` with the login method the user picked (FR-015).
    pub fn authenticate(&self, method: String) {
        self.send(AgentCommand::Authenticate { method });
    }

    pub fn close(&self, session: &SessionId) {
        self.send(AgentCommand::Close {
            session: session.clone(),
        });
    }

    pub fn idle_for(&self) -> Duration {
        self.idle.idle_for()
    }

    pub fn traffic(&self) -> Vec<String> {
        self.traffic.lines()
    }

    /// Stops the process: stdin closed, SIGTERM to the group, 2 s, SIGKILL.
    /// Returns once it is gone.
    pub fn shutdown(self) {
        self.stop(false);
    }

    /// [`shutdown`](Self::shutdown) for the idle stop: sessions stay Idle.
    pub fn stop_idle(self) {
        self.stop(true);
    }

    fn stop(mut self, idle: bool) {
        self.send(AgentCommand::Shutdown { idle });
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for AgentProcess {
    fn drop(&mut self) {
        // A dropped handle stops its process; the thread finishes alone.
        let _ = self
            .commands
            .unbounded_send(AgentCommand::Shutdown { idle: false });
    }
}

/// The driver thread.
fn run(
    connect: impl FnOnce() -> Result<(Option<AgentChild>, Pipes), String>,
    mut commands: UnboundedReceiver<AgentCommand>,
    events: UnboundedSender<AgentEvent>,
    idle: Arc<IdleClock>,
    timeouts: Timeouts,
) {
    let _ = events.unbounded_send(AgentEvent::Process(ProcessEvent::Starting));
    let (child, pipes) = match connect() {
        Ok(connected) => connected,
        Err(reason) => {
            fail_queued(&mut commands, &events, &reason, None);
            let _ = events.unbounded_send(AgentEvent::Process(ProcessEvent::Crashed {
                reason,
                stderr_hint: None,
            }));
            return;
        }
    };
    let child = Arc::new(Mutex::new(child));
    let (incoming_tx, incoming) = mpsc::unbounded();
    let outcome = futures::executor::block_on(acp::connect(pipes, incoming_tx, {
        let (child, events) = (child.clone(), events.clone());
        async move |conn: Conn| {
            let mut driver = Driver {
                conn,
                info: AgentInfo::default(),
                sessions: BTreeMap::new(),
                by_acp: HashMap::new(),
                buffered: HashMap::new(),
                permissions: HashMap::new(),
                reads: HashMap::new(),
                writes: HashMap::new(),
                next_request: 0,
                events,
                pending: FuturesUnordered::new(),
                idle,
                child,
                timeouts,
            };
            driver.run(&mut commands, incoming).await;
            commands
        }
    }));
    let child = child.lock().expect("child lock").take();
    match outcome {
        Ok(mut commands) => fail_queued(&mut commands, &events, "the agent stopped", None),
        Err(e) => {
            let hint = child.as_ref().and_then(AgentChild::stderr_hint);
            let _ = events.unbounded_send(AgentEvent::Process(ProcessEvent::Crashed {
                reason: e.message,
                stderr_hint: hint,
            }));
        }
    }
    if let Some(child) = child {
        child.stop();
    }
}

/// Sessions opened on a process that never became ready fail at once.
fn fail_queued(
    commands: &mut UnboundedReceiver<AgentCommand>,
    events: &UnboundedSender<AgentEvent>,
    reason: &str,
    hint: Option<String>,
) {
    commands.close();
    while let Ok(command) = commands.try_recv() {
        if let AgentCommand::Open { session, .. } = command {
            fail_session(events, &session, reason, hint.clone());
        }
    }
}

fn fail_session(
    events: &UnboundedSender<AgentEvent>,
    session: &SessionId,
    reason: &str,
    hint: Option<String>,
) {
    let notice = Entry::Notice(Notice::Failed {
        reason: reason.to_owned(),
        stderr_hint: hint,
    });
    for event in [
        SessionEvent::Conversation(vec![(Change::Appended(usize::MAX), notice)]),
        SessionEvent::State(SessionState::Failed {
            reason: reason.to_owned(),
        }),
    ] {
        let _ = events.unbounded_send(AgentEvent::Session {
            session: session.clone(),
            event,
        });
    }
}

/// How a session is being opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenHow {
    New,
    Load,
    Resume,
    /// A new session after a failed load or resume: the context is lost.
    ContextLost,
    /// A new session because the agent can neither load nor resume.
    CannotResume,
}

enum Done {
    Opened {
        session: SessionId,
        how: OpenHow,
        result: Result<Opened, AcpError>,
    },
    Prompted {
        session: SessionId,
        turn: u32,
        result: Result<acp::Prompted, AcpError>,
    },
    PermissionCancelled(RequestId),
    ReadTimeout(RequestId),
    WriteTimeout(RequestId),
    CancelTimeout {
        session: SessionId,
        turn: u32,
    },
    ModeSet {
        session: SessionId,
        mode: String,
        result: Result<(), AcpError>,
    },
    ConfigSet {
        session: SessionId,
        result: Result<Vec<ConfigChoice>, AcpError>,
    },
    Listed {
        cwd: PathBuf,
        result: Result<Vec<ListedSession>, AcpError>,
    },
    Quota(Result<Vec<QuotaPool>, AcpError>),
    Authenticated,
    Nothing,
}

struct Session {
    acp: Option<String>,
    /// Canonical, for the path rule.
    workdir: PathBuf,
    conversation: Conversation,
    state: SessionState,
    turn: u32,
    turn_changes: usize,
    prompting: bool,
    cancel_requested: bool,
    /// Updates of a `session/load` replay are dropped (R7), unless
    /// `show_replay`.
    replaying: bool,
    show_replay: bool,
    /// A prompt sent while the session was still opening.
    queued_prompt: Option<String>,
    /// A mode and config values chosen while the session was still opening,
    /// sent once it is open.
    queued_mode: Option<String>,
    queued_config: Vec<(String, String)>,
    /// Texts of the targets of running edit calls (R5).
    snapshots: HashMap<String, Vec<(PathBuf, Option<String>)>>,
    modes: SessionModes,
    /// Decides requests before they reach the user (`015` R1).
    policy: Policy,
}

struct PendingPermission {
    session: SessionId,
    options: Vec<crate::PermissionOption>,
    reply: Reply<Option<String>>,
    abort: AbortHandle,
}

struct PendingRead {
    path: PathBuf,
    line: Option<u32>,
    limit: Option<u32>,
    reply: Reply<Result<String, FsError>>,
}

struct PendingWrite {
    session: SessionId,
    path: PathBuf,
    before: Option<String>,
    content: String,
    reply: Reply<Result<(), FsError>>,
}

struct Driver {
    conn: Conn,
    info: AgentInfo,
    sessions: BTreeMap<SessionId, Session>,
    by_acp: HashMap<String, SessionId>,
    /// Updates for an agent session id not yet known (R2).
    buffered: HashMap<String, Vec<AgentUpdate>>,
    permissions: HashMap<RequestId, PendingPermission>,
    reads: HashMap<RequestId, PendingRead>,
    writes: HashMap<RequestId, PendingWrite>,
    next_request: u64,
    events: UnboundedSender<AgentEvent>,
    pending: FuturesUnordered<BoxFuture<'static, Done>>,
    idle: Arc<IdleClock>,
    child: Arc<Mutex<Option<AgentChild>>>,
    timeouts: Timeouts,
}

impl Driver {
    async fn run(
        &mut self,
        commands: &mut UnboundedReceiver<AgentCommand>,
        mut incoming: UnboundedReceiver<Incoming>,
    ) {
        let mut closed = self.conn.closed().fuse();
        let Some(queued) = self.initialize(commands, &mut closed).await else {
            return;
        };
        self.emit_process(ProcessEvent::Ready);
        for command in queued {
            if self.command(command) {
                return;
            }
        }
        loop {
            // Biased: the agent's updates are handled before the response
            // that ends their turn, and before the connection's close.
            futures::select_biased! {
                request = incoming.select_next_some() => self.incoming(request),
                done = self.pending.select_next_some() => self.done(done),
                () = closed => { self.crashed(); return }
                command = commands.next() => match command {
                    Some(command) => if self.command(command) { return },
                    None => { self.shutdown(false); return }
                },
            }
        }
    }

    /// `initialize`, racing the process exit and the commands. Returns the
    /// commands that arrived meanwhile, or `None` when the driver must stop.
    async fn initialize(
        &mut self,
        commands: &mut UnboundedReceiver<AgentCommand>,
        mut closed: &mut futures::future::Fuse<BoxFuture<'static, ()>>,
    ) -> Option<Vec<AgentCommand>> {
        let conn = self.conn.clone();
        let mut init = Box::pin(async move { conn.initialize().await }.fuse());
        let mut still_starting = sleep(self.timeouts.still_starting).fuse();
        let mut queued = Vec::new();
        let result = loop {
            futures::select! {
                result = init => break result,
                _ = still_starting => self.emit_process(ProcessEvent::StillStarting),
                command = commands.next() => match command {
                    Some(AgentCommand::Shutdown { idle }) => {
                        self.stop_starting(idle, &mut queued);
                        return None;
                    }
                    None => {
                        self.stop_starting(false, &mut queued);
                        return None;
                    }
                    Some(command) => queued.push(command),
                },
                () = closed => {
                    // The exit wins the report: wait for it briefly (R9).
                    break init.await;
                }
            }
        };
        match result {
            Ok(info) => {
                self.info = info;
                // The snapshot the agent holds now; later ones are pushed.
                self.quota();
                Some(queued)
            }
            Err(error) => {
                let (reason, hint) = self.exit_report(error.to_string());
                for c in queued {
                    if let AgentCommand::Open { session, .. } = c {
                        fail_session(&self.events, &session, &reason, hint.clone());
                    }
                }
                self.emit_process(ProcessEvent::Crashed {
                    reason,
                    stderr_hint: hint,
                });
                None
            }
        }
    }

    /// Stopped while starting: sessions waiting to open end.
    fn stop_starting(&mut self, idle: bool, queued: &mut Vec<AgentCommand>) {
        self.emit_process(ProcessEvent::Stopped { idle });
        for c in queued.drain(..) {
            if let AgentCommand::Open { session, .. } = c {
                self.emit(&session, SessionEvent::Ended { reason: None });
            }
        }
    }

    /// When the process exits within 250 ms of an error, its exit status
    /// and stderr make the report (Zed runtime.rs:131-164).
    fn exit_report(&self, error: String) -> (String, Option<String>) {
        let mut child = self.child.lock().expect("child lock");
        let Some(child) = child.as_mut() else {
            return (error, None);
        };
        let status = child.wait_for(Duration::from_millis(250));
        let hint = child.stderr_hint();
        match status {
            Some(status) => (format!("the agent exited ({status})"), hint),
            None => (error, hint),
        }
    }

    fn emit(&self, session: &SessionId, event: SessionEvent) {
        let _ = self.events.unbounded_send(AgentEvent::Session {
            session: session.clone(),
            event,
        });
    }

    fn emit_process(&self, event: ProcessEvent) {
        let _ = self.events.unbounded_send(AgentEvent::Process(event));
    }

    fn apply(&mut self, id: &SessionId, update: Update) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let changes = session.conversation.apply(update);
        if changes.is_empty() {
            return;
        }
        let entries = session.conversation.entries();
        let changed = changes
            .into_iter()
            .map(|c| (c, entries[c.index()].clone()))
            .collect();
        self.emit(id, SessionEvent::Conversation(changed));
    }

    fn set_state(&mut self, id: &SessionId, state: SessionState) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.state != state {
            session.state = state.clone();
            self.emit(id, SessionEvent::State(state));
        }
        let live = self
            .sessions
            .values()
            .filter(|s| s.state.is_live_turn())
            .count();
        self.idle.set_live(live);
    }

    /// Running, Needs approval or Idle, from the turn and the pending
    /// requests.
    fn refresh_state(&mut self, id: &SessionId) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let state = if session.conversation.pending_permissions() > 0 {
            SessionState::NeedsApproval
        } else if session.prompting {
            SessionState::Running
        } else {
            SessionState::Idle
        };
        self.set_state(id, state);
    }

    fn request_id(&mut self) -> RequestId {
        self.next_request += 1;
        RequestId(self.next_request)
    }

    /// Returns true when the driver must stop.
    fn command(&mut self, command: AgentCommand) -> bool {
        match command {
            AgentCommand::Open {
                session,
                workdir,
                resume,
                turn,
                replay,
            } => self.open(session, workdir, resume, turn, replay),
            AgentCommand::List { cwd } => self.list(cwd),
            AgentCommand::Quota => self.quota(),
            AgentCommand::Prompt { session, text } => self.prompt(&session, text),
            AgentCommand::Cancel { session } => self.cancel(&session),
            AgentCommand::Decide {
                session,
                request,
                option,
            } => self.decide(&session, request, option),
            AgentCommand::SetPolicy { session, policy } => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.policy = *policy;
                }
            }
            AgentCommand::AnswerRead { request, text } => self.answer_read(request, text),
            AgentCommand::AnswerWrite { request, written } => self.answer_write(request, written),
            AgentCommand::SetMode { session, mode } => self.set_mode(session, mode),
            AgentCommand::SetConfig { session, id, value } => self.set_config(session, id, value),
            AgentCommand::Authenticate { method } => {
                let future = self.conn.authenticate(method);
                self.pending
                    .push(future.map(|_| Done::Authenticated).boxed());
            }
            AgentCommand::Close { session } => self.close(&session),
            AgentCommand::Shutdown { idle } => {
                self.shutdown(idle);
                return true;
            }
        }
        false
    }

    /// `session/set_mode`, or queued while the session is still opening.
    fn set_mode(&mut self, session: SessionId, mode: String) {
        match self.acp_id(&session) {
            Some(acp) => {
                let future = self.conn.set_mode(&acp, mode.clone());
                self.pending.push(
                    future
                        .map(move |result| Done::ModeSet {
                            session,
                            mode,
                            result,
                        })
                        .boxed(),
                );
            }
            None => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.queued_mode = Some(mode);
                }
            }
        }
    }

    /// `session/set_config_option`, or queued while the session is still
    /// opening (the last value of an option wins).
    fn set_config(&mut self, session: SessionId, id: String, value: String) {
        match self.acp_id(&session) {
            Some(acp) => {
                let future = self.conn.set_config(&acp, id, value);
                self.pending.push(
                    future
                        .map(move |result| Done::ConfigSet { session, result })
                        .boxed(),
                );
            }
            None => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.queued_config.retain(|(option, _)| *option != id);
                    s.queued_config.push((id, value));
                }
            }
        }
    }

    fn acp_id(&self, session: &SessionId) -> Option<String> {
        self.sessions.get(session)?.acp.clone()
    }

    fn list(&mut self, cwd: PathBuf) {
        if !self.info.list_sessions {
            let _ = self.events.unbounded_send(AgentEvent::Listed {
                cwd,
                sessions: Vec::new(),
            });
            return;
        }
        let future = self.conn.list_sessions(cwd.clone());
        self.pending.push(
            future
                .map(move |result| Done::Listed { cwd, result })
                .boxed(),
        );
    }

    fn quota(&mut self) {
        if self.info.quota {
            let future = self.conn.quota_status();
            self.pending.push(future.map(Done::Quota).boxed());
        }
    }

    fn open(
        &mut self,
        id: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        turn: u32,
        show_replay: bool,
    ) {
        let canonical = std::fs::canonicalize(&workdir).unwrap_or_else(|_| workdir.clone());
        self.sessions.insert(
            id.clone(),
            Session {
                acp: None,
                workdir: canonical,
                conversation: Conversation::default(),
                state: SessionState::Starting,
                turn,
                turn_changes: 0,
                prompting: false,
                cancel_requested: false,
                replaying: false,
                show_replay,
                queued_prompt: None,
                queued_mode: None,
                queued_config: Vec::new(),
                snapshots: HashMap::new(),
                modes: SessionModes::default(),
                policy: Policy::default(),
            },
        );
        let (how, future) = match resume {
            Some(agent_id) if self.info.load_session => {
                // Registered first, so the replay is routed here and dropped.
                self.by_acp.insert(agent_id.clone(), id.clone());
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.replaying = true;
                }
                (OpenHow::Load, self.conn.load_session(agent_id, workdir))
            }
            Some(agent_id) if self.info.resume_session => {
                (OpenHow::Resume, self.conn.resume_session(agent_id, workdir))
            }
            Some(_) => (OpenHow::CannotResume, self.conn.new_session(workdir)),
            None => (OpenHow::New, self.conn.new_session(workdir)),
        };
        self.pending.push(
            future
                .map(move |result| Done::Opened {
                    session: id,
                    how,
                    result,
                })
                .boxed(),
        );
    }

    fn opened(&mut self, id: SessionId, how: OpenHow, result: Result<Opened, AcpError>) {
        if result.as_ref().is_err_and(|e| e.closed) {
            // The crash handling fails the session.
            return;
        }
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        session.replaying = false;
        match result {
            Ok(opened) => {
                session.acp = Some(opened.session_id.clone());
                if let Some(modes) = &opened.modes {
                    session.modes = modes.clone();
                }
                self.by_acp.insert(opened.session_id.clone(), id.clone());
                self.emit(&id, SessionEvent::AgentSessionId(opened.session_id.clone()));
                self.emit(&id, SessionEvent::Connected(true));
                match how {
                    OpenHow::CannotResume => {
                        self.apply(&id, Update::Notice(Notice::CannotResume));
                        self.apply(&id, Update::Notice(Notice::NewConversation));
                    }
                    OpenHow::ContextLost => {
                        self.apply(&id, Update::Notice(Notice::ContextLost));
                        self.apply(&id, Update::Notice(Notice::NewConversation));
                    }
                    OpenHow::New | OpenHow::Load | OpenHow::Resume => {}
                }
                if let Some(modes) = opened.modes {
                    self.emit(&id, SessionEvent::Modes(modes));
                }
                if let Some(config) = opened.config {
                    self.emit(&id, SessionEvent::Config(config));
                }
                // Updates that arrived before the id was known (R2).
                for update in self.buffered.remove(&opened.session_id).unwrap_or_default() {
                    self.update(&id, update);
                }
                self.set_state(&id, SessionState::Idle);
                // Choices made while opening, after the agent's own state.
                let (mode, config) = self
                    .sessions
                    .get_mut(&id)
                    .map(|s| (s.queued_mode.take(), std::mem::take(&mut s.queued_config)))
                    .unwrap_or_default();
                if let Some(mode) = mode {
                    self.set_mode(id.clone(), mode);
                }
                for (option, value) in config {
                    self.set_config(id.clone(), option, value);
                }
                let queued = self
                    .sessions
                    .get_mut(&id)
                    .and_then(|s| s.queued_prompt.take());
                if let Some(text) = queued {
                    self.prompt(&id, text);
                }
            }
            Err(error) => {
                if let Some(acp) = self
                    .by_acp
                    .iter()
                    .find(|(_, s)| **s == id)
                    .map(|(a, _)| a.clone())
                {
                    self.by_acp.remove(&acp);
                }
                match how {
                    OpenHow::Load | OpenHow::Resume => {
                        // Start a new conversation with the transcript kept.
                        let workdir = session.workdir.clone();
                        let future = self.conn.new_session(workdir);
                        self.pending.push(
                            future
                                .map(move |result| Done::Opened {
                                    session: id,
                                    how: OpenHow::ContextLost,
                                    result,
                                })
                                .boxed(),
                        );
                    }
                    _ => {
                        let notice = if error.is_auth_required() {
                            Notice::LoginNeeded {
                                message: error.message.clone(),
                                methods: self.info.login_methods.clone(),
                            }
                        } else {
                            Notice::Failed {
                                reason: error.message.clone(),
                                stderr_hint: self.stderr_hint(),
                            }
                        };
                        self.apply(&id, Update::Notice(notice));
                        self.set_state(
                            &id,
                            SessionState::Failed {
                                reason: error.message,
                            },
                        );
                    }
                }
            }
        }
    }

    fn stderr_hint(&self) -> Option<String> {
        self.child
            .lock()
            .expect("child lock")
            .as_ref()
            .and_then(AgentChild::stderr_hint)
    }

    fn prompt(&mut self, id: &SessionId, text: String) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(acp) = session.acp.clone() else {
            if session.state == SessionState::Starting {
                session.queued_prompt = Some(text);
            }
            return;
        };
        if session.state != SessionState::Idle {
            return;
        }
        session.turn += 1;
        session.turn_changes = 0;
        session.prompting = true;
        session.cancel_requested = false;
        let turn = session.turn;
        self.emit(id, SessionEvent::TurnStarted(turn));
        self.apply(id, Update::UserPrompt(text.clone()));
        self.set_state(id, SessionState::Running);
        let session = id.clone();
        self.pending.push(
            self.conn
                .prompt(&acp, text)
                .map(move |result| Done::Prompted {
                    session,
                    turn,
                    result,
                })
                .boxed(),
        );
    }

    fn prompted(&mut self, id: SessionId, turn: u32, result: Result<acp::Prompted, AcpError>) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        if session.turn != turn || !session.prompting {
            return;
        }
        if result.as_ref().is_err_and(|e| e.closed) {
            // The crash handling ends the turn with "Disconnected".
            return;
        }
        session.prompting = false;
        let cancelled = session.cancel_requested;
        if let Ok(acp::Prompted {
            tokens: Some(tokens),
            ..
        }) = &result
        {
            let usage = SessionUsage {
                tokens: Some(*tokens),
                ..SessionUsage::default()
            };
            self.emit(&id, SessionEvent::Usage(usage));
        }
        let notice = match result.map(|p| p.stop) {
            Ok(acp::StopReason::EndTurn) => None,
            Ok(acp::StopReason::Cancelled) => Some(Notice::Stopped),
            Ok(acp::StopReason::Other(reason)) => Some(Notice::TurnEnded { reason }),
            Err(e) if cancelled && e.is_abort() => Some(Notice::Stopped),
            Err(e) if e.is_auth_required() => Some(Notice::LoginNeeded {
                message: e.message,
                methods: self.info.login_methods.clone(),
            }),
            Err(e) => Some(Notice::Failed {
                reason: e.message,
                stderr_hint: None,
            }),
        };
        self.end_turn(&id, notice);
    }

    /// Ends the session's turn: open requests are cancelled, the notice and
    /// the turn summary added, and the session is Idle.
    fn end_turn(&mut self, id: &SessionId, notice: Option<Notice>) {
        self.cancel_requests(id);
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.prompting = false;
        let (turn, changed) = (session.turn, session.turn_changes > 0);
        let running: Vec<String> = session
            .conversation
            .entries()
            .iter()
            .filter_map(|e| match e {
                Entry::Tool(t) if !t.status.is_finished() => Some(t.id.clone()),
                _ => None,
            })
            .collect();
        if notice == Some(Notice::Stopped) {
            for tool in running {
                self.apply(
                    id,
                    Update::ToolCallUpdate(ToolCallFields {
                        id: tool,
                        status: Some(ToolStatus::Cancelled),
                        ..Default::default()
                    }),
                );
            }
        }
        if let Some(notice) = notice {
            self.apply(id, Update::Notice(notice));
        }
        if changed {
            self.apply(id, Update::TurnSummary { turn });
        }
        self.apply(id, Update::TurnEnd);
        self.set_state(id, SessionState::Idle);
    }

    /// Every pending permission of the session is answered Cancelled.
    fn cancel_requests(&mut self, id: &SessionId) {
        let requests: Vec<RequestId> = self
            .permissions
            .iter()
            .filter(|(_, p)| p.session == *id)
            .map(|(r, _)| *r)
            .collect();
        for request in requests {
            if let Some(p) = self.permissions.remove(&request) {
                p.abort.abort();
                (p.reply)(None);
            }
            self.apply(
                id,
                Update::PermissionState {
                    id: request,
                    state: PermissionState::Cancelled,
                },
            );
        }
    }

    fn cancel(&mut self, id: &SessionId) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if !session.prompting {
            return;
        }
        session.cancel_requested = true;
        let turn = session.turn;
        if let Some(acp) = &session.acp {
            self.conn.cancel(acp);
        }
        self.cancel_requests(id);
        self.refresh_state(id);
        let session = id.clone();
        self.pending.push(
            sleep(self.timeouts.cancel_end)
                .map(move |_| Done::CancelTimeout { session, turn })
                .boxed(),
        );
    }

    fn decide(&mut self, id: &SessionId, request: RequestId, option: String) {
        let valid = self
            .permissions
            .get(&request)
            .is_some_and(|p| p.session == *id && p.options.iter().any(|o| o.id == option));
        if !valid {
            return;
        }
        let pending = self.permissions.remove(&request).expect("checked above");
        let kind = pending
            .options
            .iter()
            .find(|o| o.id == option)
            .map(|o| o.kind)
            .expect("checked above");
        pending.abort.abort();
        (pending.reply)(Some(option.clone()));
        self.apply(
            id,
            Update::PermissionState {
                id: request,
                state: PermissionState::Decided { option, kind },
            },
        );
        self.refresh_state(id);
    }

    fn close(&mut self, id: &SessionId) {
        self.cancel_requests(id);
        if let Some(session) = self.sessions.remove(id) {
            if session.prompting
                && let Some(acp) = &session.acp
            {
                self.conn.cancel(acp);
            }
            if let Some(acp) = session.acp {
                self.by_acp.remove(&acp);
            }
        }
        self.emit(id, SessionEvent::Ended { reason: None });
        let live = self
            .sessions
            .values()
            .filter(|s| s.state.is_live_turn())
            .count();
        self.idle.set_live(live);
    }

    fn shutdown(&mut self, idle: bool) {
        let ids: Vec<SessionId> = self.sessions.keys().cloned().collect();
        for id in &ids {
            self.cancel_requests(id);
            let live = self.sessions.get(id).is_some_and(|s| s.prompting);
            if live {
                self.end_turn(id, Some(Notice::Stopped));
            }
            self.emit(id, SessionEvent::Connected(false));
        }
        self.idle.set_live(0);
        self.emit_process(ProcessEvent::Stopped { idle });
    }

    /// The connection closed: every session with a live turn is told, and
    /// each reconnects on demand (R9).
    fn crashed(&mut self) {
        let (reason, hint) = self.exit_report("the agent exited".into());
        let ids: Vec<SessionId> = self.sessions.keys().cloned().collect();
        for id in &ids {
            for (_, p) in self.permissions.drain().filter(|(_, p)| p.session == *id) {
                p.abort.abort();
            }
            let Some(session) = self.sessions.get_mut(id) else {
                continue;
            };
            if session.state == SessionState::Starting {
                fail_session(&self.events, id, &reason, hint.clone());
                continue;
            }
            if session.prompting {
                session.prompting = false;
                session.conversation.cancel_pending();
                self.apply(
                    id,
                    Update::Notice(Notice::Disconnected {
                        stderr_hint: hint.clone(),
                    }),
                );
                self.set_state(id, SessionState::Idle);
            }
            self.emit(id, SessionEvent::Connected(false));
        }
        self.idle.set_live(0);
        self.emit_process(ProcessEvent::Crashed {
            reason,
            stderr_hint: hint,
        });
    }

    fn done(&mut self, done: Done) {
        match done {
            Done::Opened {
                session,
                how,
                result,
            } => self.opened(session, how, result),
            Done::Prompted {
                session,
                turn,
                result,
            } => self.prompted(session, turn, result),
            Done::Listed { cwd, result } => {
                // An agent that fails to list adds nothing to the history.
                let sessions = result.unwrap_or_default();
                let _ = self
                    .events
                    .unbounded_send(AgentEvent::Listed { cwd, sessions });
            }
            // A failed read keeps the last snapshot.
            Done::Quota(Ok(pools)) => {
                let _ = self.events.unbounded_send(AgentEvent::Quota(pools));
            }
            Done::Quota(Err(_)) => {}
            Done::PermissionCancelled(request) => {
                if let Some(p) = self.permissions.remove(&request) {
                    (p.reply)(None);
                    let id = p.session;
                    self.apply(
                        &id,
                        Update::PermissionState {
                            id: request,
                            state: PermissionState::Cancelled,
                        },
                    );
                    self.refresh_state(&id);
                }
            }
            Done::ReadTimeout(request) => self.answer_read(request, None),
            Done::WriteTimeout(request) => self.answer_write(request, false),
            Done::CancelTimeout { session, turn } => {
                let stuck = self
                    .sessions
                    .get(&session)
                    .is_some_and(|s| s.turn == turn && s.prompting);
                if stuck {
                    self.end_turn(&session, Some(Notice::Stopped));
                }
            }
            Done::ModeSet {
                session,
                mode,
                result,
            } => {
                if result.is_ok()
                    && let Some(s) = self.sessions.get_mut(&session)
                {
                    s.modes.current = Some(mode);
                    let modes = s.modes.clone();
                    self.emit(&session, SessionEvent::Modes(modes));
                }
            }
            Done::ConfigSet { session, result } => {
                if let Ok(config) = result {
                    self.emit(&session, SessionEvent::Config(config));
                }
            }
            Done::Authenticated | Done::Nothing => {}
        }
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Quota(pools) => {
                let _ = self.events.unbounded_send(AgentEvent::Quota(pools));
            }
            Incoming::Update { session, update } => match self.by_acp.get(&session).cloned() {
                Some(id) => self.update(&id, update),
                None => self.buffered.entry(session).or_default().push(update),
            },
            Incoming::Permission {
                session,
                tool_call,
                kind,
                options,
                reply,
                cancelled,
            } => {
                let Some(id) = self.by_acp.get(&session).cloned() else {
                    reply(None);
                    return;
                };
                self.permission(id, tool_call, kind, options, reply, cancelled);
            }
            Incoming::Read {
                session,
                path,
                line,
                limit,
                reply,
            } => {
                let Some(id) = self.by_acp.get(&session).cloned() else {
                    reply(Err(FsError::InvalidParams("unknown session".into())));
                    return;
                };
                let path = match self.contained(&id, &path) {
                    Ok(path) => path,
                    Err(e) => return reply(Err(e)),
                };
                let request = self.request_id();
                self.reads.insert(
                    request,
                    PendingRead {
                        path: path.clone(),
                        line,
                        limit,
                        reply,
                    },
                );
                self.emit(&id, SessionEvent::FileReadRequested { request, path });
                self.pending.push(
                    sleep(self.timeouts.file_answer)
                        .map(move |_| Done::ReadTimeout(request))
                        .boxed(),
                );
            }
            Incoming::Write {
                session,
                path,
                content,
                reply,
            } => {
                let Some(id) = self.by_acp.get(&session).cloned() else {
                    reply(Err(FsError::InvalidParams("unknown session".into())));
                    return;
                };
                let path = match self.contained(&id, &path) {
                    Ok(path) => path,
                    Err(e) => return reply(Err(e)),
                };
                let request = self.request_id();
                let before = std::fs::read_to_string(&path).ok();
                self.writes.insert(
                    request,
                    PendingWrite {
                        session: id.clone(),
                        path: path.clone(),
                        before,
                        content: content.clone(),
                        reply,
                    },
                );
                self.emit(
                    &id,
                    SessionEvent::FileWriteRequested {
                        request,
                        path,
                        text: content,
                    },
                );
                self.pending.push(
                    sleep(self.timeouts.file_answer)
                        .map(move |_| Done::WriteTimeout(request))
                        .boxed(),
                );
            }
        }
    }

    /// The path rule (R4, FR-012): absolute, and inside the session's
    /// directory once symlinks are resolved; a missing file through its
    /// parent.
    fn contained(&self, id: &SessionId, path: &Path) -> Result<PathBuf, FsError> {
        let session = self
            .sessions
            .get(id)
            .ok_or_else(|| FsError::InvalidParams("unknown session".into()))?;
        contained(&session.workdir, path)
    }

    fn update(&mut self, id: &SessionId, update: AgentUpdate) {
        let (replaying, shown) = self
            .sessions
            .get(id)
            .map_or((false, false), |s| (s.replaying, s.show_replay));
        // A title or the commands count even while history replays unseen.
        let update = match update {
            AgentUpdate::Title(title) => return self.emit(id, SessionEvent::Title(title)),
            AgentUpdate::Commands(c) => return self.emit(id, SessionEvent::Commands(c)),
            update => update,
        };
        if replaying && !shown {
            return;
        }
        match update {
            // A replayed edit is history, not a change to review.
            AgentUpdate::Conversation(update) if replaying => self.apply(id, update),
            AgentUpdate::Conversation(update) => {
                let tool = match &update {
                    Update::ToolCall(f) | Update::ToolCallUpdate(f) => Some(f.id.clone()),
                    _ => None,
                };
                let was = tool.as_ref().and_then(|t| {
                    self.sessions
                        .get(id)?
                        .conversation
                        .tool_call(t)
                        .map(|c| c.status)
                });
                self.apply(id, update);
                if let Some(tool) = tool {
                    self.snapshot(id, &tool, was);
                }
            }
            AgentUpdate::Mode(mode) => {
                if let Some(s) = self.sessions.get_mut(id) {
                    s.modes.current = Some(mode);
                    let modes = s.modes.clone();
                    self.emit(id, SessionEvent::Modes(modes));
                }
            }
            AgentUpdate::Config(config) => self.emit(id, SessionEvent::Config(config)),
            AgentUpdate::Usage { context, cost } => {
                let usage = SessionUsage {
                    context: Some(context),
                    tokens: None,
                    cost: cost
                        .as_ref()
                        .map(|(amount, currency)| SessionUsage::format_cost(*amount, currency)),
                    spent: cost.map(|(amount, currency)| {
                        (
                            (amount.max(0.) * 100.).round() as u64,
                            currency.to_ascii_uppercase(),
                        )
                    }),
                };
                self.emit(id, SessionEvent::Usage(usage));
            }
            AgentUpdate::Title(_) | AgentUpdate::Commands(_) => {}
        }
    }

    /// Edits the agent writes itself are captured by snapshot (R5): the
    /// targets' texts when the call starts, compared with the disk when it
    /// ends; a call that arrives already finished uses the old text it sent.
    fn snapshot(&mut self, id: &SessionId, tool: &str, was: Option<ToolStatus>) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(call) = session.conversation.tool_call(tool).cloned() else {
            return;
        };
        if !call.kind.changes_files() {
            return;
        }
        let workdir = session.workdir.clone();
        let inside = |p: &PathBuf| contained(&workdir, p).ok();
        if !call.status.is_finished() {
            let taken = session.snapshots.entry(call.id.clone()).or_default();
            for path in call.targets().iter().filter_map(inside) {
                if !taken.iter().any(|(p, _)| *p == path) {
                    let text = std::fs::read_to_string(&path).ok();
                    taken.push((path, text));
                }
            }
            return;
        }
        if was.is_some_and(ToolStatus::is_finished) {
            return;
        }
        let befores: Vec<(PathBuf, Option<String>)> = match session.snapshots.remove(&call.id) {
            Some(taken) => taken,
            None => call
                .diffs
                .iter()
                .filter_map(|d| Some((inside(&d.path)?, d.old_text.clone())))
                .collect(),
        };
        let turn = session.turn;
        let mut changed = Vec::new();
        for (path, before) in befores {
            let after = std::fs::read_to_string(&path).ok();
            if after != before {
                session.turn_changes += 1;
                changed.push(SessionEvent::FileChanged {
                    turn,
                    path,
                    before,
                    after,
                    source: ChangeSource::Snapshot,
                });
            }
        }
        for event in changed {
            self.emit(id, event);
        }
    }

    fn permission(
        &mut self,
        id: SessionId,
        tool_call: ToolCallFields,
        kind: PermissionKind,
        options: Vec<crate::PermissionOption>,
        reply: Reply<Option<String>>,
        cancelled: BoxFuture<'static, ()>,
    ) {
        let tool_id = tool_call.id.clone();
        self.apply(&id, Update::ToolCallUpdate(tool_call));
        let call = self
            .sessions
            .get(&id)
            .and_then(|s| s.conversation.tool_call(&tool_id).cloned());
        // A new request on the same tool call replaces the pending one (R5).
        let replaced: Vec<RequestId> = self
            .sessions
            .get(&id)
            .map(|s| {
                s.conversation
                    .entries()
                    .iter()
                    .filter_map(|e| match e {
                        Entry::Permission(p)
                            if p.tool_call == tool_id && p.state == PermissionState::Pending =>
                        {
                            Some(p.id)
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for old in replaced {
            if let Some(p) = self.permissions.remove(&old) {
                p.abort.abort();
                (p.reply)(None);
            }
        }
        let request = self.request_id();
        let entry = |state, reason| PermissionRequest {
            id: request,
            tool_call: tool_id.clone(),
            title: call.as_ref().map(|c| c.title.clone()).unwrap_or_default(),
            kind,
            command: call.as_ref().and_then(|c| c.command.clone()),
            diffs: call.as_ref().map(|c| c.diffs.clone()).unwrap_or_default(),
            options: options.clone(),
            state,
            reason,
        };
        // The user's standing settings answer first (`015` R1).
        if let Some(session) = self.sessions.get(&id) {
            let paths = call
                .as_ref()
                .map(|c| {
                    c.locations
                        .iter()
                        .chain(c.diffs.iter().map(|d| &d.path))
                        .map(|p| permissions::resolve_path(&session.workdir, p))
                        .collect()
                })
                .unwrap_or_default();
            let decision = session.policy.decide(&permissions::Call {
                kind,
                command: call.as_ref().and_then(|c| c.command.clone()),
                paths,
            });
            let pick = |kinds: &[PermissionOptionKind]| {
                kinds
                    .iter()
                    .find_map(|k| options.iter().find(|o| o.kind == *k))
                    .map(|o| (o.id.clone(), o.kind))
            };
            let answer = match decision {
                Decision::Allow { reason } => pick(&[PermissionOptionKind::AllowOnce])
                    .map(|(option, kind)| (Some((option, kind)), reason)),
                Decision::Deny { reason } => Some((
                    pick(&[
                        PermissionOptionKind::RejectOnce,
                        PermissionOptionKind::RejectAlways,
                    ]),
                    reason,
                )),
                Decision::Ask => None,
            };
            if let Some((choice, reason)) = answer {
                let state = match &choice {
                    Some((option, kind)) => PermissionState::Decided {
                        option: option.clone(),
                        kind: *kind,
                    },
                    None => PermissionState::Cancelled,
                };
                reply(choice.map(|(option, _)| option));
                self.apply(&id, Update::Permission(entry(state, Some(reason))));
                self.refresh_state(&id);
                return;
            }
        }
        let (cancelled, abort) = abortable(cancelled);
        self.pending.push(
            cancelled
                .map(move |r| match r {
                    Ok(()) => Done::PermissionCancelled(request),
                    Err(_) => Done::Nothing,
                })
                .boxed(),
        );
        self.permissions.insert(
            request,
            PendingPermission {
                session: id.clone(),
                options: options.clone(),
                reply,
                abort,
            },
        );
        self.apply(
            &id,
            Update::Permission(entry(PermissionState::Pending, None)),
        );
        self.refresh_state(&id);
    }

    fn answer_read(&mut self, request: RequestId, text: Option<String>) {
        let Some(read) = self.reads.remove(&request) else {
            return;
        };
        let text = match text {
            Some(text) => Ok(text),
            None => std::fs::read_to_string(&read.path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    FsError::NotFound(format!("{} not found", read.path.display()))
                }
                _ => FsError::Internal(e.to_string()),
            }),
        };
        (read.reply)(text.and_then(|t| slice_lines(&t, read.line, read.limit)));
    }

    fn answer_write(&mut self, request: RequestId, written: bool) {
        let Some(write) = self.writes.remove(&request) else {
            return;
        };
        if !written {
            let result = write
                .path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&write.path, &write.content));
            if let Err(e) = result {
                (write.reply)(Err(FsError::Internal(e.to_string())));
                return;
            }
        }
        (write.reply)(Ok(()));
        let Some(session) = self.sessions.get_mut(&write.session) else {
            return;
        };
        session.turn_changes += 1;
        let turn = session.turn;
        self.emit(
            &write.session,
            SessionEvent::FileChanged {
                turn,
                path: write.path,
                before: write.before,
                after: Some(write.content),
                source: ChangeSource::FsWrite,
            },
        );
    }
}

/// See [`Driver::contained`].
fn contained(workdir: &Path, path: &Path) -> Result<PathBuf, FsError> {
    if !path.is_absolute() {
        return Err(FsError::InvalidParams(format!(
            "{} is not an absolute path",
            path.display()
        )));
    }
    let canonical = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(_) => {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(FsError::InvalidParams("no file name".into()));
            };
            let mut existing = parent.to_path_buf();
            let mut rest = vec![name.to_owned()];
            // Walk up to the nearest existing ancestor.
            let base = loop {
                match std::fs::canonicalize(&existing) {
                    Ok(base) => break base,
                    Err(_) => match (existing.parent(), existing.file_name()) {
                        (Some(up), Some(name)) => {
                            rest.push(name.to_owned());
                            existing = up.to_path_buf();
                        }
                        _ => return Err(FsError::InvalidParams("bad path".into())),
                    },
                }
            };
            rest.iter().rev().fold(base, |p, n| p.join(n))
        }
    };
    if canonical.starts_with(workdir) {
        Ok(canonical)
    } else {
        Err(FsError::InvalidParams(format!(
            "{} is outside the session's folder",
            path.display()
        )))
    }
}

/// `line` and `limit` of `fs/read_text_file`, 1-based; a start past the end
/// is invalid (Zed).
fn slice_lines(text: &str, line: Option<u32>, limit: Option<u32>) -> Result<String, FsError> {
    if line.is_none() && limit.is_none() {
        return Ok(text.to_owned());
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let start = line.unwrap_or(1).max(1) as usize - 1;
    if start > lines.len() || (start == lines.len() && start > 0) {
        return Err(FsError::InvalidParams(format!(
            "line {} is past the end ({} lines)",
            start + 1,
            lines.len()
        )));
    }
    let end = limit.map_or(lines.len(), |l| (start + l as usize).min(lines.len()));
    Ok(lines[start..end].concat())
}

#[cfg(test)]
mod tests;
