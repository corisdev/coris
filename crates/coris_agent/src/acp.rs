//! The only module that names `agent_client_protocol` (Principle V): the
//! connection, the requests Coris sends, the agent's requests it serves, and
//! the conversion of every protocol type into Coris's own.
//!
//! Two versions of the protocol are spoken: [`v2`] with the built-in agents,
//! whose sessions report background work (`073`), and [`v1`] with every other
//! agent. A protocol upgrade touches this module alone. Nothing it exports
//! carries an SDK type, nor says which version runs: agent requests reach the
//! driver as [`Incoming`] values whose replies are plain closures.

use std::path::PathBuf;

use futures::channel::mpsc;
use futures::future::BoxFuture;

use crate::compose::{PromptCaps, PromptPart};
use crate::conversation::{
    LoginMethod, PermissionKind, PermissionOption, SubagentPatch, ToolCallFields, Update,
};
use crate::mcp::McpLaunch;
use crate::process::Pipes;
use crate::{
    AccountState, AgentError, ConfigChoice, ListedSession, QuotaPool, SessionModes, SlashCommand,
};

mod patch;
mod question;
mod v1;
mod v2;

/// Where a session works: its own folder, and the ones the user added
/// (`085`), always the whole list.
#[derive(Debug, Clone)]
pub(crate) struct Workdirs {
    pub cwd: PathBuf,
    pub folders: Vec<PathBuf>,
}

/// What the agent offered in `initialize`.
#[derive(Debug, Clone, Default)]
pub(crate) struct AgentInfo {
    /// The agent says itself when it works ([`TurnChange`]).
    pub reports_turns: bool,
    pub load_session: bool,
    pub resume_session: bool,
    pub list_sessions: bool,
    /// `quota/status` and `quota/status_update` (FR-022).
    pub quota: bool,
    pub login_methods: Vec<LoginMethod>,
    /// `auth/status` and `auth/status_update` (`085`).
    pub account: bool,
    /// `logout`, `auth/logout` with version 2.
    pub logout: bool,
    /// What a prompt may hold (research R1).
    pub prompt: PromptCaps,
    /// `session/fork` (needs cursors to fork before a message).
    pub fork: bool,
    /// A session may work in more folders than its own (`085`).
    pub folders: bool,
    /// `session/close`.
    pub close: bool,
    /// `session/delete`.
    pub delete: bool,
    /// The steering extension: `_meta.steering.supported`.
    pub steering: bool,
    /// MCP servers that are commands: always in version 1 (`088` R9).
    pub mcp_stdio: bool,
    /// `mcpCapabilities`: MCP servers over HTTP and over SSE (`051`).
    pub mcp_http: bool,
    pub mcp_sse: bool,
    /// MCP servers of the client's own, over this connection (`089`).
    pub mcp_acp: bool,
}

/// The options for Claude Code in a session request's `_meta`: the tools it
/// hides (`051` R2) and, without `suggest`, no suggested next message (`059`
/// R2). Its own messages between sessions go around Coris: it lists no other
/// session, and a text from one starts nothing (`089` R5). In a restricted
/// folder it reads the user's settings only, as those of the folder run hooks
/// and MCP servers before any request reaches Coris (`015` FR-017). In any
/// other it takes up no changed settings or skills while it runs, and asks
/// before it edits them (`091` R5). Other agents ignore them.
fn claude_options(launch: &McpLaunch, suggest: bool) -> serde_json::Value {
    let mut disallowed = launch.disallowed();
    disallowed.push("ListAgents".into());
    let mut options = serde_json::json!({
        "disallowedTools": disallowed,
        "settings": { "crossSessionInbound": "refuse" },
    });
    if !suggest {
        options["promptSuggestions"] = false.into();
    }
    if launch.restricted {
        options["settingSources"] = serde_json::json!(["user"]);
    } else {
        // Code 2 is documented as "do not take up the change".
        options["settings"]["hooks"] = serde_json::json!({ "ConfigChange": [{
            "matcher": "project_settings|local_settings|skills",
            "hooks": [{ "type": "command", "command": "exit 2" }],
        }] });
        options["settings"]["permissions"] = serde_json::json!({ "ask": guards(&launch.guarded) });
    }
    options
}

/// The rules that make an edit of what a folder brings ask. The files are
/// those of `permissions::brings`, as Claude Code matches paths.
fn guards(scripts: &[String]) -> Vec<String> {
    const FILES: [&str; 9] = [
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".claude/skills/**",
        ".claude/commands/**",
        ".claude/agents/**",
        ".mcp.json",
        ".codex/**",
        ".agents/**",
        ".coris/settings.json",
    ];
    // In a rule these would mean something else.
    let literal =
        |path: &String| path.replace(['*', '[', ']', '{', '}', '(', ')', '!', '\\', ','], "?");
    let files = FILES.into_iter().map(str::to_owned);
    let files = files.chain(scripts.iter().map(literal));
    files.map(|file| format!("Edit(**/{file})")).collect()
}

/// A session the agent opened, loaded or resumed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Opened {
    pub session_id: String,
    pub modes: Option<SessionModes>,
    pub config: Option<Vec<ConfigChoice>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StopReason {
    EndTurn,
    Cancelled,
    Other(String),
}

/// An error the agent answered with, or the connection failed with.
#[derive(Debug, Clone)]
pub(crate) struct AcpError {
    pub code: i32,
    pub message: String,
    /// The connection closed before an answer: the crash handling reports it.
    pub closed: bool,
}

impl AcpError {
    pub fn is_auth_required(&self) -> bool {
        self.code == -32000
    }

    /// The "aborted"/"cancelled" error some agents answer a cancelled prompt
    /// with (Zed `suppress_abort_err`).
    pub fn is_abort(&self) -> bool {
        let m = self.message.to_lowercase();
        self.code == -32800 || m.contains("abort") || m.contains("cancel")
    }
}

impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn acp_error(error: agent_client_protocol::Error) -> AcpError {
    let closed = agent_client_protocol::is_incoming_transport_closed(&error)
        || agent_client_protocol::is_connection_terminated(&error);
    let detail = match &error.data {
        Some(serde_json::Value::String(detail)) => Some(detail.clone()),
        Some(data) => data
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::to_owned),
        None => None,
    };
    let message = match detail {
        Some(detail) if !closed => format!("{}: {detail}", error.message),
        _ => error.message.clone(),
    };
    AcpError {
        code: error.code.value(),
        message,
        closed,
    }
}

/// An error answered to an agent's file request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FsError {
    /// Outside the session's folder, a bad line, or a relative path.
    InvalidParams(String),
    NotFound(String),
    Internal(String),
}

/// A session update in Coris's terms.
// Passed once from the connection to the driver, never stored: boxing the
// conversation update would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub(crate) enum AgentUpdate {
    Conversation(Update),
    Mode(String),
    Config(Vec<ConfigChoice>),
    /// `usage_update`: tokens in the context window, its size, and the cost
    /// as an amount and a currency.
    Usage {
        context: (u64, u64),
        cost: Option<(f64, String)>,
    },
    /// `session_info_update`: the title the agent gives the session.
    Title(String),
    /// `_claude/sdkMessage` `system/init`: the MCP servers Claude Code
    /// reports (`052`).
    McpInit(crate::mcp::session::Init),
    /// An agent message that tells an MCP server failed (`052` R5).
    McpNotice(crate::mcp::session::McpNotice),
    /// A notice that Remote Control started with the session, or could not
    /// (`040`).
    RemoteControl(Option<crate::RemoteControl>),
    /// `available_commands_update`: the session's commands, all of them.
    Commands(Vec<SlashCommand>),
    /// `subagent_update`: a child session of this one (`049`).
    Subagent(Box<SubagentPatch>),
    /// `session_message`: text one session sent another (a sub-agent's task
    /// or its answer).
    Message {
        sender: Option<String>,
        recipient: Option<String>,
        text: String,
    },
    /// `prompt_suggestions_update`: the next message the agent suggests,
    /// or `None` when it withdraws it (`059`).
    Suggestion(Option<String>),
    /// `session_rewound`: the history after this cursor is gone (`064`).
    Rewound(String),
    /// Work Coris did not ask for started or ended (`073` R5).
    Turn(TurnChange),
    /// A background task of the session (`073` R3).
    Task(crate::TaskChange),
    /// How many sub-agents the session lists as running in the background:
    /// no tasks, but the agent works for them (`073` R7).
    BackgroundAgents(usize),
}

/// How a turn ended, and the session's input and output tokens when the
/// agent reports them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prompted {
    pub stop: StopReason,
    pub tokens: Option<crate::TurnTokens>,
}

/// How the agent answered a steer (research R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Steered {
    /// The message joined the running turn.
    Injected,
    /// No turn is running: the message must go as a prompt.
    PromptRequired,
}

pub(crate) type Reply<T> = Box<dyn FnOnce(T) + Send>;

/// A request or notification from the agent.
pub(crate) enum Incoming {
    Update {
        session: String,
        update: AgentUpdate,
    },
    Permission {
        session: String,
        tool_call: ToolCallFields,
        kind: PermissionKind,
        /// The plan a [`PermissionKind::Plan`] request is about.
        plan: Option<String>,
        options: Vec<PermissionOption>,
        /// `Some(option id)` selects; `None` answers Cancelled.
        reply: Reply<Option<String>>,
        /// Completes when the agent sends `$/cancel_request` for it.
        cancelled: BoxFuture<'static, ()>,
    },
    /// A question, form or link (`elicitation/create`); the driver gives it
    /// its id.
    Question {
        session: String,
        request: crate::QuestionRequest,
        reply: Reply<crate::FormReply>,
        /// Completes when the agent sends `$/cancel_request` for it.
        cancelled: BoxFuture<'static, ()>,
    },
    /// `mcp/message`: a request to Coris's own MCP server (`089`).
    Mcp {
        /// The id a session got for it.
        server: String,
        tool_call: Option<String>,
        method: String,
        params: serde_json::Value,
        reply: Reply<Result<serde_json::Value, crate::mcp::own::Fault>>,
        /// Completes when the agent sends `$/cancel_request` for it.
        cancelled: BoxFuture<'static, ()>,
    },
    /// `elicitation/complete`: the server is done with a link.
    ElicitationDone { elicitation_id: String },
    Read {
        session: String,
        path: PathBuf,
        line: Option<u32>,
        limit: Option<u32>,
        reply: Reply<Result<String, FsError>>,
    },
    Write {
        session: String,
        path: PathBuf,
        content: String,
        reply: Reply<Result<(), FsError>>,
    },
    /// `quota/status_update`: the agent's whole quota snapshot.
    Quota(Vec<QuotaPool>),
    /// `auth/status_update`.
    Account(AccountState),
}

/// How the agent's own word on whether it works reads. Only version 2 has
/// it; with version 1 the driver guesses from the updates (`040` R3).
#[derive(Debug, Clone)]
pub(crate) enum TurnChange {
    /// Work started that no prompt of Coris asked for: another client's
    /// message, or (`by_user` false) the agent going on by itself.
    Started { by_user: bool },
    /// That work ended.
    Ended(Result<Prompted, AcpError>),
    /// Coris's prompt ended, in order with the updates: the agent may go on
    /// by itself at once, before the prompt's own answer is read.
    PromptEnded(Result<Prompted, AcpError>),
}

/// The protocol version to connect with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Version {
    V1,
    V2,
}

/// What `initialize` led to.
#[derive(Debug)]
pub(crate) enum Initialized {
    Ready(AgentInfo),
    /// Asked for version 2, the agent only speaks version 1: this
    /// connection is of no use, another must start.
    OnlyV1,
}

/// The client's side of one connection.
#[derive(Clone)]
pub(crate) enum Conn {
    V1(v1::Conn),
    V2(v2::Conn),
}

/// Runs a client connection over `pipes`, handing the agent's requests to
/// `incoming`, until `main` returns or the connection fails.
pub(crate) async fn connect<R>(
    pipes: Pipes,
    version: Version,
    incoming: mpsc::UnboundedSender<Incoming>,
    main: impl AsyncFnOnce(Conn) -> R,
) -> Result<R, AcpError> {
    match version {
        Version::V1 => v1::connect(pipes, incoming, async |c| main(Conn::V1(c)).await).await,
        Version::V2 => v2::connect(pipes, incoming, async |c| main(Conn::V2(c)).await).await,
    }
}

/// The same call on whichever version runs.
macro_rules! both {
    ($self:ident, $conn:ident => $call:expr) => {
        match $self {
            Conn::V1($conn) => $call,
            Conn::V2($conn) => $call,
        }
    };
}

type Answer<T> = BoxFuture<'static, Result<T, AcpError>>;

/// The same for a request that opens a session, unless its folder brings
/// what the user has not allowed.
macro_rules! open {
    ($self:ident, $launch:ident, $conn:ident => $call:expr) => {
        match $launch.refused {
            true => Box::pin(std::future::ready(Err(AcpError {
                code: 0,
                message: NOT_ALLOWED.into(),
                closed: false,
            }))),
            false => both!($self, $conn => $call),
        }
    };
}

const NOT_ALLOWED: &str =
    "What this folder brings for agents changed. Send a message to review it.";

impl Conn {
    /// `initialize`: terminal login, questions, sub-agents, cursors with
    /// rewind and, with `suggest`, suggested messages; over version 1 also
    /// files. Never `_meta.jetbrains`: the adapters take whoever sends it
    /// for another client and leave things out (`073` R0).
    pub async fn initialize(&self, suggest: bool) -> Result<Initialized, AgentError> {
        both!(self, c => c.initialize(suggest).await)
    }

    pub fn new_session(&self, at: Workdirs, launch: &McpLaunch, suggest: bool) -> Answer<Opened> {
        open!(self, launch, c => c.new_session(at, launch, suggest))
    }

    /// Clear: `session/close` for the old conversation when the agent offers
    /// it, then `session/new` in the same folder. A close that fails is
    /// ignored: the old id is forgotten either way.
    pub fn clear_session(
        &self,
        old: Option<String>,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> Answer<Opened> {
        open!(self, launch, c => c.clear_session(old, at, launch, suggest))
    }

    /// `session/fork` at a cursor: a new agent session whose history is the
    /// source's before the cursor. Without one the agent forks at the latest
    /// position it can (`029` R1). With `mode`, the fork is switched to it
    /// before it counts as open; a fork whose mode cannot be set is closed
    /// and fails (`029` R4).
    pub fn fork_session(
        &self,
        session: String,
        cursor: Option<String>,
        at: Workdirs,
        mode: Option<String>,
        launch: &McpLaunch,
        suggest: bool,
    ) -> Answer<Opened> {
        open!(self, launch, c => c.fork_session(session, cursor, at, mode, launch, suggest))
    }

    /// `session/close` when the agent has it, then `session/delete` when it
    /// has that; failures are ignored, the session is forgotten either way.
    pub fn close_and_delete(
        &self,
        session: String,
        close: bool,
        delete: bool,
    ) -> BoxFuture<'static, ()> {
        both!(self, c => c.close_and_delete(session, close, delete))
    }

    /// Opens a past session, its history replayed: `session/load`, or with
    /// version 2 `session/resume` from the start.
    pub fn load_session(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> Answer<Opened> {
        open!(self, launch, c => c.load_session(session, at, launch, suggest))
    }

    pub fn resume_session(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> Answer<Opened> {
        open!(self, launch, c => c.resume_session(session, at, launch, suggest))
    }

    /// `session/rewind` to a cursor the agent marked for it (`064` R1). The
    /// agent reports the cut with `session_rewound` before it answers.
    pub fn rewind(&self, session: &str, cursor: String) -> Answer<()> {
        both!(self, c => c.rewind(session, cursor))
    }

    /// The message joins the running turn without cancelling it;
    /// `PromptRequired` when no turn runs.
    pub fn steer(&self, session: &str, parts: Vec<PromptPart>) -> Answer<Steered> {
        both!(self, c => c.steer(session, parts))
    }

    /// `session/prompt` with the user's text, exactly as typed (R14);
    /// completes when its turn ends.
    pub fn prompt(&self, session: &str, parts: Vec<PromptPart>) -> Answer<Prompted> {
        both!(self, c => c.prompt(session, parts))
    }

    /// `quota/status`: the agent's quota snapshot (FR-022).
    pub fn quota_status(&self) -> Answer<Vec<QuotaPool>> {
        both!(self, c => c.quota_status())
    }

    /// `session/list` in `cwd`, following the agent's pages up to
    /// [`LIST_PAGES`].
    pub fn list_sessions(&self, cwd: PathBuf) -> Answer<Vec<ListedSession>> {
        both!(self, c => c.list_sessions(cwd))
    }

    pub fn cancel(&self, session: &str) {
        both!(self, c => c.cancel(session));
    }

    /// Asks to stop one background task of `session`, a child session's own
    /// for a sub-agent's task. The answer says only that the agent took it
    /// (`073` R6).
    pub fn stop_task(&self, session: &str, task: &str) -> Answer<()> {
        match self {
            // Version 1 reports no tasks.
            Conn::V1(_) => Box::pin(futures::future::ready(Ok(()))),
            Conn::V2(c) => c.stop_task(session, task),
        }
    }

    pub fn set_mode(&self, session: &str, mode: String) -> Answer<()> {
        both!(self, c => c.set_mode(session, mode))
    }

    pub fn set_config(
        &self,
        session: &str,
        id: String,
        value: String,
        switch: bool,
    ) -> Answer<Vec<ConfigChoice>> {
        both!(self, c => c.set_config(session, id, value, switch))
    }

    /// Logs in with the method the user picked; never a secret.
    pub fn authenticate(&self, method: String) -> Answer<()> {
        both!(self, c => c.authenticate(method))
    }

    /// `auth/status`: who is logged in (`085`).
    pub fn auth_status(&self) -> Answer<AccountState> {
        both!(self, c => c.auth_status())
    }

    /// Logs the agent's account out, on the whole computer.
    pub fn logout(&self) -> Answer<()> {
        both!(self, c => c.logout())
    }

    /// Completes when the agent closes its output (exit or crash).
    pub fn closed(&self) -> BoxFuture<'static, ()> {
        both!(self, c => c.closed())
    }
}

/// The version in the SDK's refusal of an answer to `initialize`, which it
/// gives before Coris sees the answer.
fn unsupported_version(message: &str) -> Option<u16> {
    ["unsupported ACP protocol version ", "peer negotiated "]
        .iter()
        .find_map(|marker| message.split(marker).nth(1))
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
}

/// Pages of `session/list` read at most: enough for a history popover.
const LIST_PAGES: usize = 5;

/// Unix milliseconds of an ISO 8601 / RFC 3339 time such as
/// `2026-12-12T16:22:28.123Z` or `…+07:00`; `None` when it does not parse.
fn iso_millis(text: &str) -> Option<u64> {
    let (date, rest) = text.trim().split_once(['T', ' '])?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let zone_at = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (clock, zone) = rest.split_at(zone_at);
    let mut c = clock.split(':');
    let (h, min) = (
        c.next()?.parse::<i64>().ok()?,
        c.next()?.parse::<i64>().ok()?,
    );
    let secs: f64 = c.next().unwrap_or("0").parse().ok()?;
    let offset = match zone.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let digits = &zone[1..];
            let (oh, om) = digits
                .split_once(':')
                .unwrap_or(digits.split_at(digits.len().min(2)));
            let om = if om.is_empty() {
                0
            } else {
                om.parse::<i64>().ok()?
            };
            let minutes = oh.parse::<i64>().ok()? * 60 + om;
            if sign == '+' { minutes } else { -minutes }
        }
        _ => 0,
    };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let millis =
        (days * 86_400 + h * 3_600 + (min - offset) * 60) * 1000 + (secs * 1000.0).round() as i64;
    u64::try_from(millis).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times_read_as_unix_millis() {
        assert_eq!(iso_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_millis("2026-12-12T16:22:28Z"), Some(1_797_092_548_000));
        assert_eq!(
            iso_millis("2026-12-12T16:22:28.250Z"),
            Some(1_797_092_548_250)
        );
        assert_eq!(
            iso_millis("2026-12-12T23:22:28+07:00"),
            Some(1_797_092_548_000)
        );
        assert_eq!(
            iso_millis("2026-12-12T15:22:28-0100"),
            Some(1_797_092_548_000)
        );
        assert_eq!(iso_millis("yesterday"), None);
    }
}
