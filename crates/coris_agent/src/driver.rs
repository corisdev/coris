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
use futures::future::{AbortHandle, BoxFuture, Shared, abortable};
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};

use crate::CompactionStatus;
use crate::acp::{
    self, AcpError, AgentInfo, AgentUpdate, Conn, FsError, Incoming, Initialized, Opened, Reply,
    TurnChange, Version, Workdirs,
};
use crate::between::{SessionStep, StepState, Why};
use crate::compose::{OutgoingMessage, compose_prompt};
use crate::conversation::{
    Change, CheckpointRef, Conversation, Entry, Notice, PermissionKind, PermissionOptionKind,
    PermissionRequest, PermissionState, Restore, ToolCallFields, ToolStatus, Update,
};
use crate::mcp::own;
use crate::permissions::{self, Decision, Policy};
use crate::process::{self, AgentChild, Pipes, Spawn, TrafficLog};
use crate::pull_request::PrLine;
use crate::queue::TurnOutcome;
use crate::review::ChangeSource;
use crate::tests_line::TestsLine;
use crate::{
    AccountState, AgentDefinition, Choice, ConfigChoice, ConfigKind, FolderChange, ListedSession,
    Logins, QuotaPool, RequestId, SessionId, SessionModes, SessionState, SessionUsage,
    SlashCommand, kept_choices, sleep,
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
    /// Remote Control went on, or off with `None` (`040`).
    RemoteControl(Option<crate::RemoteControl>),
    /// The agent asks for something with another session (`089`). The UI
    /// decides and answers with [`AgentProcess::show_step`] or
    /// [`AgentProcess::end_call`].
    SessionCall {
        request: RequestId,
        /// The agent's own report of the call.
        tool_call: Option<String>,
        asked: crate::between::Asked,
    },
    /// The agent does not wait for the call any more. If it was shown, its
    /// entry has ended.
    CallGone(RequestId),
    /// The conversation was cleared: the UI empties its copy.
    Cleared,
    /// What the agent reported the session uses; a `None` part is
    /// unchanged.
    Usage(SessionUsage),
    /// A turn started: the previous turn's unreviewed hunks count as kept.
    TurnStarted(u32),
    /// The title the agent gave the session.
    Title(String),
    /// The MCP servers Claude Code reports at the start of a turn (`052`).
    McpInit(crate::mcp::session::Init),
    /// Claude Code says MCP servers failed to start (`052` R5).
    McpNotice(crate::mcp::session::McpNotice),
    /// The agent took the message just sent: its first update of the turn,
    /// or the prompt's answer (spec Assumptions).
    Accepted,
    /// The message just sent could not go out.
    SendFailed {
        reason: String,
    },
    /// The agent did not take a choice for one of its options, or no longer
    /// has the option (`085` FR-005). [`SessionEvent::Config`] came before
    /// with what holds, and the choices still waiting were dropped.
    ChoiceRefused {
        choice: Choice,
        reason: String,
    },
    /// A message that waited for a choice did not go out and is no longer in
    /// the conversation.
    Unsent(OutgoingMessage),
    /// The folders added to the session, as the agent has them (`085`).
    Folders(Vec<PathBuf>),
    /// The list that waits to take their place, or `None` when none does any
    /// more.
    FoldersWaiting(Option<Vec<PathBuf>>),
    /// The session was opened as a fork of `from`.
    Forked {
        from: SessionId,
    },
    /// What the agent offers, when the session opens.
    Caps(crate::AgentCaps),
    /// The agent could not take the steer into the running turn and the
    /// message goes as a prompt.
    SteerFellBack,
    /// The turn that got findings of a code review to fix ended (`087`):
    /// which of their files differ since it began, and the agent's last
    /// line or why it ended. Comes before [`SessionEvent::TurnEnded`].
    FixEnded {
        turn: u32,
        differs: Vec<PathBuf>,
        last: String,
    },
    /// A turn ended, and how, for the queue (FR-002).
    TurnEnded(TurnOutcome),
    /// The commands the agent offers in the session, all of them.
    Commands(Vec<SlashCommand>),
    /// The next message the agent suggests, or `None` when it withdraws it
    /// (`059`). Never part of the conversation.
    Suggestion(Option<String>),
    /// No checkpoint could be saved before the message just sent; it went
    /// out anyway (`064` US1.6). A saved one reaches the conversation.
    CheckpointFailed(String),
    /// A cut asked with [`AgentProcess::cut`] is done, or was refused with
    /// the agent's reason (`064`).
    Cut(Result<(), String>),
    /// A background task of the session or of its sub-agents (`073`), for
    /// [`crate::TaskList::apply`].
    Task(crate::TaskChange),
    Ended {
        reason: Option<String>,
    },
}

// `SessionEvent::Usage` carries a whole `SessionUsage`; events are moved, not
// stored in bulk, so the size gap is not worth a Box at every use.
#[allow(clippy::large_enum_variant)]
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
    /// What the agent offers around its login, once it is ready (`085`).
    Logins(Logins),
    /// Who is logged in, pushed by the agent or answering
    /// [`AgentProcess::refresh_account`]; it replaces the last one.
    Account(AccountState),
    /// [`AgentProcess::authenticate`] is done, or failed with the agent's
    /// reason.
    LoginEnded(Result<(), String>),
    /// [`AgentProcess::logout`] is done, or failed with the agent's reason.
    LogoutEnded(Result<(), String>),
}

/// Why a hidden command did not run (`040` US7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HiddenError {
    /// A turn runs, or another hidden command does.
    Busy,
    /// The agent does not offer the command.
    Unsupported,
    Failed(String),
}

/// The Claude adapter sends a local command's answer twice, as the message
/// and again as the result; the text said twice is one answer.
fn once(text: String) -> String {
    let t = text.trim();
    let mid = t.len() / 2;
    if t.len() > 1 && t.is_char_boundary(mid) && t[..mid].trim() == t[mid..].trim() {
        return t[..mid].trim().to_owned();
    }
    text
}

/// A hidden command that runs: the answer being gathered.
struct HiddenCapture {
    text: String,
    reply: futures::channel::oneshot::Sender<Result<String, HiddenError>>,
}

enum AgentCommand {
    /// See [`AgentProcess::set_suggestions`].
    SetSuggestions(bool),
    /// One sub-agent, or (`None`) every running one.
    StopSubagent {
        session: SessionId,
        subagent: Option<String>,
    },
    StopTask {
        session: SessionId,
        task: crate::TaskId,
    },
    Open {
        session: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        turn: u32,
        replay: bool,
        /// After the CLI had the session (`012` R3): of a `session/load`
        /// replay, only what follows this many user messages is shown.
        tail_after: Option<usize>,
        /// Sent once open, before any message (`085` R3).
        choices: Vec<Choice>,
    },
    /// The session goes to the agent's CLI (`012` R2).
    HandOff {
        session: SessionId,
    },
    List {
        cwd: PathBuf,
    },
    Quota,
    Account,
    Logout,
    Prompt {
        session: SessionId,
        message: OutgoingMessage,
    },
    Hidden {
        session: SessionId,
        text: String,
        reply: futures::channel::oneshot::Sender<Result<String, HiddenError>>,
    },
    Steer {
        session: SessionId,
        message: OutgoingMessage,
    },
    Fork {
        source: SessionId,
        session: SessionId,
        cursor: Option<String>,
        workdir: PathBuf,
        /// A side chat's fork (`029`): read only, switched to this mode.
        side: Option<Option<String>>,
        /// The agent's session to fork instead of the source's own (an
        /// Earlier attempt's, `064`).
        source_acp: Option<String>,
    },
    SetCheckpoints {
        session: SessionId,
        on: bool,
    },
    Cut {
        session: SessionId,
        ix: usize,
        restore: Box<Restore>,
    },
    MarkRestored {
        session: SessionId,
        restore: Box<Restore>,
    },
    Uncut {
        session: SessionId,
        ix: usize,
    },
    CloseSide {
        session: SessionId,
    },
    /// A draft's session (`031`): new, read only, refusing every request.
    OpenDraft {
        session: SessionId,
        workdir: PathBuf,
    },
    SetReadOnly {
        session: SessionId,
        read_only: bool,
    },
    Clear {
        session: SessionId,
    },
    Cancel {
        session: SessionId,
    },
    Decide {
        session: SessionId,
        request: RequestId,
        option: Option<String>,
    },
    /// The user answers a question, form or link (`040`).
    Answer {
        session: SessionId,
        request: RequestId,
        reply: crate::QuestionReply,
    },
    SetPolicy {
        session: SessionId,
        policy: Box<Policy>,
    },
    SetMcp {
        session: SessionId,
        launch: Box<crate::mcp::McpLaunch>,
    },
    SetFolders {
        session: SessionId,
        folders: Vec<PathBuf>,
        change: FolderChange,
    },
    KeepFolders {
        session: SessionId,
    },
    TellFolders {
        session: SessionId,
        text: String,
    },
    AnswerRead {
        request: RequestId,
        text: Option<String>,
    },
    AnswerWrite {
        request: RequestId,
        written: bool,
    },
    ShowStep {
        session: SessionId,
        step: Box<SessionStep>,
    },
    Note {
        session: SessionId,
        line: PrLine,
    },
    ShowTests {
        session: SessionId,
        line: TestsLine,
    },
    EndCall {
        session: SessionId,
        step: Box<SessionStep>,
        text: String,
        error: bool,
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
    /// A turn another client started ends after this long without an update
    /// (040 R3).
    pub remote_quiet: Duration,
    /// A task asked to stop runs again after this long (`073` R6).
    pub task_stop: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            still_starting: Duration::from_secs(20),
            file_answer: Duration::from_secs(2),
            cancel_end: Duration::from_secs(10),
            remote_quiet: Duration::from_secs(120),
            task_stop: Duration::from_secs(10),
        }
    }
}

/// Time since the last live turn or background work (R9 idle stop).
#[derive(Debug)]
struct IdleClock {
    live: AtomicUsize,
    /// Sessions with Remote Control on: the agent stays while it is (040 R3).
    remote: AtomicUsize,
    /// Background tasks, and sub-agents in the background: what the agent
    /// leaves running ends with its process (`073` R7).
    work: AtomicUsize,
    since: Mutex<Instant>,
}

impl IdleClock {
    /// The agent said something: it is not idle.
    fn touch(&self) {
        *self.since.lock().expect("idle clock lock") = Instant::now();
    }

    fn set_remote(&self, remote: usize) {
        let before = self.remote.swap(remote, Ordering::Relaxed);
        if before > 0 && remote == 0 {
            self.touch();
        }
    }

    fn set_live(&self, live: usize) {
        let before = self.live.swap(live, Ordering::Relaxed);
        if before > 0 && live == 0 {
            *self.since.lock().expect("idle clock lock") = Instant::now();
        }
    }

    fn set_work(&self, work: usize) {
        let before = self.work.swap(work, Ordering::Relaxed);
        if before > 0 && work == 0 {
            self.touch();
        }
    }

    fn idle_for(&self) -> Duration {
        let busy = [&self.live, &self.remote, &self.work];
        if busy.iter().any(|n| n.load(Ordering::Relaxed) > 0) {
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
        let suggestions = spawn.suggestions;
        let version = Self::version(&agent);
        Self::drive(
            agent,
            traffic,
            (timeouts, suggestions),
            version,
            move || match process::spawn(&spawn, &log) {
                Ok((child, pipes)) => Ok((Some(child), pipes)),
                Err(e) => Err(format!(
                    "failed to start {}: {e}",
                    spawn.command.program.display()
                )),
            },
        )
    }

    /// The scripted fake agent in this process, through the same driver;
    /// `suggestions` as [`Spawn::suggestions`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_process(
        agent: AgentDefinition,
        script: crate::testing::Script,
        suggestions: bool,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        Self::in_process_with(agent, script, (Timeouts::default(), suggestions))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn in_process_with(
        agent: AgentDefinition,
        script: crate::testing::Script,
        options: (Timeouts, bool),
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        let traffic = TrafficLog::new(Vec::new());
        let log = traffic.clone();
        let version = match script.v2 {
            true => Version::V2,
            false => Self::version(&agent),
        };
        Self::drive(agent, traffic, options, version, move || {
            let pipes = crate::testing::serve_in_process(script.clone(), log.clone());
            Ok((None, pipes))
        })
    }

    /// Background work is reported over version 2 only. Claude Code has it;
    /// Codex waits until its recordings show that nothing else changes, and
    /// an agent the user added stays as it was (`073` R1).
    fn version(agent: &AgentDefinition) -> Version {
        if agent.id == "claude-code" && agent.install.is_some() {
            Version::V2
        } else {
            Version::V1
        }
    }

    fn drive(
        agent: AgentDefinition,
        traffic: TrafficLog,
        (timeouts, suggestions): (Timeouts, bool),
        version: Version,
        connect: impl FnMut() -> Result<(Option<AgentChild>, Pipes), String> + Send + 'static,
    ) -> (AgentProcess, UnboundedReceiver<AgentEvent>) {
        let (commands, command_rx) = mpsc::unbounded();
        let (events, event_rx) = mpsc::unbounded();
        let idle = Arc::new(IdleClock {
            live: AtomicUsize::new(0),
            remote: AtomicUsize::new(0),
            work: AtomicUsize::new(0),
            since: Mutex::new(Instant::now()),
        });
        let clock = idle.clone();
        let thread = std::thread::Builder::new()
            .name(format!("coris-acp-{}", agent.id))
            .spawn(move || {
                run(
                    connect,
                    version,
                    command_rx,
                    events,
                    clock,
                    (timeouts, suggestions),
                )
            })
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
        self.open_after(session, workdir, resume, 0, false, Vec::new());
    }

    /// [`open`](Self::open) for a session whose turns so far end at `turn`,
    /// so new turns continue its numbering. With `replay`, the past
    /// conversation a `session/load` replays is shown (a session Coris has
    /// no copy of); otherwise it is dropped. `choices` are the values the
    /// session's options must have before a message goes out.
    pub fn open_after(
        &self,
        session: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        turn: u32,
        replay: bool,
        choices: Vec<Choice>,
    ) {
        self.send(AgentCommand::Open {
            session,
            workdir,
            resume,
            turn,
            replay,
            tail_after: None,
            choices,
        });
    }

    /// Opens the agent's session `resume` again after its CLI had it
    /// (`012` R3): the conversation Coris shows ends with `users` messages
    /// of the user, and of the agent's replay only the turns after those
    /// are added. With fewer in the replay, nothing is added and the
    /// session says its context was lost.
    pub fn reload(
        &self,
        session: SessionId,
        workdir: PathBuf,
        resume: String,
        turn: u32,
        users: usize,
    ) {
        self.send(AgentCommand::Open {
            session,
            workdir,
            resume: Some(resume),
            turn,
            replay: false,
            tail_after: Some(users),
            // What the CLI left it at.
            choices: Vec::new(),
        });
    }

    /// Gives the session to the agent's CLI (`012` R2): it is forgotten
    /// here without ending, and closed with the agent when the agent offers
    /// `session/close`, so the CLI is its only writer. Ignored during a
    /// turn. [`reload`](Self::reload) opens it again.
    pub fn hand_off(&self, session: &SessionId) {
        self.send(AgentCommand::HandOff {
            session: session.clone(),
        });
    }

    /// The call [`SessionEvent::SessionCall`] brought waits for the user:
    /// `step`, whose id is the request, is its entry (`089`).
    pub fn show_step(&self, session: &SessionId, step: SessionStep) {
        self.send(AgentCommand::ShowStep {
            session: session.clone(),
            step: Box::new(step),
        });
    }

    /// A line of Coris in the chat about the pull request (`074` R13); the
    /// agent is not told.
    pub fn note(&self, session: &SessionId, line: PrLine) {
        self.send(AgentCommand::Note {
            session: session.clone(),
            line,
        });
    }

    /// The tests after a turn (`082`): a new line in the chat, or the one
    /// with its id as it is now; the agent is not told.
    pub fn show_tests(&self, session: &SessionId, line: TestsLine) {
        self.send(AgentCommand::ShowTests {
            session: session.clone(),
            line,
        });
    }

    /// The call is over: `step` says what came of it and the agent is told
    /// `text`, as an error or not.
    pub fn end_call(&self, session: &SessionId, step: SessionStep, text: String, error: bool) {
        self.send(AgentCommand::EndCall {
            session: session.clone(),
            step: Box::new(step),
            text,
            error,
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

    /// `auth/status`, answered with [`AgentEvent::Account`] when the agent
    /// reports its account (`085`); nothing otherwise.
    pub fn refresh_account(&self) {
        self.send(AgentCommand::Account);
    }

    /// Logs the agent out on the whole computer, answered with
    /// [`AgentEvent::LogoutEnded`]. Only for the user who asked for just
    /// that (`085` FR-012).
    pub fn logout(&self) {
        self.send(AgentCommand::Logout);
    }

    /// Sends the message as a prompt. It enters the transcript at once and
    /// is `Sent` when the agent takes it, or `Failed` with its reason; a
    /// prompt sent during a turn is ignored (the queue holds it, FR-002).
    pub fn prompt(&self, session: &SessionId, message: OutgoingMessage) {
        self.hide_prompt(&message);
        self.send(AgentCommand::Prompt {
            session: session.clone(),
            message,
        });
    }

    /// Keeps the prompt an agent wrote for a part of its split out of the
    /// log (`090`), before it goes out or comes back in a replay.
    pub fn hide_prompt(&self, message: &OutgoingMessage) {
        if message.proposed_by.is_some() {
            self.traffic.hide_prompt(&message.text);
        }
    }

    /// Runs one of the agent's local commands (such as `/context`) without
    /// a turn: the answer comes back here and never joins the conversation
    /// (`040` R6). Refused while a turn runs and for a command the agent
    /// does not offer.
    pub fn hidden(
        &self,
        session: &SessionId,
        text: &str,
    ) -> futures::channel::oneshot::Receiver<Result<String, HiddenError>> {
        let (reply, answer) = futures::channel::oneshot::channel();
        self.send(AgentCommand::Hidden {
            session: session.clone(),
            text: text.to_owned(),
            reply,
        });
        answer
    }

    /// Sends the message into the running turn without stopping it. When the
    /// agent does not steer, or no turn runs, it goes as a prompt instead.
    pub fn steer(&self, session: &SessionId, message: OutgoingMessage) {
        self.send(AgentCommand::Steer {
            session: session.clone(),
            message,
        });
    }

    /// Opens `session` as a fork of `source` at a cursor the agent announced
    /// with fork (FR-006); the source is untouched. The new session emits
    /// `Forked { from }` once open, or fails with the reason.
    pub fn fork(&self, source: &SessionId, session: SessionId, cursor: String, workdir: PathBuf) {
        self.send(AgentCommand::Fork {
            source: source.clone(),
            session,
            cursor: Some(cursor),
            workdir,
            side: None,
            source_acp: None,
        });
    }

    /// Opens `session` as a fork of the agent's session `agent_session` at
    /// its end, such as the conversation an Earlier attempt kept aside
    /// (`064` R6); `source` is the Coris session it belonged to.
    pub fn fork_agent_session(
        &self,
        source: &SessionId,
        agent_session: String,
        session: SessionId,
        workdir: PathBuf,
    ) {
        self.send(AgentCommand::Fork {
            source: source.clone(),
            session,
            cursor: None,
            workdir,
            side: None,
            source_acp: Some(agent_session),
        });
    }

    /// Saves a checkpoint of the session's working copy before each of its
    /// prompts (`064` R2, R10).
    pub fn set_checkpoints(&self, session: &SessionId, on: bool) {
        self.send(AgentCommand::SetCheckpoints {
            session: session.clone(),
            on,
        });
    }

    /// Cuts the conversation before the user entry `ix` of the driver's
    /// copy (`064` US2.3, US3.4): the agent's conversation is forked aside
    /// when it can be, then rewound at the entry's cursor, and the entries
    /// from `ix` on become `restore`'s Earlier attempt. Answered with
    /// [`SessionEvent::Cut`].
    pub fn cut(&self, session: &SessionId, ix: usize, restore: Restore) {
        self.send(AgentCommand::Cut {
            session: session.clone(),
            ix,
            restore: Box::new(restore),
        });
    }

    /// Records a restore of the code alone: its divider with Undo.
    pub fn mark_restored(&self, session: &SessionId, restore: Restore) {
        self.send(AgentCommand::MarkRestored {
            session: session.clone(),
            restore: Box::new(restore),
        });
    }

    /// Undo of the restore at `ix` of the driver's copy: its entries come
    /// back and, when it kept the agent's conversation aside, the session
    /// continues that one (`064` R6).
    pub fn uncut(&self, session: &SessionId, ix: usize) {
        self.send(AgentCommand::Uncut {
            session: session.clone(),
            ix,
        });
    }

    /// Opens `session` as a side chat of `source` (`029`): a fork at the
    /// latest position the agent can, read only, switched to `mode` before
    /// it counts as open. Emits `Forked { from }`, or fails with the reason.
    pub fn fork_side(
        &self,
        source: &SessionId,
        session: SessionId,
        workdir: PathBuf,
        mode: Option<String>,
    ) {
        self.send(AgentCommand::Fork {
            source: source.clone(),
            session,
            cursor: None,
            workdir,
            side: Some(mode),
            source_acp: None,
        });
    }

    /// Ends a side chat's fork: its turn cancelled, then closed and deleted
    /// with the agent as far as it supports (`029` R5).
    pub fn close_side(&self, session: &SessionId) {
        self.send(AgentCommand::CloseSide {
            session: session.clone(),
        });
    }

    /// Opens a draft's session (`031` R1): `session/new` in `workdir`
    /// without suggestions, read only, every request refused, and switched
    /// to a mode that only reads (or asks) before a prompt sent after this
    /// goes out. Fails when every mode acts without asking. End it with
    /// [`close_side`](Self::close_side).
    pub fn open_draft(&self, session: SessionId, workdir: PathBuf) {
        self.send(AgentCommand::OpenDraft { session, workdir });
    }

    /// Whether sessions opened from now on may get suggested next messages
    /// (`059` R2); sessions already open keep what they were opened with.
    pub fn set_suggestions(&self, on: bool) {
        self.send(AgentCommand::SetSuggestions(on));
    }

    /// Keep as a session lifts a side chat's read-only rule (`029` R7).
    pub fn set_read_only(&self, session: &SessionId, read_only: bool) {
        self.send(AgentCommand::SetReadOnly {
            session: session.clone(),
            read_only,
        });
    }

    /// Starts the session's conversation again with an empty context in the
    /// same working directory (FR-015). Ignored during a turn.
    pub fn clear(&self, session: &SessionId) {
        self.send(AgentCommand::Clear {
            session: session.clone(),
        });
    }

    pub fn cancel(&self, session: &SessionId) {
        self.send(AgentCommand::Cancel {
            session: session.clone(),
        });
    }

    /// Stops sub-agent `subagent` of the session alone when the agent can,
    /// else the session's turn (`049` US2).
    pub fn stop_subagent(&self, session: &SessionId, subagent: &str) {
        self.send(AgentCommand::StopSubagent {
            session: session.clone(),
            subagent: Some(subagent.to_owned()),
        });
    }

    /// Stops every running sub-agent of the session, not the main agent.
    pub fn stop_subagents(&self, session: &SessionId) {
        self.send(AgentCommand::StopSubagent {
            session: session.clone(),
            subagent: None,
        });
    }

    /// Asks the agent to stop this background task only (`073` US2). What
    /// comes of it is told as [`SessionEvent::Task`].
    pub fn stop_task(&self, session: &SessionId, task: &crate::TaskId) {
        self.send(AgentCommand::StopTask {
            session: session.clone(),
            task: task.clone(),
        });
    }

    /// The user's answer to a permission request: one of its options, or
    /// `None` to refuse where the agent offers no option for that.
    pub fn decide(&self, session: &SessionId, request: RequestId, option: Option<String>) {
        self.send(AgentCommand::Decide {
            session: session.clone(),
            request,
            option,
        });
    }

    /// Answers a question, form or link the agent or a server asked.
    pub fn answer(&self, session: &SessionId, request: RequestId, reply: crate::QuestionReply) {
        self.send(AgentCommand::Answer {
            session: session.clone(),
            request,
            reply,
        });
    }

    /// What Coris answers on the session's behalf from now on (`015` R2).
    pub fn set_policy(&self, session: &SessionId, policy: Policy) {
        self.send(AgentCommand::SetPolicy {
            session: session.clone(),
            policy: Box::new(policy),
        });
    }

    /// The folders the session works in beside its own: real paths the user
    /// added and trusts, always the whole list (`085` R10). Sent before the
    /// session is opened, they go with its requests; an open session is
    /// opened again with them as `change` says, its conversation kept. Told
    /// with [`SessionEvent::FoldersWaiting`] and [`SessionEvent::Folders`].
    pub fn set_folders(&self, session: &SessionId, folders: Vec<PathBuf>, change: FolderChange) {
        self.send(AgentCommand::SetFolders {
            session: session.clone(),
            folders,
            change,
        });
    }

    /// Takes back a change of the folders that still waits. A folder that is
    /// no longer trusted leaves all the same.
    pub fn keep_folders(&self, session: &SessionId) {
        self.send(AgentCommand::KeepFolders {
            session: session.clone(),
        });
    }

    /// A line in the conversation about its folders.
    pub fn tell_folders(&self, session: &SessionId, text: String) {
        self.send(AgentCommand::TellFolders {
            session: session.clone(),
            text,
        });
    }

    /// The MCP servers the session's next `session/new`, load, resume, fork
    /// or clear passes, and its turned-off tools, refused from then on
    /// (`051`). Sent before the session is opened; kept until it closes.
    pub fn set_mcp(&self, session: &SessionId, launch: crate::mcp::McpLaunch) {
        self.send(AgentCommand::SetMcp {
            session: session.clone(),
            launch: Box::new(launch),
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

    /// Zero while a turn, Remote Control or background work of any session
    /// runs.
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
    mut connect: impl FnMut() -> Result<(Option<AgentChild>, Pipes), String>,
    mut version: Version,
    mut commands: UnboundedReceiver<AgentCommand>,
    events: UnboundedSender<AgentEvent>,
    idle: Arc<IdleClock>,
    (timeouts, suggestions): (Timeouts, bool),
) {
    let _ = events.unbounded_send(AgentEvent::Process(ProcessEvent::Starting));
    // Commands that came while a connection was tried in vain.
    let mut early = Vec::new();
    loop {
        let (child, pipes) = match connect() {
            Ok(connected) => connected,
            Err(reason) => {
                fail_early(early, &events, &reason);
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
        let outcome = futures::executor::block_on(acp::connect(pipes, version, incoming_tx, {
            let (child, events, idle) = (child.clone(), events.clone(), idle.clone());
            async move |conn: Conn| {
                let mut driver = Driver {
                    conn,
                    info: AgentInfo::default(),
                    sessions: BTreeMap::new(),
                    by_acp: HashMap::new(),
                    children: HashMap::new(),
                    forks: HashMap::new(),
                    mcp: HashMap::new(),
                    folders: HashMap::new(),
                    buffered: HashMap::new(),
                    permissions: HashMap::new(),
                    questions: HashMap::new(),
                    servers: HashMap::new(),
                    calls: HashMap::new(),
                    reads: HashMap::new(),
                    writes: HashMap::new(),
                    next_request: 0,
                    events,
                    pending: FuturesUnordered::new(),
                    idle,
                    child,
                    timeouts,
                    suggestions,
                };
                let again = driver.run(&mut commands, early, incoming).await;
                (commands, again)
            }
        }));
        let child = child.lock().expect("child lock").take();
        let again = match outcome {
            Ok((left, Some(queued))) => Some((left, queued)),
            Ok((mut commands, None)) => {
                fail_queued(&mut commands, &events, "the agent stopped", None);
                None
            }
            Err(e) => {
                let hint = child.as_ref().and_then(AgentChild::stderr_hint);
                let _ = events.unbounded_send(AgentEvent::Process(ProcessEvent::Crashed {
                    reason: e.message,
                    stderr_hint: hint,
                }));
                None
            }
        };
        if let Some(child) = child {
            child.stop();
        }
        let Some((left, queued)) = again else { return };
        // The agent only speaks version 1: once more, with that.
        (commands, early, version) = (left, queued, Version::V1);
    }
}

/// Sessions asked for before the process could start fail with it.
fn fail_early(early: Vec<AgentCommand>, events: &UnboundedSender<AgentEvent>, reason: &str) {
    for command in early {
        if let AgentCommand::Open { session, .. } = command {
            fail_session(events, &session, reason, None);
        }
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

/// What `initialize` led to, with the commands that came meanwhile.
enum Start {
    Ready(Vec<AgentCommand>),
    /// The agent only speaks version 1.
    Again(Vec<AgentCommand>),
    Stop,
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
    /// A fork of another session.
    Fork,
    /// The same session with an empty context (Clear).
    Clear,
}

enum Done {
    /// The checkpoint before a prompt was saved, or failed (`064` R2).
    Checkpointed {
        session: SessionId,
        turn: u32,
        acp: String,
        parts: Vec<crate::compose::PromptPart>,
        result: Result<coris_git::checkpoint::Checkpoint, String>,
    },
    /// The agent answered a rewind; `kept` is the fork taken aside first.
    Rewound {
        session: SessionId,
        kept: Option<String>,
        result: Result<(), AcpError>,
    },
    Hidden {
        session: SessionId,
        result: Result<acp::Prompted, AcpError>,
    },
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
    Steered {
        session: SessionId,
        message: Box<OutgoingMessage>,
        result: Result<acp::Steered, AcpError>,
    },
    PermissionCancelled(RequestId),
    QuestionCancelled(RequestId),
    CallCancelled(RequestId),
    ReadTimeout(RequestId),
    WriteTimeout(RequestId),
    CancelTimeout {
        session: SessionId,
        turn: u32,
    },
    /// The agent refused to stop a task, or it still runs after a while.
    TaskNotStopped {
        session: SessionId,
        task: crate::TaskId,
    },
    /// Checks a turn another client started for quiet.
    RemoteQuiet {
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
        choice: Choice,
        result: Result<Vec<ConfigChoice>, AcpError>,
    },
    /// The session was opened again with `folders`, or with the ones it had
    /// after the agent refused `folders` for the reason `refused`.
    FoldersSet {
        session: SessionId,
        folders: Vec<PathBuf>,
        refused: Option<String>,
        result: Result<Opened, AcpError>,
    },
    Listed {
        cwd: PathBuf,
        result: Result<Vec<ListedSession>, AcpError>,
    },
    Quota(Result<Vec<QuotaPool>, AcpError>),
    Account(Result<AccountState, AcpError>),
    Authenticated(Result<(), AcpError>),
    LoggedOut(Result<(), AcpError>),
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
    /// A turn no prompt of Coris began, of another client (Remote Control)
    /// or of the agent itself (`073` R5): when its latest update came
    /// (040 R3).
    remote_turn: Option<Instant>,
    /// When the last turn ended, so a late trailing update does not open a
    /// remote one.
    turn_ended: Option<Instant>,
    /// `/remote-control` was run and not turned off, or it started with the
    /// session.
    remote_control: bool,
    /// The running turn is a `/remote-control` command, so its answer tells
    /// whether Remote Control is on.
    remote_asked: bool,
    cancel_requested: bool,
    /// The user refused a plan in this turn: Claude Code ends it as
    /// cancelled, which is no stop by the user (`069` R5).
    plan_refused: bool,
    /// Updates of a `session/load` replay are dropped (R7), unless
    /// `show_replay`.
    replaying: bool,
    show_replay: bool,
    /// See [`AgentCommand::Open`]: the replay is gathered unseen and cut
    /// when the load ends.
    tail_after: Option<usize>,
    /// A prompt sent while the session was still opening or a choice was
    /// still on its way; the session is `Starting` while it waits.
    queued_prompt: Option<OutgoingMessage>,
    /// The agent has taken the prompt of the running turn.
    accepted: bool,
    /// The running turn's prompt could not go out: no turn record.
    unsent: bool,
    /// The model the agent reports for the session, by name.
    model: Option<String>,
    /// The session cost last reported, in hundredths and currency, and what it
    /// was when the turn began.
    last_cost: Option<(u64, String)>,
    /// What the session's turns used, added up (starts again with the process).
    session_tokens: Option<crate::TurnTokens>,
    /// The names of the commands the agent offers.
    commands: Vec<String>,
    /// A hidden command whose answer is being gathered.
    hidden: Option<HiddenCapture>,
    /// A hidden command ran and no turn the user asked for has yet: the
    /// titles the agent derives from it are not the session's (`052` R3).
    hidden_only: bool,
    /// Context tokens in use as last reported, and the compaction waiting
    /// for the first report after it ended (R9).
    context_used: Option<u64>,
    compaction_after: Option<String>,
    cost_before: Option<(u64, String)>,
    /// A mode chosen while the session was still opening, sent once it is
    /// open.
    queued_mode: Option<String>,
    /// The agent's options as last reported.
    config: Vec<ConfigChoice>,
    /// Choices for them not yet sent, and the one the agent has not answered
    /// (`085` R3).
    choices: Vec<Choice>,
    choosing: bool,
    /// Folders that wait to be told to the agent (`085` R10), and whether
    /// the session is being opened again with a new list.
    folder_change: Option<PendingFolders>,
    reopening: bool,
    /// Texts of the targets of running edit calls (R5).
    snapshots: HashMap<String, Vec<(PathBuf, Option<String>)>>,
    /// The turn got findings to fix: their files' texts before it (`087`).
    fix: Option<BTreeMap<PathBuf, Option<String>>>,
    modes: SessionModes,
    /// Decides requests before they reach the user (`015` R1).
    policy: Policy,
    /// A side chat's fork: edits, commands and writes are refused (`029` R3).
    read_only: bool,
    /// A draft's session (`031`): takes the side mode once open.
    draft: bool,
    /// A checkpoint is saved before each prompt (`064` R2).
    checkpoints: bool,
    /// A cut asked and not yet answered (`064`).
    cut: Option<PendingCut>,
    /// The background tasks, without their output (`073`).
    tasks: crate::TaskList,
    /// Sub-agents that run in the background.
    background_agents: usize,
}

impl Session {
    /// A turn runs, whoever began it.
    fn in_turn(&self) -> bool {
        self.prompting || self.remote_turn.is_some()
    }

    /// The waiting change of the folders can be made: nothing runs that it
    /// would end, and no answer is on its way.
    fn folders_due(&self) -> bool {
        self.folder_change.as_ref().is_some_and(|c| {
            c.change != FolderChange::WhenQuiet
                || self.tasks.running_count() + self.background_agents == 0
        }) && self.acp.is_some()
            && self.state == SessionState::Idle
            && !self.in_turn()
            && !self.reopening
            && !self.choosing
            && self.choices.is_empty()
            && self.hidden.is_none()
            && self.cut.is_none()
    }
}

struct PendingFolders {
    folders: Vec<PathBuf>,
    change: FolderChange,
}

/// A cut on its way: where it cuts and what the restore records.
struct PendingCut {
    ix: usize,
    cursor: String,
    restore: Restore,
}

struct PendingPermission {
    session: SessionId,
    options: Vec<crate::PermissionOption>,
    reply: Reply<Option<String>>,
    abort: AbortHandle,
}

struct PendingQuestion {
    session: SessionId,
    reply: Reply<crate::FormReply>,
    abort: AbortHandle,
}

/// A call of one of Coris's own tools (`089`).
struct PendingCall {
    session: SessionId,
    reply: Reply<Result<serde_json::Value, own::Fault>>,
    abort: AbortHandle,
    /// The agent does not wait for it any more.
    given_up: Shared<BoxFuture<'static, ()>>,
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
    /// The child sessions the agent reported (`049`), by their agent id:
    /// the session they belong to.
    children: HashMap<String, SessionId>,
    /// The source of each fork being opened.
    forks: HashMap<SessionId, SessionId>,
    /// The MCP servers each session passes (`051`), set before it opens.
    mcp: HashMap<SessionId, crate::mcp::McpLaunch>,
    /// The folders each session works in beside its own (`085`), as the
    /// agent has them: trusted, and there when they were added.
    folders: HashMap<SessionId, Vec<PathBuf>>,
    /// Updates for an agent session id not yet known (R2).
    buffered: HashMap<String, Vec<AgentUpdate>>,
    permissions: HashMap<RequestId, PendingPermission>,
    questions: HashMap<RequestId, PendingQuestion>,
    /// The session each id of Coris's own server was given to: whose call
    /// it is (`089` FR-005).
    servers: HashMap<String, SessionId>,
    calls: HashMap<RequestId, PendingCall>,
    reads: HashMap<RequestId, PendingRead>,
    writes: HashMap<RequestId, PendingWrite>,
    next_request: u64,
    events: UnboundedSender<AgentEvent>,
    pending: FuturesUnordered<BoxFuture<'static, Done>>,
    idle: Arc<IdleClock>,
    child: Arc<Mutex<Option<AgentChild>>>,
    timeouts: Timeouts,
    /// `chat.suggest_next`: declared at start, then for each session opened
    /// (`059` R2).
    suggestions: bool,
}

impl Driver {
    /// Runs until the driver must stop. Gives back the commands that came
    /// so far when the agent needs a new connection, with version 1.
    async fn run(
        &mut self,
        commands: &mut UnboundedReceiver<AgentCommand>,
        early: Vec<AgentCommand>,
        mut incoming: UnboundedReceiver<Incoming>,
    ) -> Option<Vec<AgentCommand>> {
        let mut closed = self.conn.closed().fuse();
        let queued = match self.initialize(commands, early, &mut closed).await {
            Start::Ready(queued) => queued,
            Start::Again(queued) => return Some(queued),
            Start::Stop => return None,
        };
        self.emit_process(ProcessEvent::Ready);
        let _ = self.events.unbounded_send(AgentEvent::Logins(Logins {
            account: self.info.account,
            logout: self.info.logout,
            methods: self.info.login_methods.clone(),
        }));
        self.account();
        for command in queued {
            if self.command(command) {
                return None;
            }
        }
        loop {
            // Biased: the agent's updates are handled before the response
            // that ends their turn, and before the connection's close.
            futures::select_biased! {
                request = incoming.select_next_some() => self.incoming(request),
                done = self.pending.select_next_some() => self.done(done),
                () = closed => { self.crashed(); return None }
                command = commands.next() => match command {
                    Some(command) => if self.command(command) { return None },
                    None => { self.shutdown(false); return None }
                },
            }
            self.change_folders();
        }
    }

    /// `initialize`, racing the process exit and the commands, which are
    /// kept after those of `queued`.
    async fn initialize(
        &mut self,
        commands: &mut UnboundedReceiver<AgentCommand>,
        mut queued: Vec<AgentCommand>,
        mut closed: &mut futures::future::Fuse<BoxFuture<'static, ()>>,
    ) -> Start {
        let conn = self.conn.clone();
        let suggestions = self.suggestions;
        let mut init = Box::pin(async move { conn.initialize(suggestions).await }.fuse());
        let mut still_starting = sleep(self.timeouts.still_starting).fuse();
        let result = loop {
            futures::select! {
                result = init => break result,
                _ = still_starting => self.emit_process(ProcessEvent::StillStarting),
                command = commands.next() => match command {
                    Some(AgentCommand::Shutdown { idle }) => {
                        self.stop_starting(idle, &mut queued);
                        return Start::Stop;
                    }
                    None => {
                        self.stop_starting(false, &mut queued);
                        return Start::Stop;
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
            Ok(Initialized::OnlyV1) => Start::Again(queued),
            Ok(Initialized::Ready(info)) => {
                self.info = info;
                // The snapshot the agent holds now; later ones are pushed.
                self.quota();
                Start::Ready(queued)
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
                Start::Stop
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
        if status.is_some() {
            child.wait_for_stderr(Duration::from_millis(250));
        }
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

    fn apply(&mut self, id: &SessionId, mut update: Update) {
        if let Update::ToolCall(fields) | Update::ToolCallUpdate(fields) = &mut update {
            self.locate_findings(id, fields);
        }
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let changes = session.conversation.apply(update);
        // A replay cut after the load (`012` R3) is gathered unseen.
        if changes.is_empty() || (session.replaying && session.tail_after.is_some()) {
            return;
        }
        self.emit_changes(id, changes);
    }

    /// Where the findings of a list point, and what is needed to follow
    /// their lines (`087` R5, R6). A replayed list may be of older code: it
    /// gets no place to follow.
    fn locate_findings(&self, id: &SessionId, fields: &mut ToolCallFields) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        if fields.report.is_none() || !session.conversation.hands_findings(fields) {
            return;
        }
        let Some(report) = &mut fields.report else {
            return;
        };
        report.turn = session.turn;
        let roots = roots(&session.workdir, self.folders.get(id));
        let mut texts: HashMap<PathBuf, Option<String>> = HashMap::new();
        for finding in &mut report.findings {
            finding.path = crate::findings::resolve(&finding.file, &session.workdir, |p| {
                contained(&roots, p).ok()
            });
            let Some(path) = finding.path.clone().filter(|_| !session.replaying) else {
                continue;
            };
            let text = texts.entry(path).or_insert_with_key(|path| file_text(path));
            if let Some(text) = text {
                crate::findings::locate(finding, text);
            }
        }
    }

    fn set_state(&mut self, id: &SessionId, state: SessionState) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.state != state {
            session.state = state.clone();
            self.emit(id, SessionEvent::State(state));
        }
        self.count_work();
    }

    /// Tells the idle clock what runs in every session.
    fn count_work(&self) {
        let sessions = || self.sessions.values();
        let live = sessions().filter(|s| s.state.is_live_turn()).count();
        self.idle.set_live(live);
        let remote = sessions().filter(|s| s.remote_control).count();
        self.idle.set_remote(remote);
        let work = sessions()
            .map(|s| s.tasks.running_count() + s.background_agents)
            .sum();
        self.idle.set_work(work);
    }

    /// Running, Needs approval or Idle, from the turn and the pending
    /// requests.
    fn refresh_state(&mut self, id: &SessionId) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let state = if session.conversation.pending_permissions() > 0
            || session.conversation.pending_questions() > 0
            || session.conversation.waiting_steps().next().is_some()
        {
            SessionState::NeedsApproval
        } else if session.prompting || session.remote_turn.is_some() {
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
                tail_after,
                choices,
            } => self.open(
                session,
                workdir,
                resume,
                (turn, replay, tail_after),
                choices,
            ),
            AgentCommand::HandOff { session } => self.hand_off(&session),
            AgentCommand::ShowStep { session, step } => self.show_step(&session, step),
            AgentCommand::Note { session, line } => {
                self.apply(&session, Update::PullRequest(line));
            }
            AgentCommand::ShowTests { session, line } => {
                self.apply(&session, Update::Tests(line));
            }
            AgentCommand::EndCall {
                session,
                step,
                text,
                error,
            } => self.end_call(&session, step, &text, error),
            AgentCommand::List { cwd } => self.list(cwd),
            AgentCommand::Quota => self.quota(),
            AgentCommand::Account => self.account(),
            AgentCommand::Logout => {
                let future = self.conn.logout();
                self.pending.push(future.map(Done::LoggedOut).boxed());
            }
            AgentCommand::Prompt { session, message } => self.prompt(&session, message),
            AgentCommand::Hidden {
                session,
                text,
                reply,
            } => self.hidden_command(&session, text, reply),
            AgentCommand::Steer { session, message } => self.steer(&session, message),
            AgentCommand::Fork {
                source,
                session,
                cursor,
                workdir,
                side,
                source_acp,
            } => self.fork(&source, session, cursor, workdir, (side, source_acp)),
            AgentCommand::SetCheckpoints { session, on } => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.checkpoints = on;
                }
            }
            AgentCommand::Cut {
                session,
                ix,
                restore,
            } => self.cut(&session, ix, *restore),
            AgentCommand::MarkRestored { session, restore } => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    let changes = s.conversation.mark_restored(*restore);
                    self.emit_changes(&session, changes);
                }
            }
            AgentCommand::Uncut { session, ix } => self.uncut(&session, ix),
            AgentCommand::CloseSide { session } => self.close_side(&session),
            AgentCommand::OpenDraft { session, workdir } => self.open_draft(session, workdir),
            AgentCommand::SetSuggestions(on) => self.suggestions = on,
            AgentCommand::SetReadOnly { session, read_only } => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.read_only = read_only;
                }
            }
            AgentCommand::Clear { session } => self.clear(&session),
            AgentCommand::Cancel { session } => self.cancel(&session),
            AgentCommand::StopTask { session, task } => self.stop_task(&session, task),
            AgentCommand::StopSubagent { session, subagent } => {
                self.stop_subagent(&session, subagent.as_deref());
            }
            AgentCommand::Decide {
                session,
                request,
                option,
            } => self.decide(&session, request, option),
            AgentCommand::Answer {
                session,
                request,
                reply,
            } => self.answer_question(&session, request, reply),
            AgentCommand::SetPolicy { session, policy } => {
                if let Some(s) = self.sessions.get_mut(&session) {
                    s.policy = *policy;
                }
            }
            AgentCommand::SetMcp { session, launch } => {
                self.mcp.insert(session, *launch);
            }
            AgentCommand::SetFolders {
                session,
                folders,
                change,
            } => self.set_folders(&session, folders, change),
            AgentCommand::KeepFolders { session } => self.keep_folders(&session),
            AgentCommand::TellFolders { session, text } => {
                self.apply(&session, Update::Notice(Notice::Folders(text)));
            }
            AgentCommand::AnswerRead { request, text } => self.answer_read(request, text),
            AgentCommand::AnswerWrite { request, written } => self.answer_write(request, written),
            AgentCommand::SetMode { session, mode } => self.set_mode(session, mode),
            AgentCommand::SetConfig { session, id, value } => self.choose(&session, id, value),
            AgentCommand::Authenticate { method } => {
                let future = self.conn.authenticate(method);
                self.pending.push(future.map(Done::Authenticated).boxed());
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

    /// The user's choice for one of the agent's options; the last value of an
    /// option wins.
    fn choose(&mut self, id: &SessionId, option: String, value: String) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let choice = match session.config.iter().find(|c| c.id == option) {
            Some(c) => c.choice(&value),
            None => Choice {
                name: value.clone(),
                option,
                value,
                kind: ConfigKind::Other,
                kept: false,
            },
        };
        session.choices.retain(|c| c.option != choice.option);
        session.choices.push(choice);
        self.next_choice(id);
    }

    /// Sends the next waiting choice, the model first and one at a time, as
    /// each answer can change the other options (`085` R3). With none left,
    /// the message that waited goes out.
    fn next_choice(&mut self, id: &SessionId) {
        loop {
            let free = |s: &&mut Session| !s.choosing && !s.reopening;
            let Some(session) = self.sessions.get_mut(id).filter(free) else {
                return;
            };
            let Some(acp) = session.acp.clone() else {
                return;
            };
            let place = |c: &Choice| {
                let at = session.config.iter().position(|o| o.id == c.option);
                (at.map_or(c.kind, |at| session.config[at].kind), at)
            };
            let first = (0..session.choices.len()).min_by_key(|&i| place(&session.choices[i]));
            let Some(first) = first else {
                if let Some(message) = session.queued_prompt.take() {
                    self.begin_turn(id, message, false);
                }
                return;
            };
            let choice = session.choices.remove(first);
            let option = session.config.iter().find(|c| c.id == choice.option);
            if option.is_some_and(|o| o.current == choice.value) {
                continue;
            }
            let offered = option.is_some_and(|o| o.values.iter().any(|v| v.value == choice.value));
            // The agent decides about a model it does not list: some take
            // more than they show.
            if choice.kept && !offered && choice.kind != ConfigKind::Model {
                continue;
            }
            // An agent that has reported nothing yet is asked.
            if !choice.kept && option.is_none() && !session.config.is_empty() {
                let reason = "the agent no longer has this option".into();
                return self.refuse_choice(id, choice, reason);
            }
            let switch = option.is_some_and(|o| o.switch);
            session.choosing = true;
            let session = id.clone();
            self.pending.push(
                self.conn
                    .set_config(&acp, choice.option.clone(), choice.value.clone(), switch)
                    .map(move |result| Done::ConfigSet {
                        session,
                        choice,
                        result,
                    })
                    .boxed(),
            );
            return;
        }
    }

    fn chosen(
        &mut self,
        id: &SessionId,
        choice: Choice,
        result: Result<Vec<ConfigChoice>, AcpError>,
    ) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.choosing = false;
        match result {
            Ok(config) => {
                self.config_reported(id, config);
                self.next_choice(id);
            }
            // The crash handling fails the message.
            Err(error) if error.closed => {}
            Err(error) => self.refuse_choice(id, choice, error.message),
        }
    }

    /// The options go back to what holds, and a waiting message to the user:
    /// it never goes out with other options than chosen (`085` FR-005).
    fn refuse_choice(&mut self, id: &SessionId, choice: Choice, reason: String) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.choices.clear();
        let held = session.queued_prompt.take();
        let config = session.config.clone();
        self.emit(id, SessionEvent::Config(config));
        self.emit(id, SessionEvent::ChoiceRefused { choice, reason });
        if let Some(message) = held {
            self.unsend(id, message, TurnOutcome::Failed);
        }
    }

    /// `message` waited and does not go out: the user has it back.
    fn unsend(&mut self, id: &SessionId, message: OutgoingMessage, outcome: TurnOutcome) {
        self.emit(id, SessionEvent::Unsent(message));
        self.apply(id, Update::Unsent);
        self.refresh_state(id);
        self.emit(id, SessionEvent::TurnEnded(outcome));
    }

    fn set_folders(&mut self, id: &SessionId, folders: Vec<PathBuf>, mut change: FolderChange) {
        let Some(session) = self.sessions.get_mut(id) else {
            self.folders.insert(id.clone(), folders);
            return;
        };
        if change == FolderChange::Untrusted {
            let mut left = false;
            if let Some(now) = self.folders.get_mut(id) {
                let had = now.len();
                now.retain(|f| folders.contains(f));
                left = now.len() < had;
            }
            // Said twice: the agent is told once.
            if !left {
                change = FolderChange::WhenQuiet;
            }
        }
        let untrusted = |c: &PendingFolders| c.change == FolderChange::Untrusted;
        if session.folder_change.as_ref().is_some_and(untrusted) {
            change = FolderChange::Untrusted;
        }
        session.folder_change = Some(PendingFolders { folders, change });
        self.tell_waiting(id);
    }

    fn keep_folders(&mut self, id: &SessionId) {
        let now = self.folders.get(id).cloned().unwrap_or_default();
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.folder_change = session
            .folder_change
            .take()
            .filter(|c| c.change == FolderChange::Untrusted)
            .map(|c| PendingFolders { folders: now, ..c });
        self.tell_waiting(id);
    }

    fn tell_waiting(&self, id: &SessionId) {
        if let Some(session) = self.sessions.get(id) {
            let waiting = session.folder_change.as_ref().map(|c| c.folders.clone());
            self.emit(id, SessionEvent::FoldersWaiting(waiting));
        }
    }

    /// Opens the sessions again whose folders changed and that are quiet
    /// (`085` R10). Checked after every event, so before the next message.
    fn change_folders(&mut self) {
        let due: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.folders_due())
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            let Some(session) = self.sessions.get_mut(&id) else {
                continue;
            };
            let Some(pending) = session.folder_change.take() else {
                continue;
            };
            let same = self.folders.get(&id).map_or(&[][..], |f| f) == pending.folders;
            if same && pending.change != FolderChange::Untrusted {
                self.tell_waiting(&id);
                continue;
            }
            session.reopening = true;
            self.end_tasks(&id, crate::End::ByUser);
            self.set_state(&id, SessionState::Starting);
            self.reopen(&id, pending.folders, None);
        }
    }

    /// Opens the live session `id` once more, with `folders`.
    fn reopen(&mut self, id: &SessionId, folders: Vec<PathBuf>, refused: Option<String>) {
        let launch = self.launch(id);
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(acp) = session.acp.clone() else {
            return;
        };
        let at = Workdirs {
            cwd: session.workdir.clone(),
            folders: folders.clone(),
        };
        let future = if self.info.resume_session {
            self.conn.resume_session(acp, at, &launch, self.suggestions)
        } else {
            session.replaying = true;
            session.show_replay = false;
            self.conn.load_session(acp, at, &launch, self.suggestions)
        };
        let session = id.clone();
        self.pending.push(
            future
                .map(move |result| Done::FoldersSet {
                    session,
                    folders,
                    refused,
                    result,
                })
                .boxed(),
        );
    }

    /// The agent has the new list, or not: then the session goes on with
    /// the folders it had, and says so. The options and the mode may be back
    /// at the agent's own.
    fn folders_set(
        &mut self,
        id: &SessionId,
        folders: Vec<PathBuf>,
        refused: Option<String>,
        result: Result<Opened, AcpError>,
    ) {
        let now = self.folders.get(id).cloned().unwrap_or_default();
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.replaying = false;
        match result {
            // The crash handling fails the session.
            Err(error) if error.closed => return,
            Err(error) if refused.is_none() => {
                let text = crate::folders::failed(&now, &folders, &error.message);
                return self.reopen(id, now, Some(text));
            }
            // Neither list: the next message tells what the agent makes of it.
            Err(_) => session.reopening = false,
            Ok(opened) => {
                session.reopening = false;
                let kept = kept_choices(&session.config);
                let mode = session.modes.current.clone();
                let lost = opened.modes.as_ref().is_some_and(|m| m.current != mode);
                if let Some(config) = opened.config {
                    session.choices = kept;
                    self.config_reported(id, config);
                }
                if let Some(mode) = mode.filter(|_| lost) {
                    self.set_mode(id.clone(), mode);
                }
                self.folders.insert(id.clone(), folders.clone());
                self.emit(id, SessionEvent::Folders(folders));
            }
        }
        if let Some(text) = refused {
            self.apply(id, Update::Notice(Notice::Folders(text)));
        }
        self.tell_waiting(id);
        if self
            .sessions
            .get(id)
            .is_some_and(|s| s.queued_prompt.is_none())
        {
            self.set_state(id, SessionState::Idle);
        }
        self.next_choice(id);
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

    fn account(&mut self) {
        if self.info.account {
            let future = self.conn.auth_status();
            self.pending.push(future.map(Done::Account).boxed());
        }
    }

    /// The MCP servers `id` passes, without those the agent does not take.
    /// Each opening gets Coris's own server under a new id (`089` R2).
    fn launch(&mut self, id: &SessionId) -> crate::mcp::McpLaunch {
        self.servers.retain(|_, s| s != id);
        let mut launch = self.servers_of(id);
        // A side chat and a draft's session change nothing.
        launch.own &= self.sessions.get(id).is_none_or(|s| !s.read_only);
        if launch.own {
            let server = own::new_id();
            self.servers.insert(server.clone(), id.clone());
            launch.own_id = Some(server);
        }
        launch.look_again();
        launch
    }

    fn servers_of(&self, id: &SessionId) -> crate::mcp::McpLaunch {
        let info = &self.info;
        self.mcp
            .get(id)
            .map(|l| l.for_agent(info.mcp_http, info.mcp_sse, info.mcp_acp))
            .unwrap_or_default()
    }

    /// Where the requests of `id` say it works, an added folder left out for
    /// an agent that knows only one.
    fn workdirs(&self, id: &SessionId, cwd: PathBuf) -> Workdirs {
        let folders = self.folders.get(id).filter(|_| self.info.folders);
        Workdirs {
            cwd,
            folders: folders.cloned().unwrap_or_default(),
        }
    }

    fn open(
        &mut self,
        id: SessionId,
        workdir: PathBuf,
        resume: Option<String>,
        (turn, show_replay, tail_after): (u32, bool, Option<usize>),
        choices: Vec<Choice>,
    ) {
        self.insert_session(&id, &workdir, turn, show_replay);
        if let Some(s) = self.sessions.get_mut(&id) {
            s.choices = choices;
        }
        let launch = self.launch(&id);
        let at = self.workdirs(&id, workdir);
        let (how, future) = match resume {
            Some(agent_id) if self.info.load_session => {
                // Registered first, so the replay is routed here and dropped.
                self.by_acp.insert(agent_id.clone(), id.clone());
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.replaying = true;
                    if tail_after.is_some() {
                        s.show_replay = true;
                        s.tail_after = tail_after;
                    }
                }
                (
                    OpenHow::Load,
                    self.conn
                        .load_session(agent_id, at, &launch, self.suggestions),
                )
            }
            Some(agent_id) if self.info.resume_session => (
                OpenHow::Resume,
                self.conn
                    .resume_session(agent_id, at, &launch, self.suggestions),
            ),
            Some(_) => (
                OpenHow::CannotResume,
                self.conn.new_session(at, &launch, self.suggestions),
            ),
            None => (
                OpenHow::New,
                self.conn.new_session(at, &launch, self.suggestions),
            ),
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

    /// A session of this agent with nothing in it yet, still starting.
    fn insert_session(&mut self, id: &SessionId, workdir: &Path, turn: u32, show_replay: bool) {
        let canonical = std::fs::canonicalize(workdir).unwrap_or_else(|_| workdir.to_path_buf());
        // Opened again while folders wait: this opening tells them (`085`).
        let waiting = self.sessions.remove(id).and_then(|s| s.folder_change);
        if let Some(waiting) = waiting {
            self.folders.insert(id.clone(), waiting.folders.clone());
            self.emit(id, SessionEvent::Folders(waiting.folders));
            self.emit(id, SessionEvent::FoldersWaiting(None));
        }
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
                remote_turn: None,
                turn_ended: None,
                remote_control: false,
                remote_asked: false,
                cancel_requested: false,
                plan_refused: false,
                replaying: false,
                show_replay,
                tail_after: None,
                queued_prompt: None,
                accepted: true,
                unsent: false,
                fix: None,
                model: None,
                last_cost: None,
                session_tokens: None,
                commands: Vec::new(),
                hidden: None,
                hidden_only: false,
                context_used: None,
                compaction_after: None,
                cost_before: None,
                queued_mode: None,
                config: Vec::new(),
                choices: Vec::new(),
                choosing: false,
                folder_change: None,
                reopening: false,
                snapshots: HashMap::new(),
                modes: SessionModes::default(),
                policy: Policy::default(),
                read_only: false,
                checkpoints: false,
                cut: None,
                draft: false,
                tasks: crate::TaskList::default(),
                background_agents: 0,
            },
        );
    }

    /// A new conversation for the same session: the old agent session is
    /// closed when the agent offers it, and a new one opens in the same folder.
    fn clear(&mut self, id: &SessionId) {
        let Some(old) = self.sessions.get(id) else {
            return;
        };
        if old.prompting || old.state.is_live_turn() {
            return;
        }
        let (workdir, policy, turn) = (old.workdir.clone(), old.policy.clone(), old.turn);
        let (acp, checkpoints) = (old.acp.clone(), old.checkpoints);
        let choices = kept_choices(&old.config);
        if let Some(acp) = &acp {
            self.by_acp.remove(acp);
        }
        self.cancel_requests(id);
        self.insert_session(id, &workdir, turn, false);
        if let Some(s) = self.sessions.get_mut(id) {
            s.policy = policy;
            s.checkpoints = checkpoints;
            s.choices = choices;
        }
        self.emit(id, SessionEvent::Cleared);
        self.set_state(id, SessionState::Starting);
        let old = acp.filter(|_| self.info.close);
        let id = id.clone();
        let at = self.workdirs(&id, workdir);
        let launch = self.launch(&id);
        self.pending.push(
            self.conn
                .clear_session(old, at, &launch, self.suggestions)
                .map(move |result| Done::Opened {
                    session: id,
                    how: OpenHow::Clear,
                    result,
                })
                .boxed(),
        );
    }

    fn open_draft(&mut self, id: SessionId, workdir: PathBuf) {
        self.insert_session(&id, &workdir, 0, false);
        if let Some(s) = self.sessions.get_mut(&id) {
            s.read_only = true;
            s.draft = true;
            s.policy = Policy::deny_all();
        }
        let launch = self.launch(&id);
        let at = self.workdirs(&id, workdir);
        self.pending.push(
            self.conn
                .new_session(at, &launch, false)
                .map(move |result| Done::Opened {
                    session: id,
                    how: OpenHow::New,
                    result,
                })
                .boxed(),
        );
    }

    /// `session/fork`, at a cursor or the latest position, as a new session
    /// of this agent; a side chat's is read only from the start.
    fn fork(
        &mut self,
        source: &SessionId,
        id: SessionId,
        cursor: Option<String>,
        workdir: PathBuf,
        (side, given): (Option<Option<String>>, Option<String>),
    ) {
        let choices = self
            .sessions
            .get(source)
            .map(|s| kept_choices(&s.config))
            .unwrap_or_default();
        self.insert_session(&id, &workdir, 0, false);
        if let Some(s) = self.sessions.get_mut(&id) {
            s.read_only = side.is_some();
            s.choices = choices;
        }
        let source_acp = given.or_else(|| self.sessions.get(source).and_then(|s| s.acp.clone()));
        let Some(source_acp) = source_acp.filter(|_| self.info.fork) else {
            self.apply(
                &id,
                Update::Notice(Notice::Failed {
                    reason: "this agent cannot fork the conversation".into(),
                    stderr_hint: None,
                }),
            );
            self.set_state(
                &id,
                SessionState::Failed {
                    reason: "this agent cannot fork the conversation".into(),
                },
            );
            return;
        };
        self.forks.insert(id.clone(), source.clone());
        // A fork passes its own folders and servers when it was given them,
        // else its source's.
        if !self.folders.contains_key(&id)
            && let Some(folders) = self.folders.get(source).cloned()
        {
            self.folders.insert(id.clone(), folders);
        }
        if !self.mcp.contains_key(&id)
            && let Some(launch) = self.mcp.get(source).cloned()
        {
            self.mcp.insert(id.clone(), launch);
        }
        let launch = self.launch(&id);
        let at = self.workdirs(&id, workdir);
        // A side chat never asks for suggestions (`059` FR-009).
        let suggest = self.suggestions && side.is_none();
        self.pending.push(
            self.conn
                .fork_session(source_acp, cursor, at, side.flatten(), &launch, suggest)
                .map(move |result| Done::Opened {
                    session: id,
                    how: OpenHow::Fork,
                    result,
                })
                .boxed(),
        );
    }

    /// A draft's session takes the mode a side chat would (`031` R1) before
    /// its prompt; false (the session failed) when no mode asks.
    fn draft_mode(&mut self, id: &SessionId) -> bool {
        let Some(s) = self.sessions.get_mut(id).filter(|s| s.draft) else {
            return true;
        };
        match s.modes.side_mode() {
            crate::SideMode::Set(mode) => {
                s.queued_mode.get_or_insert(mode);
                true
            }
            crate::SideMode::Keep => true,
            crate::SideMode::Unavailable => {
                s.queued_prompt = None;
                let reason = "every mode of this agent acts without asking".to_owned();
                self.apply(
                    id,
                    Update::Notice(Notice::Failed {
                        reason: reason.clone(),
                        stderr_hint: None,
                    }),
                );
                self.set_state(id, SessionState::Failed { reason });
                false
            }
        }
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
        if let Some(users) = session.tail_after.take() {
            let replayed = std::mem::take(&mut session.conversation);
            if result.is_ok() {
                self.keep_tail(&id, replayed, users);
            }
        }
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        match result {
            Ok(opened) => {
                session.acp = Some(opened.session_id.clone());
                if let Some(modes) = &opened.modes {
                    session.modes = modes.clone();
                }
                self.by_acp.insert(opened.session_id.clone(), id.clone());
                self.emit(&id, SessionEvent::AgentSessionId(opened.session_id.clone()));
                let caps = crate::AgentCaps {
                    prompt: self.info.prompt,
                    fork: self.info.fork,
                    folders: self.info.folders,
                    reopen: self.info.load_session || self.info.resume_session,
                    close: self.info.close,
                    delete: self.info.delete,
                    steering: self.info.steering,
                    mcp_stdio: self.info.mcp_stdio,
                    mcp_http: self.info.mcp_http,
                    mcp_sse: self.info.mcp_sse,
                    sessions: self.info.mcp_acp,
                };
                self.emit(&id, SessionEvent::Caps(caps));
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
                    OpenHow::New | OpenHow::Load | OpenHow::Resume | OpenHow::Clear => {}
                    OpenHow::Fork => {
                        if let Some(from) = self.forks.remove(&id) {
                            self.emit(&id, SessionEvent::Forked { from });
                        }
                    }
                }
                if let Some(modes) = opened.modes {
                    self.emit(&id, SessionEvent::Modes(modes));
                }
                if let Some(config) = opened.config {
                    self.config_reported(&id, config);
                }
                // Updates that arrived before the id was known (R2).
                for update in self.buffered.remove(&opened.session_id).unwrap_or_default() {
                    self.update(&id, &opened.session_id, update);
                }
                if !self.draft_mode(&id) {
                    return;
                }
                let Some(session) = self.sessions.get_mut(&id) else {
                    return;
                };
                // Choices made while opening, after the agent's own state.
                let mode = session.queued_mode.take();
                if session.queued_prompt.is_none() || session.choices.is_empty() {
                    self.set_state(&id, SessionState::Idle);
                }
                if let Some(mode) = mode {
                    self.set_mode(id.clone(), mode);
                }
                self.next_choice(&id);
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
                        let at = self.workdirs(&id, workdir);
                        let launch = self.launch(&id);
                        let future = self.conn.new_session(at, &launch, self.suggestions);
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
                                done: false,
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

    fn hidden_command(
        &mut self,
        id: &SessionId,
        text: String,
        reply: futures::channel::oneshot::Sender<Result<String, HiddenError>>,
    ) {
        let Some(session) = self.sessions.get_mut(id) else {
            let _ = reply.send(Err(HiddenError::Failed("The session is closed".into())));
            return;
        };
        let name = text
            .trim()
            .trim_start_matches('/')
            .split_whitespace()
            .next();
        let offered = name.is_some_and(|n| session.commands.iter().any(|c| c == n));
        let busy = session.prompting
            || session.remote_turn.is_some()
            || session.hidden.is_some()
            || session.state != SessionState::Idle;
        let acp = session.acp.clone();
        let error = match (&acp, busy, offered) {
            (None, ..) => Some(HiddenError::Failed("The agent is not connected".into())),
            (_, true, _) => Some(HiddenError::Busy),
            (_, _, false) => Some(HiddenError::Unsupported),
            _ => None,
        };
        if let Some(error) = error {
            let _ = reply.send(Err(error));
            return;
        }
        let Some(acp) = acp else { return };
        session.hidden_only = session.turn == 0;
        session.hidden = Some(HiddenCapture {
            text: String::new(),
            reply,
        });
        let session = id.clone();
        self.pending.push(
            self.conn
                .prompt(&acp, vec![crate::compose::PromptPart::Text(text)])
                .map(move |result| Done::Hidden { session, result })
                .boxed(),
        );
    }

    /// Whether `update` belongs to a running hidden command; it is taken if so.
    fn capture_hidden(&mut self, id: &SessionId, update: &AgentUpdate) -> bool {
        let Some(session) = self.sessions.get_mut(id) else {
            return false;
        };
        let Some(capture) = session.hidden.as_mut() else {
            return false;
        };
        match update {
            AgentUpdate::Conversation(Update::AgentChunk { text, .. }) => {
                capture.text.push_str(text);
                true
            }
            AgentUpdate::Conversation(Update::UserChunk { .. }) => {
                // Someone else spoke: what was gathered is all there is.
                if let Some(capture) = session.hidden.take() {
                    let _ = capture.reply.send(Ok(once(capture.text)));
                }
                false
            }
            // Thoughts, tools and plans of a local command are not shown.
            AgentUpdate::Conversation(_) => true,
            _ => false,
        }
    }

    /// Reads whether Remote Control is on from what the adapter says: the
    /// answer to `/remote-control`, or outside a prompt the notice that it
    /// started with the session. A reply of the model with the same words is
    /// neither.
    fn note_remote_control(&mut self, id: &SessionId, text: &str) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let notice = !session.prompting && text.contains(crate::REMOTE_CONTROL_CONNECTED);
        if !(session.prompting && session.remote_asked) && !notice {
            return;
        }
        let Some(remote) = crate::remote_control_answer(text) else {
            return;
        };
        self.set_remote_control(id, remote);
    }

    fn set_remote_control(&mut self, id: &SessionId, remote: Option<crate::RemoteControl>) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.remote_control = remote.is_some();
        }
        self.count_work();
        self.emit(id, SessionEvent::RemoteControl(remote));
    }

    fn hidden_done(&mut self, id: &SessionId, result: Result<acp::Prompted, AcpError>) {
        let Some(capture) = self.sessions.get_mut(id).and_then(|s| s.hidden.take()) else {
            return;
        };
        let _ = capture.reply.send(match result {
            Ok(_) => Ok(once(capture.text)),
            Err(e) => Err(HiddenError::Failed(e.message)),
        });
    }

    fn prompt(&mut self, id: &SessionId, message: OutgoingMessage) {
        if self.sessions.get(id).is_some_and(|s| s.hidden.is_some()) {
            return self.refuse_send(
                id,
                "Coris is reading the context: send it again in a moment.".into(),
            );
        }
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.reopening {
            return self.begin_turn(id, message, true);
        }
        if session.acp.is_none() {
            if session.state == SessionState::Starting {
                // Drawn at once; sent when the agent's session is open.
                session.queued_prompt = Some(message.clone());
                self.apply(id, Update::UserPrompt(message));
            }
            return;
        }
        // Sent just as a turn that is not Coris's began: from here on the
        // turn is this message's (`073` R5).
        let foreign = session.remote_turn.is_some();
        if session.state != SessionState::Idle && !foreign {
            return;
        }
        if foreign && session.turn_changes > 0 {
            let turn = session.turn;
            self.apply(id, Update::TurnSummary { turn });
        }
        self.begin_turn(id, message, true);
        if foreign {
            self.refresh_state(id);
        }
    }

    /// A message for the running turn. Without steering, or when no turn
    /// runs, it is a plain prompt.
    fn steer(&mut self, id: &SessionId, message: OutgoingMessage) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let Some(acp) = session.acp.clone() else {
            return self.prompt(id, message);
        };
        if !self.info.steering || session.state != SessionState::Running {
            return self.prompt(id, message);
        }
        let parts = match compose_prompt(&message, self.info.prompt) {
            Ok(parts) => parts,
            Err(error) => {
                self.apply(id, Update::UserSteer(message));
                self.fail_steer(id, error.to_string());
                return;
            }
        };
        self.watch_fix(id, &message.findings);
        self.apply(id, Update::UserSteer(message.clone()));
        let session = id.clone();
        self.pending.push(
            self.conn
                .steer(&acp, parts)
                .map(move |result| Done::Steered {
                    session,
                    message: Box::new(message),
                    result,
                })
                .boxed(),
        );
    }

    /// The agent answered a steer: it joined the turn, it needs a prompt
    /// instead, or it failed.
    fn steered(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        result: Result<acp::Steered, AcpError>,
    ) {
        match result {
            Ok(acp::Steered::Injected) => {
                self.apply(id, Update::Accepted);
                self.emit(id, SessionEvent::Accepted);
            }
            Ok(acp::Steered::PromptRequired) => {
                self.emit(id, SessionEvent::SteerFellBack);
                let idle = self
                    .sessions
                    .get(id)
                    .is_some_and(|s| s.state == SessionState::Idle);
                if idle {
                    self.begin_turn(id, message, false);
                } else {
                    self.fail_steer(id, "the turn is still running".into());
                }
            }
            Err(error) => self.fail_steer(id, error.message),
        }
    }

    /// A steer that did not go in: the message fails, the running turn goes on.
    fn fail_steer(&mut self, id: &SessionId, reason: String) {
        self.apply(
            id,
            Update::SendFailed {
                reason: reason.clone(),
            },
        );
        self.emit(id, SessionEvent::SendFailed { reason });
    }

    /// Starts a turn with `message`; `show` adds it to the transcript (a
    /// message queued while starting is already there).
    fn begin_turn(&mut self, id: &SessionId, message: OutgoingMessage, show: bool) {
        if let Some(session) = self.sessions.get_mut(id)
            && (session.choosing || session.reopening || !session.choices.is_empty())
        {
            // It goes out once the agent has the choices and the folders
            // (`085` FR-005).
            session.queued_prompt = Some(message.clone());
            if show {
                self.apply(id, Update::UserPrompt(message));
            }
            self.set_state(id, SessionState::Starting);
            return;
        }
        let parts = compose_prompt(&message, self.info.prompt);
        let remote_control = crate::remote_control(&crate::compose::prompt_text(&message));
        let findings = message.findings.clone();
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(acp) = session.acp.clone() else {
            return;
        };
        if show {
            self.apply(id, Update::UserPrompt(message));
        }
        let parts = match parts {
            Ok(parts) => parts,
            Err(error) => {
                self.refuse_send(id, error.to_string());
                return;
            }
        };
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if let Some(on) = remote_control {
            session.remote_control = on;
        }
        session.remote_asked = remote_control.is_some();
        session.remote_turn = None;
        session.turn += 1;
        session.hidden_only = false;
        session.turn_changes = 0;
        session.prompting = true;
        session.cancel_requested = false;
        session.accepted = false;
        session.unsent = false;
        session.cost_before = session.last_cost.clone();
        session.fix = None;
        let turn = session.turn;
        let checkpoint = session
            .checkpoints
            .then(|| (session.workdir.clone(), id.0.clone()));
        self.watch_fix(id, &findings);
        self.emit(id, SessionEvent::TurnStarted(turn));
        self.set_state(id, SessionState::Running);
        let session = id.clone();
        // The checkpoint is saved first, off this thread, so the other
        // sessions keep streaming (`064` R2).
        if let Some((workdir, sid)) = checkpoint {
            let (tx, rx) = futures::channel::oneshot::channel();
            let saving = std::thread::Builder::new()
                .name("coris-checkpoint".into())
                .spawn(move || {
                    let _ = tx.send(
                        coris_git::checkpoint::save(&workdir, &sid).map_err(|e| e.to_string()),
                    );
                });
            if saving.is_ok() {
                self.pending.push(
                    rx.map(move |result| Done::Checkpointed {
                        session,
                        turn,
                        acp,
                        parts,
                        result: result.unwrap_or_else(|_| Err("the save stopped".into())),
                    })
                    .boxed(),
                );
                return;
            }
        }
        self.send_prompt(session, turn, &acp, parts);
    }

    fn send_prompt(
        &mut self,
        session: SessionId,
        turn: u32,
        acp: &str,
        parts: Vec<crate::compose::PromptPart>,
    ) {
        self.pending.push(
            self.conn
                .prompt(acp, parts)
                .map(move |result| Done::Prompted {
                    session,
                    turn,
                    result,
                })
                .boxed(),
        );
    }

    /// The checkpoint before a prompt is saved, or failed: it goes on the
    /// message, then the prompt goes out, unless the turn was stopped
    /// meanwhile (`064` US1.6).
    fn checkpointed(
        &mut self,
        id: SessionId,
        turn: u32,
        (acp, parts): (String, Vec<crate::compose::PromptPart>),
        result: Result<coris_git::checkpoint::Checkpoint, String>,
    ) {
        match result {
            Ok(checkpoint) => self.apply(
                &id,
                Update::Checkpoint(CheckpointRef {
                    id: checkpoint.id,
                    at: crate::now_millis(),
                }),
            ),
            Err(reason) => self.emit(&id, SessionEvent::CheckpointFailed(reason)),
        }
        let Some(session) = self.sessions.get(&id) else {
            return;
        };
        if session.turn != turn || !session.prompting {
            return;
        }
        if session.cancel_requested {
            let stopped = acp::Prompted {
                stop: acp::StopReason::Cancelled,
                tokens: None,
            };
            return self.prompted(id, turn, Ok(stopped));
        }
        self.send_prompt(id, turn, &acp, parts);
    }

    /// The running turn gets these findings: the texts of their files are
    /// kept until it ends (`087` R3).
    fn watch_fix(&mut self, id: &SessionId, findings: &[crate::findings::ToFix]) {
        if findings.is_empty() {
            return;
        }
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let roots = roots(&session.workdir, self.folders.get(id));
        let texts = session.fix.get_or_insert_default();
        for path in findings.iter().filter_map(|f| f.path.as_ref()) {
            if let Ok(path) = contained(&roots, path) {
                texts.entry(path).or_insert_with_key(|path| file_text(path));
            }
        }
    }

    /// The turn ended, for `reason` if not by itself.
    fn end_fix(&mut self, id: &SessionId, reason: Option<String>) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(texts) = session.fix.take() else {
            return;
        };
        let differs = texts
            .into_iter()
            .filter(|(path, before)| file_text(path) != *before)
            .map(|(path, _)| path)
            .collect();
        let last = reason
            .or_else(|| session.conversation.last_line())
            .unwrap_or_default();
        let turn = session.turn;
        self.emit(
            id,
            SessionEvent::FixEnded {
                turn,
                differs,
                last,
            },
        );
    }

    /// Asks the agent to cut the conversation before entry `ix` (`064`).
    fn cut(&mut self, id: &SessionId, ix: usize, mut restore: Restore) {
        let refuse = |this: &mut Self, reason: &str| {
            this.emit(id, SessionEvent::Cut(Err(reason.to_owned())));
        };
        let Some(session) = self.sessions.get_mut(id) else {
            return refuse(self, "the session is not open");
        };
        let (
            Some(acp),
            Some(Entry::User {
                rewind_cursor: Some(cursor),
                ..
            }),
        ) = (
            session.acp.clone(),
            session.conversation.entries().get(ix).cloned(),
        )
        else {
            return refuse(self, "the agent cannot go back to this message");
        };
        if session.cut.is_some() {
            return refuse(self, "a cut is already on its way");
        }
        restore.at = crate::now_millis();
        session.cut = Some(PendingCut {
            ix,
            cursor: cursor.clone(),
            restore,
        });
        let workdir = session.workdir.clone();
        let at = self.workdirs(id, workdir);
        // The conversation as it is now is forked aside first, so Undo and
        // Fork it can have it back (research R6).
        let aside = self.info.fork.then(|| {
            self.conn
                .fork_session(acp.clone(), None, at, None, &self.servers_of(id), false)
        });
        let close = self.info.close;
        let conn = self.conn.clone();
        let session = id.clone();
        self.pending.push(
            async move {
                let kept = match aside {
                    Some(fork) => fork.await.ok().map(|o| o.session_id),
                    None => None,
                };
                if let Some(kept) = kept.clone().filter(|_| close) {
                    conn.close_and_delete(kept, true, false).await;
                }
                let result = conn.rewind(&acp, cursor).await;
                Done::Rewound {
                    session,
                    kept,
                    result,
                }
            }
            .boxed(),
        );
    }

    /// The agent answered the rewind: the conversation is cut, or stays.
    fn rewound(&mut self, id: &SessionId, kept: Option<String>, result: Result<(), AcpError>) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let Some(pending) = session.cut.take() else {
            return;
        };
        if let Err(error) = result {
            return self.emit(id, SessionEvent::Cut(Err(error.message)));
        }
        let mut restore = pending.restore;
        restore.agent_session = kept;
        let ix = session
            .conversation
            .rewind_point(&pending.cursor)
            .unwrap_or(pending.ix);
        let changes = session.conversation.cut(ix, Some(&pending.cursor), restore);
        self.emit_changes(id, changes);
        self.emit(id, SessionEvent::Cut(Ok(())));
    }

    /// The agent rewound the session on its own (`session_rewound` outside
    /// a cut Coris asked for): the entries after the cursor are dropped into
    /// an Earlier attempt with nothing kept aside.
    fn rewound_by_agent(&mut self, id: &SessionId, cursor: &str) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.cut.is_some() {
            // Cut when the rewind is answered, with what Coris kept.
            return;
        }
        let Some(ix) = session.conversation.rewind_point(cursor) else {
            return;
        };
        let restore = Restore {
            at: crate::now_millis(),
            ..Restore::default()
        };
        let changes = session.conversation.cut(ix, Some(cursor), restore);
        self.emit_changes(id, changes);
    }

    /// Undo of a restore (`064` R6): its entries come back, and with a
    /// conversation kept aside the session goes on with that one.
    fn uncut(&mut self, id: &SessionId, ix: usize) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.prompting || session.state.is_live_turn() {
            return;
        }
        let Some((restore, changes)) = session.conversation.uncut(ix) else {
            return;
        };
        let workdir = session.workdir.clone();
        let old = session.acp.clone();
        self.emit_changes(id, changes);
        let Some(kept) = restore.agent_session else {
            return;
        };
        if let Some(old) = &old {
            self.by_acp.remove(old);
        }
        if let Some(s) = self.sessions.get_mut(id) {
            s.acp = None;
            s.replaying = true;
            s.conversation.forget_cursors();
        }
        self.by_acp.insert(kept.clone(), id.clone());
        self.set_state(id, SessionState::Starting);
        let launch = self.launch(id);
        let at = self.workdirs(id, workdir);
        let future = if self.info.load_session {
            self.conn.load_session(kept, at, &launch, self.suggestions)
        } else {
            self.conn
                .resume_session(kept, at, &launch, self.suggestions)
        };
        let session = id.clone();
        self.pending.push(
            future
                .map(move |result| Done::Opened {
                    session,
                    how: OpenHow::Load,
                    result,
                })
                .boxed(),
        );
    }

    /// Emits conversation changes made outside [`apply`](Self::apply).
    fn emit_changes(&mut self, id: &SessionId, changes: Vec<Change>) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let entries = session.conversation.entries();
        let changed: Vec<(Change, Entry)> = changes
            .into_iter()
            .map(|c| {
                let entry = match c {
                    // The entry that goes with a truncation is not used.
                    Change::Truncated(_) => Entry::TurnSummary { turn: 0 },
                    _ => entries[c.index()].clone(),
                };
                (c, entry)
            })
            .collect();
        if !changed.is_empty() {
            self.emit(id, SessionEvent::Conversation(changed));
        }
    }

    /// The message cannot go out: it stays in the transcript, failed, and no
    /// turn starts.
    fn refuse_send(&mut self, id: &SessionId, reason: String) {
        self.apply(
            id,
            Update::SendFailed {
                reason: reason.clone(),
            },
        );
        self.emit(id, SessionEvent::SendFailed { reason });
        self.emit(id, SessionEvent::TurnEnded(TurnOutcome::Failed));
    }

    /// The first sign of the agent for the running turn: the prompt is taken.
    fn mark_accepted(&mut self, id: &SessionId) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if session.prompting && !session.accepted {
            session.accepted = true;
            self.apply(id, Update::Accepted);
            self.emit(id, SessionEvent::Accepted);
        }
    }

    /// The agent's options, and the model's name among them.
    fn config_reported(&mut self, id: &SessionId, config: Vec<ConfigChoice>) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if let Some(model) = config.iter().find(|c| c.kind == ConfigKind::Model) {
            session.model = model
                .values
                .iter()
                .find(|v| v.value == model.current)
                .map(|v| v.name.clone())
                .or_else(|| Some(model.current.clone()));
        }
        session.config.clone_from(&config);
        self.emit(id, SessionEvent::Config(config));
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
        // A prompt the agent answered with an error before saying anything
        // never went out; one it answered, or a stop it took, was accepted
        // (spec Assumptions).
        let unaccepted = !session.accepted;
        let refusal = match &result {
            Err(e) if unaccepted && !(cancelled && e.is_abort()) => Some(e.message.clone()),
            _ => None,
        };
        session.accepted = true;
        session.unsent = refusal.is_some();
        match refusal {
            Some(reason) => {
                self.apply(
                    &id,
                    Update::SendFailed {
                        reason: reason.clone(),
                    },
                );
                self.emit(&id, SessionEvent::SendFailed { reason });
            }
            None if unaccepted => {
                self.apply(&id, Update::Accepted);
                self.emit(&id, SessionEvent::Accepted);
            }
            None => {}
        }
        self.count_tokens(&id, &result);
        let notice = self.ending_notice(result, cancelled);
        self.end_turn(&id, notice);
    }

    /// Adds what a turn used to the session's count.
    fn count_tokens(&mut self, id: &SessionId, end: &Result<acp::Prompted, AcpError>) {
        let Ok(acp::Prompted {
            tokens: Some(tokens),
            ..
        }) = end
        else {
            return;
        };
        let total = self.sessions.get_mut(id).map(|session| {
            let total = session.session_tokens.unwrap_or_default().plus(*tokens);
            session.session_tokens = Some(total);
            total
        });
        let usage = SessionUsage {
            tokens: Some((tokens.input, tokens.output)),
            last_turn: Some(*tokens),
            session_tokens: total,
            ..SessionUsage::default()
        };
        self.emit(id, SessionEvent::Usage(usage));
    }

    /// What the transcript says of a turn's end, if anything.
    fn ending_notice(
        &self,
        result: Result<acp::Prompted, AcpError>,
        cancelled: bool,
    ) -> Option<Notice> {
        match result.map(|p| p.stop) {
            Ok(acp::StopReason::EndTurn) => None,
            Ok(acp::StopReason::Cancelled) => Some(Notice::Stopped),
            Ok(acp::StopReason::Other(reason)) => Some(Notice::TurnEnded { reason }),
            Err(e) if cancelled && e.is_abort() => Some(Notice::Stopped),
            Err(e) if e.is_auth_required() => Some(Notice::LoginNeeded {
                message: e.message,
                methods: self.info.login_methods.clone(),
                done: false,
            }),
            Err(e) => Some(Notice::Failed {
                reason: e.message,
                stderr_hint: None,
            }),
        }
    }

    /// Ends the session's turn: open requests are cancelled, the notice and
    /// the turn summary added, and the session is Idle.
    fn end_turn(&mut self, id: &SessionId, notice: Option<Notice>) {
        self.cancel_requests(id);
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        session.prompting = false;
        session.remote_turn = None;
        session.turn_ended = Some(Instant::now());
        let (turn, changed) = (session.turn, session.turn_changes > 0);
        let unsent = std::mem::take(&mut session.unsent);
        let model = session.model.clone();
        let cost = match (&session.cost_before, &session.last_cost) {
            (Some((before, a)), Some((now, b))) if a == b && now >= before => {
                Some((now - before, a.clone()))
            }
            _ => None,
        };
        let outcome = match &notice {
            None => TurnOutcome::Ended,
            Some(Notice::Stopped) => TurnOutcome::Stopped,
            Some(_) => TurnOutcome::Failed,
        };
        let refused = std::mem::take(&mut session.plan_refused) && !session.cancel_requested;
        // The "Not sent" mark already says why the prompt failed.
        let notice = match notice {
            Some(Notice::Stopped) if refused => None,
            Some(Notice::Failed { .. }) if unsent => None,
            other => other,
        };
        let running: Vec<String> = session
            .conversation
            .entries()
            .iter()
            .filter_map(|e| match e {
                // A child session and its calls end as the agent reports
                // (`049`).
                Entry::Tool(t)
                    if !t.status.is_finished()
                        && !self.children.contains_key(&t.id)
                        && !t
                            .parent
                            .as_ref()
                            .is_some_and(|p| self.children.contains_key(p)) =>
                {
                    Some(t.id.clone())
                }
                _ => None,
            })
            .collect();
        if outcome == TurnOutcome::Stopped {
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
        let reason = match &notice {
            Some(Notice::Stopped) => Some("Stopped by you".to_owned()),
            Some(Notice::Failed { reason, .. } | Notice::TurnEnded { reason }) => {
                Some(reason.clone())
            }
            _ => None,
        };
        if let Some(notice) = notice {
            self.apply(id, Update::Notice(notice));
        }
        // A message that never went out began no turn: no summary or footer.
        if !unsent {
            if changed {
                self.apply(id, Update::TurnSummary { turn });
            }
            self.apply(id, Update::TurnEnd { model, cost });
            self.end_fix(id, reason);
        }
        self.set_state(id, SessionState::Idle);
        self.emit(id, SessionEvent::TurnEnded(outcome));
    }

    /// Every pending permission of the session is answered Cancelled.
    fn cancel_requests(&mut self, id: &SessionId) {
        self.withdraw_questions(id);
        self.end_calls(id);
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
        if session.acp.is_some()
            && let Some(message) = session.queued_prompt.take()
        {
            // It waited for a choice: nothing went out.
            return self.unsend(id, message, TurnOutcome::Stopped);
        }
        if !session.in_turn() {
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

    /// Stops one child of the session when the agent can stop it alone,
    /// else the turn; `None` stops every running child that can be.
    fn stop_subagent(&mut self, id: &SessionId, child: Option<&str>) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let alone = |call: &crate::ToolCall| {
            self.children.get(&call.id) == Some(id)
                && call.subagent.as_ref().is_some_and(|a| a.cancel)
        };
        let running = session.conversation.running_subagents();
        let (stoppable, others): (Vec<&crate::ToolCall>, Vec<&crate::ToolCall>) = running
            .into_iter()
            .filter(|c| child.is_none_or(|child| c.id == child))
            .partition(|c| alone(c));
        let stoppable: Vec<String> = stoppable.into_iter().map(|c| c.id.clone()).collect();
        let whole_turn = !others.is_empty() && (child.is_some() || stoppable.is_empty());
        for child in stoppable {
            self.conn.cancel(&child);
        }
        if whole_turn {
            self.cancel(id);
        }
    }

    /// Asks the agent to stop one task; it runs again, "could not be
    /// stopped", when the agent refuses or nothing ends (`073` R6).
    fn stop_task(&mut self, id: &SessionId, task: crate::TaskId) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        let Some(known) = session.tasks.get(&task) else {
            return;
        };
        let owner = known.owner.clone().or(session.acp.clone());
        let (Some(owner), true, crate::TaskState::Running) = (owner, known.can_stop, known.state)
        else {
            return;
        };
        self.task(id, None, crate::TaskChange::Stopping(task.clone()));
        let answer = self.conn.stop_task(&owner, &task.0);
        let limit = sleep(self.timeouts.task_stop);
        let session = id.clone();
        self.pending.push(
            async move {
                // An agent that takes the request has the rest of the time.
                let taken = async move {
                    if answer.await.is_ok() {
                        futures::future::pending::<()>().await;
                    }
                };
                futures::future::select(taken.boxed(), limit.boxed()).await;
                Done::TaskNotStopped { session, task }
            }
            .boxed(),
        );
    }

    /// Every running task of the session is over, for one reason.
    fn end_tasks(&mut self, id: &SessionId, why: crate::End) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let running: Vec<crate::TaskId> = session
            .tasks
            .running()
            .iter()
            .map(|t| t.id.clone())
            .collect();
        let at = crate::now_millis();
        session.tasks.close(why, at);
        session.background_agents = 0;
        let ended: Vec<crate::TaskChange> = running
            .into_iter()
            .filter_map(|task| {
                let state = session.tasks.get(&task)?.state;
                Some(crate::TaskChange::Ended {
                    id: task,
                    state,
                    reason: None,
                    at,
                })
            })
            .collect();
        for change in ended {
            self.emit(id, SessionEvent::Task(change));
        }
        self.count_work();
    }

    /// The answer took the user's time, not the agent's.
    fn answered(&mut self, id: &SessionId) {
        if let Some(session) = self.sessions.get_mut(id)
            && let Some(last) = &mut session.remote_turn
        {
            *last = Instant::now();
        }
    }

    fn decide(&mut self, id: &SessionId, request: RequestId, option: Option<String>) {
        let Some(pending) = self.permissions.get(&request).filter(|p| p.session == *id) else {
            return;
        };
        let chosen = match &option {
            Some(option) => match pending.options.iter().find(|o| o.id == *option) {
                Some(o) => Some((o.id.clone(), o.kind)),
                None => return,
            },
            None => None,
        };
        let pending = self.permissions.remove(&request).expect("checked above");
        pending.abort.abort();
        (pending.reply)(option);
        let refused = chosen.as_ref().is_none_or(|(_, kind)| !kind.allows());
        self.apply(
            id,
            match chosen {
                Some((option, kind)) => Update::PermissionState {
                    id: request,
                    state: PermissionState::Decided { option, kind },
                },
                None => Update::PermissionDismissed { id: request },
            },
        );
        self.answered(id);
        let mut outside = false;
        if let Some(session) = self.sessions.get_mut(id) {
            let plan = session
                .conversation
                .permission(request)
                .is_some_and(|p| p.kind == PermissionKind::Plan);
            if plan && refused {
                outside = !session.prompting && session.remote_turn.is_none();
                session.plan_refused = !outside;
            }
        }
        self.refresh_state(id);
        // No turn is there to end, and the user's changes wait for one.
        if outside {
            self.emit(id, SessionEvent::TurnEnded(TurnOutcome::Stopped));
        }
    }

    /// Shows the turns of `replayed` after its first `users` user
    /// messages, as the start of the session's new copy (`012` R3).
    fn keep_tail(&mut self, id: &SessionId, replayed: Conversation, users: usize) {
        let entries = replayed.entries();
        let starts: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Entry::User { .. }))
            .map(|(i, _)| i)
            .collect();
        if starts.len() < users {
            self.apply(id, Update::Notice(Notice::ContextLost));
            return;
        }
        let from = starts.get(users).copied().unwrap_or(entries.len());
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let tail: Vec<(Change, Entry)> = entries[from..]
            .iter()
            .enumerate()
            .map(|(i, e)| (Change::Appended(i), e.clone()))
            .collect();
        session.conversation =
            Conversation::from_entries(tail.iter().map(|(_, e)| e.clone()).collect());
        if !tail.is_empty() {
            self.emit(id, SessionEvent::Conversation(tail));
        }
    }

    /// See [`AgentProcess::hand_off`].
    fn hand_off(&mut self, id: &SessionId) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        if session.prompting || session.state.is_live_turn() {
            return;
        }
        let acp = session.acp.clone();
        self.cancel_requests(id);
        self.end_tasks(id, crate::End::ByUser);
        self.sessions.remove(id);
        self.servers.retain(|_, s| s != id);
        self.children.retain(|_, root| root != id);
        if let Some(acp) = acp {
            self.by_acp.remove(&acp);
            if self.info.close {
                self.pending.push(
                    self.conn
                        .close_and_delete(acp, true, false)
                        .map(|()| Done::Nothing)
                        .boxed(),
                );
            }
        }
        self.emit(id, SessionEvent::Connected(false));
    }

    /// Ends the session here, and with the agent when it offers that: the
    /// process goes on for its other sessions, and so would the tasks of
    /// this one (`073` R7).
    fn close(&mut self, id: &SessionId) {
        self.close_session(id, false);
    }

    fn close_session(&mut self, id: &SessionId, delete: bool) {
        self.cancel_requests(id);
        self.end_tasks(id, crate::End::ByUser);
        self.mcp.remove(id);
        self.servers.retain(|_, s| s != id);
        self.folders.remove(id);
        if let Some(session) = self.sessions.remove(id) {
            if session.in_turn()
                && let Some(acp) = &session.acp
            {
                self.conn.cancel(acp);
            }
            if let Some(acp) = session.acp {
                self.by_acp.remove(&acp);
                self.pending.push(
                    self.conn
                        .close_and_delete(acp, self.info.close, delete)
                        .map(|()| Done::Nothing)
                        .boxed(),
                );
            }
        }
        self.children.retain(|_, root| root != id);
        self.emit(id, SessionEvent::Ended { reason: None });
        self.count_work();
    }

    /// Closes a side chat's fork here and with the agent (`029` R5).
    fn close_side(&mut self, id: &SessionId) {
        self.close_session(id, self.info.delete);
    }

    fn shutdown(&mut self, idle: bool) {
        let ids: Vec<SessionId> = self.sessions.keys().cloned().collect();
        for id in &ids {
            self.cancel_requests(id);
            let live = self.sessions.get(id).is_some_and(Session::in_turn);
            if live {
                self.end_turn(id, Some(Notice::Stopped));
            }
            self.end_tasks(id, crate::End::ByUser);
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
            self.withdraw_questions(id);
            self.end_calls(id);
            self.end_tasks(id, crate::End::AgentGone);
            for (_, p) in self.permissions.drain().filter(|(_, p)| p.session == *id) {
                p.abort.abort();
            }
            let Some(session) = self.sessions.get_mut(id) else {
                continue;
            };
            if session.state == SessionState::Starting {
                let unsent = session.queued_prompt.take().is_some();
                if unsent {
                    self.apply(
                        id,
                        Update::SendFailed {
                            reason: reason.clone(),
                        },
                    );
                    self.emit(
                        id,
                        SessionEvent::SendFailed {
                            reason: reason.clone(),
                        },
                    );
                }
                fail_session(&self.events, id, &reason, hint.clone());
                continue;
            }
            if session.in_turn() {
                session.remote_turn = None;
                let prompting = std::mem::take(&mut session.prompting);
                let unaccepted = !std::mem::replace(&mut session.accepted, true) && prompting;
                session.conversation.cancel_pending();
                if unaccepted {
                    self.apply(
                        id,
                        Update::SendFailed {
                            reason: reason.clone(),
                        },
                    );
                    self.emit(
                        id,
                        SessionEvent::SendFailed {
                            reason: reason.clone(),
                        },
                    );
                }
                self.apply(
                    id,
                    Update::Notice(Notice::Disconnected {
                        stderr_hint: hint.clone(),
                    }),
                );
                if !unaccepted {
                    self.end_fix(id, Some("The agent stopped working".into()));
                }
                self.set_state(id, SessionState::Idle);
                self.emit(id, SessionEvent::TurnEnded(TurnOutcome::Failed));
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
            Done::Checkpointed {
                session,
                turn,
                acp,
                parts,
                result,
            } => self.checkpointed(session, turn, (acp, parts), result),
            Done::Rewound {
                session,
                kept,
                result,
            } => self.rewound(&session, kept, result),
            Done::TaskNotStopped { session, task } => {
                self.task(&session, None, crate::TaskChange::StopFailed(task));
            }
            Done::Hidden { session, result } => self.hidden_done(&session, result),
            Done::Steered {
                session,
                message,
                result,
            } => self.steered(&session, *message, result),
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
            Done::Account(result) => {
                let state = result.unwrap_or(AccountState::NotReported);
                let _ = self.events.unbounded_send(AgentEvent::Account(state));
            }
            Done::Authenticated(result) => {
                let result = result.map_err(|e| e.to_string());
                let _ = self.events.unbounded_send(AgentEvent::LoginEnded(result));
                self.account();
            }
            Done::LoggedOut(result) => {
                let result = result.map_err(|e| e.to_string());
                let _ = self.events.unbounded_send(AgentEvent::LogoutEnded(result));
                self.account();
            }
            Done::QuestionCancelled(request) => {
                if let Some(q) = self.questions.remove(&request) {
                    (q.reply)(crate::FormReply::Cancel);
                    let id = q.session;
                    self.apply(
                        &id,
                        Update::QuestionState {
                            id: request,
                            state: crate::QuestionState::Withdrawn,
                        },
                    );
                    self.refresh_state(&id);
                }
            }
            Done::CallCancelled(request) => {
                if let Some(call) = self.calls.remove(&request) {
                    self.end_call_unanswered(request, call, Why::TimeOut);
                }
            }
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
            Done::RemoteQuiet { session, turn } => {
                let quiet = self.timeouts.remote_quiet;
                let last = self
                    .sessions
                    .get(&session)
                    .filter(|s| s.turn == turn && !s.prompting)
                    .and_then(|s| s.remote_turn);
                // The user is reading what the agent asked.
                let asked = self.permissions.values().any(|p| p.session == session)
                    || self.calls.values().any(|c| c.session == session);
                if asked && last.is_some() {
                    self.pending.push(
                        sleep(quiet)
                            .map(move |_| Done::RemoteQuiet { session, turn })
                            .boxed(),
                    );
                } else if let Some(last) = last {
                    match quiet.checked_sub(last.elapsed()) {
                        // Still talking: look again when the quiet would be up.
                        Some(left) if !left.is_zero() => self.pending.push(
                            sleep(left)
                                .map(move |_| Done::RemoteQuiet { session, turn })
                                .boxed(),
                        ),
                        _ => self.end_remote_turn(&session),
                    }
                }
            }
            Done::CancelTimeout { session, turn } => {
                let stuck = self
                    .sessions
                    .get(&session)
                    .is_some_and(|s| s.turn == turn && s.in_turn());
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
            Done::ConfigSet {
                session,
                choice,
                result,
            } => self.chosen(&session, choice, result),
            Done::FoldersSet {
                session,
                folders,
                refused,
                result,
            } => self.folders_set(&session, folders, refused, result),
            Done::Nothing => {}
        }
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Quota(pools) => {
                let _ = self.events.unbounded_send(AgentEvent::Quota(pools));
            }
            Incoming::Account(state) => {
                let _ = self.events.unbounded_send(AgentEvent::Account(state));
            }
            Incoming::Update { session, update } => {
                if let Some(id) = self.by_acp.get(&session).cloned() {
                    self.update(&id, &session, update);
                } else if let Some(root) = self.children.get(&session).cloned() {
                    self.child_update(&root, &session, update);
                } else {
                    self.buffered.entry(session).or_default().push(update);
                }
            }
            Incoming::Permission {
                session,
                mut tool_call,
                kind,
                plan,
                options,
                reply,
                cancelled,
            } => {
                let Some(id) = self.owner(&session) else {
                    reply(None);
                    return;
                };
                // A child's request is on one of its calls.
                if self.children.contains_key(&session) {
                    tool_call.parent = Some(session);
                }
                self.permission(id, tool_call, (kind, plan), options, reply, cancelled);
            }
            Incoming::Question {
                session,
                request,
                reply,
                cancelled,
            } => {
                let Some(id) = self.owner(&session) else {
                    reply(crate::FormReply::Decline);
                    return;
                };
                self.question(id, request, reply, cancelled);
            }
            Incoming::Mcp {
                server,
                tool_call,
                method,
                params,
                reply,
                cancelled,
            } => match self.servers.get(&server).cloned() {
                None => reply(Err(own::unknown_server())),
                Some(_) if method != own::CALL => reply(own::answer(&method)),
                Some(id) => self.session_call(id, tool_call, &params, reply, cancelled),
            },
            Incoming::ElicitationDone { elicitation_id } => {
                self.link_done(&elicitation_id);
            }
            Incoming::Read {
                session,
                path,
                line,
                limit,
                reply,
            } => {
                let Some(id) = self.owner(&session) else {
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
                let Some(id) = self.owner(&session) else {
                    reply(Err(FsError::InvalidParams("unknown session".into())));
                    return;
                };
                if self.sessions.get(&id).is_some_and(|s| s.read_only) {
                    return reply(Err(FsError::InvalidParams(crate::READ_ONLY_REASON.into())));
                }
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
        contained(&roots(&session.workdir, self.folders.get(id)), path)
    }

    /// The session an agent session id belongs to: its own, or the root of
    /// a child session (`049`).
    fn owner(&self, acp: &str) -> Option<SessionId> {
        self.by_acp
            .get(acp)
            .or_else(|| self.children.get(acp))
            .cloned()
    }

    /// A child's report or a message between sessions, sent on session
    /// `from` (the root or a child) of root `id`. Children are known even
    /// while history replays unseen, so their own updates find their root.
    /// Neither starts a turn.
    fn subagent_update(&mut self, id: &SessionId, from: &str, update: AgentUpdate) {
        let update = match update {
            AgentUpdate::Subagent(mut patch) => {
                self.children.insert(patch.id.clone(), id.clone());
                if self.children.contains_key(from) {
                    patch.parent = Some(from.to_owned());
                }
                // After a load the agent reports every child it knows, ended
                // ones too. A child this connection never saw, reported with
                // no title and not running, is one the saved transcript
                // already shows: adding it would list it twice.
                let seen = self
                    .sessions
                    .get(id)
                    .is_some_and(|s| s.conversation.tool_call(&patch.id).is_some());
                let titled = patch.task.as_deref().is_some_and(|t| !t.is_empty());
                let live = patch.state.is_some_and(crate::SubagentState::is_live);
                if !seen && !titled && !live {
                    return;
                }
                Update::Subagent(patch)
            }
            AgentUpdate::Message {
                sender,
                recipient,
                text,
            } => {
                // Each message comes on both sessions: the one seen from the
                // child is skipped.
                let child = |s: &Option<String>| {
                    s.as_deref()
                        .filter(|s| *s != from && self.children.contains_key(*s))
                        .map(str::to_owned)
                };
                match (child(&recipient), child(&sender)) {
                    (Some(id), _) => Update::SubagentPrompt { id, text },
                    (None, Some(id)) => Update::SubagentReturned { id, text },
                    (None, None) => return,
                }
            }
            _ => return,
        };
        let hidden = self
            .sessions
            .get(id)
            .is_none_or(|s| s.replaying && !s.show_replay);
        if !hidden {
            self.apply(id, update);
        }
    }

    /// An update of child session `child`: its calls and messages join root
    /// `id` marked with it; its title, mode, settings, usage and commands
    /// are its own.
    fn child_update(&mut self, id: &SessionId, child: &str, update: AgentUpdate) {
        let update = match update {
            AgentUpdate::Subagent(_) | AgentUpdate::Message { .. } => {
                return self.subagent_update(id, child, update);
            }
            AgentUpdate::Conversation(update) => update,
            AgentUpdate::Task(change) => return self.task(id, Some(child), change),
            _ => return,
        };
        let (replaying, shown) = self
            .sessions
            .get(id)
            .map_or((false, false), |s| (s.replaying, s.show_replay));
        if replaying && !shown {
            return;
        }
        // The adapter also names the call that started the child, an id the
        // root never saw: the child is the parent.
        let update = match update {
            Update::ToolCall(mut f) => {
                f.parent = Some(child.to_owned());
                Update::ToolCall(f)
            }
            Update::ToolCallUpdate(mut f) => {
                f.parent = Some(child.to_owned());
                Update::ToolCallUpdate(f)
            }
            Update::AgentChunk { text, message_id } => Update::SubagentChunk {
                id: child.to_owned(),
                text,
                message_id,
            },
            _ => return,
        };
        self.idle.touch();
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
        // A replayed edit is history, not a change to review.
        if let Some(tool) = tool
            && !replaying
        {
            self.snapshot(id, &tool, was);
        }
    }

    /// A background task changed; `child` is the sub-agent that has it. What
    /// runs now counts also while history replays.
    fn task(&mut self, id: &SessionId, child: Option<&str>, mut change: crate::TaskChange) {
        if let crate::TaskChange::Started(task) = &mut change {
            task.owner = child.map(str::to_owned);
        }
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let output = matches!(change, crate::TaskChange::Output { .. });
        if output || session.tasks.apply(change.clone()) {
            self.emit(id, SessionEvent::Task(change));
        }
        if !output {
            self.count_work();
        }
    }

    fn update(&mut self, id: &SessionId, from: &str, update: AgentUpdate) {
        if matches!(
            update,
            AgentUpdate::Subagent(_) | AgentUpdate::Message { .. }
        ) {
            return self.subagent_update(id, from, update);
        }
        let (replaying, shown) = self
            .sessions
            .get(id)
            .map_or((false, false), |s| (s.replaying, s.show_replay));
        // A title or the commands count even while history replays unseen.
        let update = match update {
            AgentUpdate::Title(title) => {
                // What the agent derives from a hidden command, such as
                // `/mcp`, does not name the session (`052` R3).
                let derived = self
                    .sessions
                    .get(id)
                    .is_some_and(|s| s.hidden.is_some() || s.hidden_only);
                if !derived {
                    self.emit(id, SessionEvent::Title(title));
                }
                return;
            }
            AgentUpdate::BackgroundAgents(n) => {
                if let Some(session) = self.sessions.get_mut(id) {
                    session.background_agents = n;
                }
                return self.count_work();
            }
            AgentUpdate::McpInit(init) => return self.emit(id, SessionEvent::McpInit(init)),
            AgentUpdate::McpNotice(notice) => {
                if !replaying {
                    self.emit(id, SessionEvent::McpNotice(notice));
                }
                return;
            }
            AgentUpdate::RemoteControl(remote) => {
                if !replaying {
                    self.set_remote_control(id, remote);
                }
                return;
            }
            AgentUpdate::Commands(c) => {
                if let Some(session) = self.sessions.get_mut(id) {
                    session.commands = c.iter().map(|c| c.name.clone()).collect();
                }
                return self.emit(id, SessionEvent::Commands(c));
            }
            // Not part of the history, and no sign of a turn (`059`).
            AgentUpdate::Suggestion(text) => {
                if !replaying {
                    self.emit(id, SessionEvent::Suggestion(text));
                }
                return;
            }
            AgentUpdate::Rewound(cursor) => {
                if !replaying {
                    self.rewound_by_agent(id, &cursor);
                }
                return;
            }
            AgentUpdate::Task(change) => return self.task(id, None, change),
            AgentUpdate::Turn(change) => {
                if !replaying {
                    self.foreign_turn(id, change);
                }
                return;
            }
            update => update,
        };
        if replaying && !shown {
            return;
        }
        // A hidden command's answer is kept apart: nothing of it reaches the
        // conversation, the turn state or the idle clock. A message the user
        // sent elsewhere (Remote Control) ends the capture.
        if !replaying && self.capture_hidden(id, &update) {
            return;
        }
        // The agent said something: it is not idle.
        self.idle.touch();
        if !replaying {
            self.mark_accepted(id);
            if !self.info.reports_turns {
                self.note_remote_turn(id, &update);
            }
            if let AgentUpdate::Conversation(Update::AgentChunk { text, .. }) = &update {
                self.note_remote_control(id, text);
            }
        }
        let usage_report = matches!(update, AgentUpdate::Usage { .. });
        match update {
            // A replayed edit is history, not a change to review.
            AgentUpdate::Conversation(update) if replaying => self.apply(id, update),
            AgentUpdate::Conversation(mut update) => {
                if let Update::Compaction {
                    id: compaction,
                    status,
                    before,
                    ..
                } = &mut update
                    && let Some(session) = self.sessions.get_mut(id)
                {
                    match status {
                        CompactionStatus::InProgress => *before = before.or(session.context_used),
                        CompactionStatus::Completed => {
                            session.compaction_after = Some(compaction.clone());
                        }
                        _ => {}
                    }
                }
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
            AgentUpdate::Config(config) => {
                self.config_reported(id, config);
            }
            AgentUpdate::Subagent(_) | AgentUpdate::Message { .. } => {}
            AgentUpdate::Usage { context, cost } => {
                let usage = SessionUsage {
                    context: Some(context),
                    tokens: None,
                    last_turn: None,
                    session_tokens: None,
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
                if let Some(spent) = &usage.spent
                    && let Some(session) = self.sessions.get_mut(id)
                {
                    session.last_cost = Some(spent.clone());
                }
                let used = usage.context.map(|(used, _)| used);
                let finished = self.sessions.get_mut(id).and_then(|s| {
                    s.context_used = used.or(s.context_used);
                    s.compaction_after.take()
                });
                if let (Some(compaction), Some(used)) = (finished, used) {
                    self.apply(
                        id,
                        Update::Compaction {
                            id: compaction,
                            status: CompactionStatus::Completed,
                            summary: None,
                            before: None,
                            after: Some(used),
                        },
                    );
                }
                self.emit(id, SessionEvent::Usage(usage));
            }
            AgentUpdate::Title(_)
            | AgentUpdate::Commands(_)
            | AgentUpdate::McpInit(_)
            | AgentUpdate::McpNotice(_)
            | AgentUpdate::RemoteControl(_)
            | AgentUpdate::Suggestion(_)
            | AgentUpdate::Turn(_)
            | AgentUpdate::Task(_)
            | AgentUpdate::BackgroundAgents(_)
            | AgentUpdate::Rewound(_) => {}
        }
        // The agent reports usage when a turn it ran for another client ends.
        if usage_report && !replaying && !self.info.reports_turns {
            self.end_remote_turn(id);
        }
    }

    /// Updates that arrive with no prompt in flight are a turn another client
    /// started (Remote Control, a background task): the session runs until
    /// the agent reports its usage, or says nothing for a while (040 R3).
    fn note_remote_turn(&mut self, id: &SessionId, update: &AgentUpdate) {
        let content = matches!(
            update,
            AgentUpdate::Conversation(
                Update::UserChunk { .. }
                    | Update::AgentChunk { .. }
                    | Update::ThoughtChunk { .. }
                    | Update::ToolCall(_)
                    | Update::Plan(_)
                    | Update::PlanText { .. }
            )
        );
        let from_user = matches!(update, AgentUpdate::Conversation(Update::UserChunk { .. }));
        let quiet = self.timeouts.remote_quiet;
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        if !content || session.prompting || session.read_only {
            return;
        }
        if let Some(last) = &mut session.remote_turn {
            *last = Instant::now();
            return;
        }
        // The tail of a turn that just ended is not a new turn; a message
        // of another client always is.
        let trailing = session
            .turn_ended
            .is_some_and(|ended| ended.elapsed() < Duration::from_secs(2));
        if trailing && !from_user {
            return;
        }
        let Some(turn) = self.begin_foreign_turn(id) else {
            return;
        };
        let session = id.clone();
        self.pending.push(
            sleep(quiet)
                .map(move |_| Done::RemoteQuiet { session, turn })
                .boxed(),
        );
    }

    /// The session runs without a prompt of Coris; the turn's number.
    fn begin_foreign_turn(&mut self, id: &SessionId) -> Option<u32> {
        let session = self.sessions.get_mut(id)?;
        session.remote_turn = Some(Instant::now());
        session.turn += 1;
        session.turn_changes = 0;
        session.cancel_requested = false;
        session.cost_before = session.last_cost.clone();
        let turn = session.turn;
        self.emit(id, SessionEvent::TurnStarted(turn));
        self.refresh_state(id);
        Some(turn)
    }

    /// The agent says that it works, or stopped working, without a prompt
    /// of Coris (`073` R5).
    fn foreign_turn(&mut self, id: &SessionId, change: TurnChange) {
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        self.idle.touch();
        let runs = session.remote_turn.is_some();
        match change {
            TurnChange::Started { by_user } => {
                let ours = session.prompting || session.hidden.is_some() || session.read_only;
                if !ours && !runs {
                    self.begin_foreign_turn(id);
                    if !by_user {
                        self.apply(id, Update::SelfStarted { reason: None });
                    }
                }
            }
            // The answer that follows finds it done.
            TurnChange::PromptEnded(end) if session.hidden.is_some() => self.hidden_done(id, end),
            TurnChange::PromptEnded(end) => {
                let turn = session.turn;
                self.prompted(id.clone(), turn, end);
            }
            TurnChange::Ended(end) => {
                if runs && !session.prompting {
                    let cancelled = session.cancel_requested;
                    self.count_tokens(id, &end);
                    let notice = self.ending_notice(end, cancelled);
                    self.end_turn(id, notice);
                }
            }
        }
    }

    fn end_remote_turn(&mut self, id: &SessionId) {
        if self
            .sessions
            .get(id)
            .is_some_and(|s| s.remote_turn.is_some() && !s.prompting)
        {
            self.end_turn(id, None);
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
        let roots = roots(&session.workdir, self.folders.get(id));
        let inside = |p: &PathBuf| contained(&roots, p).ok();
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
        (kind, plan): (PermissionKind, Option<String>),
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
        // Coris's own tools: the call then reaches Coris, which decides, so
        // the user is not asked twice (`089` R4). It allows nothing by this.
        let own = call.as_ref().and_then(|c| c.mcp.as_ref()).is_some_and(|m| {
            m.server == crate::between::SERVER
                && crate::between::is_tool(&m.tool)
                && self.servers.values().any(|s| *s == id)
        });
        if own
            && let Some(once) = (options.iter()).find(|o| o.kind == PermissionOptionKind::AllowOnce)
        {
            return reply(Some(once.id.clone()));
        }
        // A sub-agent's plan is not reviewed (`049`): its request is drawn in
        // its block, as any other.
        let plan = plan.filter(|_| call.as_ref().is_none_or(|c| c.parent.is_none()));
        // A new request on the same tool call replaces the pending one (R5),
        // and a new plan the one that waits (`069`).
        let replaced: Vec<RequestId> = self
            .sessions
            .get(&id)
            .map(|s| {
                s.conversation
                    .entries()
                    .iter()
                    .filter(|e| {
                        plan.is_some() && matches!(e, Entry::PlanReview(_))
                            || e.request().is_some_and(|p| p.tool_call == tool_id)
                    })
                    .filter_map(|e| e.pending_request().map(|p| p.id))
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
        // A side chat edits nothing and runs nothing (`029` R3), and a tool
        // turned off in Settings is not run (`051` FR-011): refused before
        // the user's settings, which might allow it.
        let title = call.as_ref().map(|c| c.title.as_str()).unwrap_or_default();
        let refusal = if self.sessions.get(&id).is_some_and(|s| s.read_only)
            && matches!(
                kind,
                PermissionKind::Edit
                    | PermissionKind::Command
                    | PermissionKind::Other
                    | PermissionKind::Plan
            ) {
            Some(crate::READ_ONLY_REASON)
        } else if self
            .mcp
            .get(&id)
            .is_some_and(|l| l.turned_off(title).is_some())
        {
            Some(crate::mcp::TOOL_OFF_REASON)
        } else {
            None
        };
        if let Some(refusal) = refusal {
            let reject = [
                PermissionOptionKind::RejectOnce,
                PermissionOptionKind::RejectAlways,
            ]
            .iter()
            .find_map(|k| options.iter().find(|o| o.kind == *k))
            .map(|o| (o.id.clone(), o.kind));
            let state = match &reject {
                Some((option, kind)) => PermissionState::Decided {
                    option: option.clone(),
                    kind: *kind,
                },
                None => PermissionState::Cancelled,
            };
            reply(reject.map(|(option, _)| option));
            self.apply(
                &id,
                Update::Permission(entry(state, Some(refusal.to_owned()))),
            );
            self.refresh_state(&id);
            return;
        }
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
        let request = entry(PermissionState::Pending, None);
        self.apply(
            &id,
            match plan {
                Some(text) => Update::PlanRequest { request, text },
                None => Update::Permission(request),
            },
        );
        self.refresh_state(&id);
    }

    /// A question, form or link arrives: it waits in the transcript for the
    /// user, like a permission request (`040` R4). A side chat is read only
    /// and declines at once.
    fn question(
        &mut self,
        id: SessionId,
        mut request: crate::QuestionRequest,
        reply: Reply<crate::FormReply>,
        cancelled: BoxFuture<'static, ()>,
    ) {
        let read_only = self.sessions.get(&id).is_some_and(|s| s.read_only);
        let request_id = self.request_id();
        request.id = request_id;
        if read_only {
            reply(crate::FormReply::Decline);
            request.state = crate::QuestionState::Declined {
                at: crate::now_millis(),
            };
            self.apply(&id, Update::Question(request));
            return;
        }
        let (cancelled, abort) = abortable(cancelled);
        self.pending.push(
            cancelled
                .map(move |r| match r {
                    Ok(()) => Done::QuestionCancelled(request_id),
                    Err(_) => Done::Nothing,
                })
                .boxed(),
        );
        self.questions.insert(
            request_id,
            PendingQuestion {
                session: id.clone(),
                reply,
                abort,
            },
        );
        self.apply(&id, Update::Question(request));
        self.refresh_state(&id);
    }

    /// The agent calls one of Coris's own tools (`089`): the UI decides.
    fn session_call(
        &mut self,
        id: SessionId,
        tool_call: Option<String>,
        params: &serde_json::Value,
        reply: Reply<Result<serde_json::Value, own::Fault>>,
        cancelled: BoxFuture<'static, ()>,
    ) {
        let tool = params["name"].as_str().unwrap_or_default();
        let asked = match crate::between::parse(tool, &params["arguments"]) {
            Ok(asked) => asked,
            Err(why) => return reply(Ok(own::told(&why, true))),
        };
        let request = self.request_id();
        let given_up = cancelled.shared();
        let (cancelled, abort) = abortable(given_up.clone());
        self.pending.push(
            cancelled
                .map(move |r| match r {
                    Ok(()) => Done::CallCancelled(request),
                    Err(_) => Done::Nothing,
                })
                .boxed(),
        );
        self.calls.insert(
            request,
            PendingCall {
                session: id.clone(),
                reply,
                abort,
                given_up,
            },
        );
        self.emit(
            &id,
            SessionEvent::SessionCall {
                request,
                tool_call,
                asked,
            },
        );
    }

    /// The call waits for the user, with its entry in the transcript.
    fn show_step(&mut self, id: &SessionId, step: Box<SessionStep>) {
        if self.calls.get(&step.id).is_some_and(|c| c.session == *id) {
            self.apply(id, Update::Session(step));
            self.refresh_state(id);
        }
    }

    /// The call is over: its entry says what came of it, and the agent is
    /// told `text`.
    fn end_call(&mut self, id: &SessionId, step: Box<SessionStep>, text: &str, error: bool) {
        if let Some(call) = self.calls.remove(&step.id) {
            call.abort.abort();
            (call.reply)(Ok(own::told(text, error)));
        }
        self.answered(id);
        self.apply(id, Update::Session(step));
        self.refresh_state(id);
    }

    /// The calls of a session that still wait end with its turn.
    fn end_calls(&mut self, id: &SessionId) {
        let waiting = self.calls.extract_if(|_, c| c.session == *id);
        for (request, call) in waiting.collect::<Vec<_>>() {
            // The agent can give up and end its turn at once, and the turn's
            // end can be read first.
            let why = match call.given_up.clone().now_or_never() {
                Some(()) => Why::TimeOut,
                None => Why::TurnEnded,
            };
            self.end_call_unanswered(request, call, why);
        }
    }

    fn end_call_unanswered(&mut self, request: RequestId, call: PendingCall, why: Why) {
        call.abort.abort();
        let id = call.session;
        let step = self.sessions.get(&id).and_then(|s| {
            let mut steps = s.conversation.waiting_steps();
            steps.find(|step| step.id == request).cloned()
        });
        let text = match step {
            Some(mut step) => {
                step.state = StepState::NotDone(why);
                let (text, _) = step.answer();
                self.apply(&id, Update::Session(Box::new(step)));
                text
            }
            None => "Not done: the turn ended.".into(),
        };
        (call.reply)(Ok(own::told(&text, true)));
        self.emit(&id, SessionEvent::CallGone(request));
        self.refresh_state(&id);
    }

    /// The user answers a question, form or link.
    fn answer_question(&mut self, id: &SessionId, request: RequestId, reply: crate::QuestionReply) {
        let Some(mut settled) = self
            .sessions
            .get(id)
            .and_then(|s| s.conversation.question(request))
            .cloned()
        else {
            return;
        };
        let Some(form) = settled.answer(reply, crate::now_millis()) else {
            return;
        };
        if let Some(pending) = self.questions.remove(&request) {
            pending.abort.abort();
            (pending.reply)(form);
        }
        self.apply(
            id,
            Update::QuestionState {
                id: request,
                state: settled.state,
            },
        );
        self.refresh_state(id);
    }

    /// The questions of a session that are still waiting are taken back: the
    /// agent is told `cancel` (the turn ended, the session closed).
    fn withdraw_questions(&mut self, id: &SessionId) {
        let requests: Vec<RequestId> = self
            .questions
            .iter()
            .filter(|(_, q)| q.session == *id)
            .map(|(r, _)| *r)
            .collect();
        for request in requests {
            if let Some(q) = self.questions.remove(&request) {
                q.abort.abort();
                (q.reply)(crate::FormReply::Cancel);
            }
            self.apply(
                id,
                Update::QuestionState {
                    id: request,
                    state: crate::QuestionState::Withdrawn,
                },
            );
        }
    }

    /// The server says the link step of `elicitation_id` is over.
    fn link_done(&mut self, elicitation_id: &str) {
        let found = self.sessions.iter().find_map(|(id, s)| {
            s.conversation.entries().iter().find_map(|e| match e {
                Entry::Question(q)
                    if q.state == crate::QuestionState::Opened
                        && matches!(&q.body, crate::QuestionBody::Link { elicitation_id: e, .. } if e == elicitation_id) =>
                {
                    Some((id.clone(), q.id))
                }
                _ => None,
            })
        });
        if let Some((id, request)) = found {
            self.apply(
                &id,
                Update::QuestionState {
                    id: request,
                    state: crate::QuestionState::Completed,
                },
            );
        }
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

/// The folders a session may read and write: its own, then the added ones.
fn roots(workdir: &Path, added: Option<&Vec<PathBuf>>) -> Vec<PathBuf> {
    std::iter::once(workdir.to_path_buf())
        .chain(added.into_iter().flatten().cloned())
        .collect()
}

/// A file's text, whatever its encoding; `None` when it cannot be read.
fn file_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// See [`Driver::contained`].
fn contained(roots: &[PathBuf], path: &Path) -> Result<PathBuf, FsError> {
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
    if roots.iter().any(|root| canonical.starts_with(root)) {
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

/// The same tests over version 2 of the protocol (`073` FR-002).
#[cfg(test)]
#[path = "driver/tests.rs"]
#[allow(clippy::duplicate_mod)]
mod tests_v2;
