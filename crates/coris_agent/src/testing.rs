//! A scripted fake agent for tests, built from the same SDK (research R3).
//!
//! A [`Script`] lists, per prompt text, the steps the agent plays: text
//! chunks, thoughts, plans, tool calls, permission requests with a branch
//! per answer, file reads and writes, edits written behind Coris's back,
//! waiting for a cancel, and exits. It runs in process through
//! [`AgentProcess::in_process`](crate::AgentProcess::in_process), or as the
//! `coris-fake-agent` binary over stdio.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentAuthCapabilities, AuthAccount, AuthMethodTerminal, AuthState, AuthStatusCapabilities,
    AuthStatusRequest, AuthStatusResponse, AuthStatusUpdateNotification, LogoutCapabilities,
    LogoutRequest, LogoutResponse,
};
use agent_client_protocol::v1::schema::{
    AgentCapabilities, AuthMethod, AuthMethodAgent, AuthenticateRequest, AuthenticateResponse,
    AvailableCommand, AvailableCommandInput, AvailableCommandsUpdate, CancelNotification,
    CompleteElicitationNotification, Content, ContentBlock, ContentChunk, Cost,
    CreateElicitationRequest, CurrentModeUpdate, Diff, InitializeRequest, InitializeResponse,
    ListSessionsRequest, ListSessionsResponse, LoadSessionRequest, LoadSessionResponse,
    McpCapabilities, McpServer, NewSessionRequest, NewSessionResponse,
    PermissionOption as AcpOption, PermissionOptionKind as AcpOptionKind, Plan, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, PlanMarkdown, PlanUpdate, PlanUpdateContent, PromptRequest,
    PromptResponse, QuotaCapabilities, QuotaMeter as AcpMeter, QuotaPool as AcpPool,
    QuotaStatusRequest, QuotaStatusResponse, QuotaStatusUpdateNotification, ReadTextFileRequest,
    RequestPermissionOutcome, RequestPermissionRequest, ResumeSessionRequest,
    ResumeSessionResponse, SessionCapabilities, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigSelectOption, SessionInfo as AcpSessionInfo, SessionInfoUpdate,
    SessionListCapabilities, SessionMode, SessionModeState, SessionNotification,
    SessionResumeCapabilities, SessionUpdate, SetSessionConfigOptionRequest,
    SetSessionConfigOptionResponse, SetSessionModeRequest, SetSessionModeResponse,
    StopReason as AcpStopReason, TextContent, ToolCall as AcpToolCall, ToolCallContent,
    ToolCallLocation, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
    ToolKind as AcpToolKind, UnstructuredCommandInput, Usage, UsageUpdate, WriteTextFileRequest,
};
use agent_client_protocol::v1::schema::{
    CloseSessionRequest, CloseSessionResponse, CompactionStatus as AcpCompactionStatus,
    CompactionSummaryChunk, CompactionUpdate, CursorAnchor as AcpCursorAnchor,
    CursorAnchorPosition, CursorCapabilities, CursorForkCapabilities, CursorMessageAnchor,
    CursorRewindCapabilities, CursorUpdate, DeleteSessionRequest, DeleteSessionResponse,
    ForkSessionRequest, ForkSessionResponse, MessageMcpNotification, MessageMcpRequest,
    MessageMcpResponse, PromptCapabilities, RewindSessionRequest, RewindSessionResponse,
    SessionAdditionalDirectoriesCapabilities, SessionCloseCapabilities, SessionDeleteCapabilities,
    SessionForkCapabilities, SessionId as AcpSessionId, SessionRewound, ToolCallId,
};
use agent_client_protocol::{Client, Lines, UntypedMessage};
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use serde::{Deserialize, Serialize};

use crate::conversation::{PermissionOptionKind, PlanStatus, ToolKind, ToolStatus};
use crate::process::{Pipes, TrafficLog};

mod replay;
mod wire_v2;

pub use replay::replay_stdio;

/// One step the fake agent plays during a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Agent text chunks, with a message id.
    Say {
        id: Option<String>,
        chunks: Vec<String>,
    },
    /// A `user_message_chunk` per chunk, all with this message id: a message
    /// typed in another client of the session (Remote Control).
    UserSay {
        id: String,
        chunks: Vec<String>,
    },
    Think {
        chunks: Vec<String>,
    },
    Plan {
        items: Vec<(String, PlanStatus)>,
    },
    /// A `tool_call` (an upsert when the id is known).
    Tool {
        id: String,
        kind: ToolKind,
        title: String,
        status: ToolStatus,
        locations: Vec<PathBuf>,
        /// The line of the first location (`030`).
        #[serde(default)]
        line: Option<u32>,
        command: Option<String>,
        output: Vec<String>,
        /// `(path, old text, new text)`.
        diff: Option<(PathBuf, Option<String>, String)>,
        /// `(type, prompt)`: sent as Claude Code sends its Agent tool.
        #[serde(default)]
        subagent: Option<(String, String)>,
        /// The Agent call that made this one, in Claude Code's `_meta`.
        #[serde(default)]
        parent: Option<String>,
    },
    /// A `tool_call_update`.
    Update {
        id: String,
        status: Option<ToolStatus>,
        output: Option<Vec<String>>,
    },
    /// A call that hands over the findings of a code review, as Claude Code
    /// sends it (`087`, contracts/wire.md).
    Findings {
        id: String,
        /// The entries of the list.
        list: serde_json::Value,
        /// Completed, or how else the call ends.
        status: ToolStatus,
        /// The Agent call that made this one.
        #[serde(default)]
        parent: Option<String>,
    },
    /// A permission request; after the answer, the steps of the branch for
    /// the chosen option's kind (`None`: cancelled).
    AskPermission {
        tool_call: String,
        title: String,
        kind: ToolKind,
        command: Option<String>,
        diff: Option<(PathBuf, Option<String>, String)>,
        options: Vec<(String, String, PermissionOptionKind)>,
        /// The input's `plan`: the call is then of kind `switch_mode`
        /// (`069`); blank is a mode request without a plan.
        #[serde(default)]
        plan: Option<String>,
        branches: Vec<(Option<PermissionOptionKind>, Vec<Step>)>,
    },
    /// An `elicitation/create` form scoped to the session and `tool_call`
    /// (what the Claude adapter sends for AskUserQuestion); `properties` is
    /// the schema's property map. The answer is logged as `question:<json>`.
    Ask {
        tool_call: String,
        message: String,
        properties: serde_json::Value,
    },
    /// An `elicitation/create` request as the JSON the schema defines,
    /// without its session (added when played): an MCP form or a link.
    Elicit(serde_json::Value),
    /// `elicitation/complete` for a link the user opened.
    CompleteLink(String),
    /// `fs/read_text_file`; the agent then says "read: <text>" or
    /// "read error: <message>".
    Read {
        path: PathBuf,
        line: Option<u32>,
        limit: Option<u32>,
    },
    /// `fs/write_text_file`; the agent then says "write ok" or
    /// "write error: <message>".
    Write {
        path: PathBuf,
        text: String,
    },
    /// An edit tool call that writes the disk itself, not through Coris.
    EditBehindBack {
        tool_call: String,
        path: PathBuf,
        text: String,
    },
    /// A `plan_update` of type `markdown` (`069`).
    PlanText {
        id: String,
        text: String,
    },
    /// The turn ends as cancelled, as Claude Code's does after "keep
    /// planning".
    EndCancelled,
    /// Waits until the turn is cancelled; the turn then ends Cancelled.
    WaitCancel,
    /// Waits until the turn is cancelled, then answers with an "aborted"
    /// error instead of a cancelled stop reason.
    AbortError,
    /// A `usage_update`: tokens in context, the window, and a cost in
    /// cents of USD.
    Usage {
        used: u64,
        size: u64,
        cost_cents: Option<u64>,
    },
    /// A `quota/status_update` with these pools.
    Quota(Vec<FakePool>),
    /// A `session_info_update` with this title.
    Title(String),
    /// An `available_commands_update` with these `(name, description,
    /// input hint)` commands.
    Commands(Vec<(String, String, Option<String>)>),
    /// A `compaction_update` with this id and status, and a summary sent as a
    /// chunk when not empty.
    Compact {
        id: String,
        summary: String,
        status: crate::conversation::CompactionStatus,
    },
    /// Sleeps before the turn's first update, so the prompt is not yet
    /// accepted (FR-001).
    AcceptLate(u64),
    /// The prompt is refused with this error message before any update.
    RefusePrompt(String),
    Stderr(String),
    /// A line that is not JSON.
    Garbage(String),
    /// The agent exits with this code (in process: closes its output).
    Exit(i32),
    Sleep(u64),
    /// A step played on another session id: a child session (`049`).
    On {
        session: String,
        step: Box<Step>,
    },
    /// A `session/update` whose `update` is this JSON, as the schema
    /// defines it (a `subagent_update`, a `session_message`).
    Notify(serde_json::Value),
    /// An extension notification: its method and params (`_claude/sdkMessage`).
    Ext(String, serde_json::Value),
    /// The adapter's sign-in of an MCP server (`052` R4): a URL elicitation
    /// "Authenticate with MCP server <server>"; once accepted, waits until
    /// [`Script::finish_sign_in`], marks the server connected and completes
    /// the link. A decline leaves the server needing sign-in.
    SignIn {
        server: String,
        url: String,
    },
    /// The session's background work, all of it (`073`): the tool calls whose
    /// command went on, those that are tasks themselves, and sub-agents by
    /// their session. Version 1 has
    /// no such report: there this and the two below send nothing.
    Background {
        commands: Vec<String>,
        calls: Vec<String>,
        agents: Vec<String>,
    },
    /// What a background command wrote: the whole of it, or more of it.
    TaskOutput {
        id: String,
        text: String,
        replace: bool,
    },
    /// A background command ended; Claude Code gives no code.
    TaskExit {
        id: String,
        code: Option<i32>,
    },
    /// The agent goes on by itself: these steps are a turn no prompt asked
    /// for. Version 1 does not say so: there only the steps show.
    SelfTurn(Vec<Step>),
    /// See [`Step::own_tool`].
    OwnTool {
        id: String,
        tool: String,
        arguments: serde_json::Value,
        gives_up: Option<Duration>,
    },
    /// Waits for [`Script::release`] with this name.
    WaitFor(String),
    /// These steps this many times.
    Repeat(usize, Vec<Step>),
}

impl Step {
    /// The background work of the session is these commands and no other.
    pub fn background(commands: &[&str]) -> Step {
        Step::Background {
            commands: commands.iter().map(|c| c.to_string()).collect(),
            calls: Vec::new(),
            agents: Vec::new(),
        }
    }

    /// The steps of a command the agent sends to the background: its call
    /// ends at once. A [`Step::Background`] has to list it.
    pub fn in_background(id: &str, command: &str) -> Step {
        Step::tool(id, ToolKind::Run, command, ToolStatus::Completed).command(command)
    }

    /// A background command's whole output.
    pub fn task_output(id: &str, text: &str) -> Step {
        Step::TaskOutput {
            id: id.into(),
            text: text.into(),
            replace: true,
        }
    }

    pub fn task_exit(id: &str, code: Option<i32>) -> Step {
        Step::TaskExit {
            id: id.into(),
            code,
        }
    }

    pub fn say(id: &str, chunks: &[&str]) -> Step {
        Step::Say {
            id: (!id.is_empty()).then(|| id.to_owned()),
            chunks: chunks.iter().map(|c| c.to_string()).collect(),
        }
    }

    pub fn user_say(id: &str, chunks: &[&str]) -> Step {
        Step::UserSay {
            id: id.to_owned(),
            chunks: chunks.iter().map(|c| c.to_string()).collect(),
        }
    }

    pub fn think(chunks: &[&str]) -> Step {
        Step::Think {
            chunks: chunks.iter().map(|c| c.to_string()).collect(),
        }
    }

    pub fn plan(items: &[(&str, PlanStatus)]) -> Step {
        Step::Plan {
            items: items.iter().map(|(t, s)| (t.to_string(), *s)).collect(),
        }
    }

    pub fn tool(id: &str, kind: ToolKind, title: &str, status: ToolStatus) -> Step {
        Step::Tool {
            id: id.into(),
            kind,
            title: title.into(),
            status,
            locations: Vec::new(),
            line: None,
            command: None,
            output: Vec::new(),
            diff: None,
            subagent: None,
            parent: None,
        }
    }

    /// A tool step that runs a sub-agent of `kind` with `prompt`.
    pub fn subagent(mut self, kind: &str, prompt: &str) -> Step {
        if let Step::Tool { subagent, .. } = &mut self {
            *subagent = Some((kind.to_owned(), prompt.to_owned()));
        }
        self
    }

    /// A tool step made by the sub-agent of call `id`.
    pub fn parent(mut self, id: &str) -> Step {
        if let Step::Tool { parent, .. } = &mut self {
            *parent = Some(id.to_owned());
        }
        self
    }

    /// A tool step's locations.
    pub fn locations(mut self, paths: Vec<PathBuf>) -> Step {
        if let Step::Tool { locations, .. } = &mut self {
            *locations = paths;
        }
        self
    }

    /// The 1-based line of a tool step's first location.
    pub fn line(mut self, n: u32) -> Step {
        if let Step::Tool { line, .. } = &mut self {
            *line = Some(n);
        }
        self
    }

    /// A tool step's text output.
    pub fn output(mut self, lines: &[&str]) -> Step {
        if let Step::Tool { output, .. } = &mut self {
            *output = lines.iter().map(|l| l.to_string()).collect();
        }
        self
    }

    /// A tool step's command.
    pub fn command(mut self, text: &str) -> Step {
        if let Step::Tool { command, .. } = &mut self {
            *command = Some(text.to_owned());
        }
        self
    }

    /// A tool step's diff.
    pub fn diff(mut self, path: PathBuf, old: Option<&str>, new: &str) -> Step {
        if let Step::Tool { diff, .. } = &mut self {
            *diff = Some((path, old.map(str::to_owned), new.to_owned()));
        }
        self
    }

    /// A code review's list, handed over whole.
    pub fn findings(id: &str, list: serde_json::Value) -> Step {
        Step::Findings {
            id: id.into(),
            list,
            status: ToolStatus::Completed,
            parent: None,
        }
    }

    pub fn update(id: &str, status: Option<ToolStatus>, output: Option<&[&str]>) -> Step {
        Step::Update {
            id: id.into(),
            status,
            output: output.map(|o| o.iter().map(|s| s.to_string()).collect()),
        }
    }

    /// A permission for a tool that is not a command, such as an MCP tool,
    /// titled `title`, with the options of [`Step::ask_command`].
    pub fn ask_titled(tool_call: &str, title: &str) -> Step {
        let mut step = Step::ask_command(tool_call, title);
        if let Step::AskPermission {
            title: t,
            kind,
            command,
            ..
        } = &mut step
        {
            *t = title.into();
            *kind = ToolKind::Other;
            *command = None;
        }
        step
    }

    /// A command permission with the usual three options: `allow`,
    /// `always` and `deny`.
    pub fn ask_command(tool_call: &str, command: &str) -> Step {
        Step::AskPermission {
            tool_call: tool_call.into(),
            title: format!("Run {command}"),
            kind: ToolKind::Run,
            command: Some(command.into()),
            diff: None,
            options: vec![
                (
                    "allow".into(),
                    "Allow once".into(),
                    PermissionOptionKind::AllowOnce,
                ),
                (
                    "always".into(),
                    format!("Always allow {command}"),
                    PermissionOptionKind::AllowAlways,
                ),
                (
                    "deny".into(),
                    "Deny".into(),
                    PermissionOptionKind::RejectOnce,
                ),
            ],
            plan: None,
            branches: Vec::new(),
        }
    }

    pub fn plan_text(id: &str, text: &str) -> Step {
        Step::PlanText {
            id: id.into(),
            text: text.into(),
        }
    }

    /// The request to leave the plan mode with `plan`, with `options` such as
    /// [`claude_plan_options`]. A blank plan: the shape of EnterPlanMode.
    pub fn ask_plan(tool_call: &str, plan: &str, options: &[PlanOption]) -> Step {
        Step::AskPermission {
            tool_call: tool_call.into(),
            title: "Approve Plan".into(),
            kind: ToolKind::Other,
            command: None,
            diff: None,
            options: options
                .iter()
                .map(|(id, label, kind)| (id.to_string(), label.to_string(), *kind))
                .collect(),
            plan: Some(plan.into()),
            branches: Vec::new(),
        }
    }

    /// An adapter-style form with one single-choice question per entry of
    /// `questions` (`header`, option labels), as `question_<n>` properties.
    pub fn ask(tool_call: &str, questions: &[(&str, &[&str])]) -> Step {
        let properties = questions
            .iter()
            .enumerate()
            .map(|(n, (header, options))| {
                let one_of: Vec<_> = options
                    .iter()
                    .map(|o| serde_json::json!({ "const": o, "title": o }))
                    .collect();
                (
                    format!("question_{n}"),
                    serde_json::json!({ "type": "string", "title": header, "oneOf": one_of }),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        Step::Ask {
            tool_call: tool_call.into(),
            message: "Please answer the following questions.".into(),
            properties: properties.into(),
        }
    }

    /// An MCP server's form (no tool call) over `properties` and the names
    /// of the required ones.
    pub fn form(properties: serde_json::Value, required: &[&str]) -> Step {
        Step::Elicit(serde_json::json!({
            "mode": "form",
            "message": "The server needs some details.",
            "requestedSchema": { "type": "object", "properties": properties, "required": required },
        }))
    }

    /// A link the user has to open, completed later by `complete_link`.
    pub fn link(url: &str, id: &str) -> Step {
        Step::Elicit(serde_json::json!({
            "mode": "url", "message": "Sign in", "elicitationId": id, "url": url,
        }))
    }

    pub fn complete_link(id: &str) -> Step {
        Step::CompleteLink(id.into())
    }

    /// This step, played on child session `session`.
    pub fn on(self, session: &str) -> Step {
        Step::On {
            session: session.to_owned(),
            step: Box::new(self),
        }
    }

    /// A `subagent_update` for child `id`: its title and type, whether it
    /// can be stopped, and its state as the schema writes it
    /// (`{"state": "running"}`).
    pub fn child(id: &str, title: &str, kind: &str, state: serde_json::Value) -> Step {
        Step::Notify(serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": id,
            "title": title,
            "description": kind,
            "capabilities": { "cancel": {} },
            "state": state,
        }))
    }

    /// A `prompt_suggestions_update` with one text suggestion per item; none
    /// withdraws (`059`).
    pub fn suggest(texts: &[&str]) -> Step {
        let suggestions: Vec<_> = texts
            .iter()
            .map(|t| serde_json::json!({ "prompt": [{ "type": "text", "text": t }] }))
            .collect();
        Step::Notify(serde_json::json!({
            "sessionUpdate": "prompt_suggestions_update",
            "suggestions": suggestions,
        }))
    }

    /// A `session_message` from `sender` to `recipient`.
    pub fn message(sender: &str, recipient: &str, text: &str) -> Step {
        Step::Notify(serde_json::json!({
            "sessionUpdate": "session_message",
            "messageId": format!("{sender}>{recipient}"),
            "senderSessionId": sender,
            "recipientSessionId": recipient,
            "content": [{ "type": "text", "text": text }],
        }))
    }

    /// The steps of a call of an MCP server's tool, as Claude Code sends
    /// them (`088` R1): its name, its input, then what it returned: `text`
    /// and a picture in base64 ([`png`]).
    pub fn mcp_call(
        id: &str,
        name: &str,
        input: serde_json::Value,
        status: ToolStatus,
        text: &str,
        picture: Option<String>,
    ) -> Vec<Step> {
        let status = match status {
            ToolStatus::Failed => "failed",
            _ => "completed",
        };
        let mut content = vec![serde_json::json!({ "type": "content",
            "content": { "type": "text", "text": text } })];
        content.extend(picture.map(|data| {
            serde_json::json!({ "type": "content",
                "content": { "type": "image", "mimeType": "image/png", "data": data } })
        }));
        vec![
            Step::Notify(
                serde_json::json!({ "sessionUpdate": "tool_call", "toolCallId": id,
                "name": name, "title": name, "kind": "other", "status": "pending",
                "rawInput": {} }),
            ),
            Step::Notify(serde_json::json!({ "sessionUpdate": "tool_call_update",
                "toolCallId": id, "status": "in_progress", "rawInput": input })),
            Step::Notify(serde_json::json!({ "sessionUpdate": "tool_call_update",
                "toolCallId": id, "status": status, "content": content })),
        ]
    }

    /// A call of one of Coris's own tools (`089`), with the reports Claude
    /// Code sends around it. The answer is recorded as
    /// `told:<tool>:<ok or error>:<text>`. After `gives_up` the agent does
    /// not wait any longer.
    pub fn own_tool(
        id: &str,
        tool: &str,
        arguments: serde_json::Value,
        gives_up: Option<Duration>,
    ) -> Vec<Step> {
        let name = format!("mcp__{}__{tool}", crate::between::SERVER);
        let mut steps = Step::mcp_call(
            id,
            &name,
            arguments.clone(),
            ToolStatus::Completed,
            "told",
            None,
        );
        let call = Step::OwnTool {
            id: id.into(),
            tool: tool.into(),
            arguments,
            gives_up,
        };
        steps.insert(2, call);
        steps
    }

    /// Adds the steps played after an answer of `kind` (`None`: cancelled).
    pub fn then_on(mut self, kind: Option<PermissionOptionKind>, steps: Vec<Step>) -> Step {
        if let Step::AskPermission { branches, .. } = &mut self {
            branches.push((kind, steps));
        }
        self
    }
}

/// A PNG of one color, in base64.
pub fn png(w: u32, h: u32) -> String {
    use base64::Engine as _;
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        w,
        h,
        image::Rgb([240, 240, 235]),
    ))
    .write_to(&mut out, image::ImageFormat::Png)
    .expect("a PNG");
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

/// An option's id, label and kind.
pub type PlanOption = (&'static str, &'static str, PermissionOptionKind);

/// Claude Code's choices for a plan (adapter 0.119.0), auto first as some of
/// its versions send them.
pub fn claude_plan_options() -> Vec<PlanOption> {
    use PermissionOptionKind::{AllowAlways, AllowOnce, RejectOnce};
    vec![
        ("exit-plan-auto", "Yes, and use auto mode", AllowAlways),
        (
            "exit-plan-bypass",
            "Yes, and bypass permissions",
            AllowAlways,
        ),
        (
            "exit-plan-default",
            "Yes, manually approve edits",
            AllowOnce,
        ),
        ("reject", "No, keep planning", RejectOnce),
    ]
}

/// Codex's (adapter 2.14.1).
pub fn codex_plan_options() -> Vec<PlanOption> {
    use PermissionOptionKind::{AllowOnce, RejectOnce};
    vec![
        ("implement_plan", "Yes, implement this plan", AllowOnce),
        (
            "revise_plan",
            "No, and tell Codex what to do differently",
            RejectOnce,
        ),
    ]
}

/// What the fake agent does when asked to stop a background task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopTask {
    /// Takes the request, then reports the end.
    #[default]
    Ends,
    Refuses,
    /// Takes the request and reports nothing.
    Silent,
    /// Never answers.
    NoAnswer,
}

/// What the fake agent plays.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Script {
    /// Steps per prompt text; `*` matches any prompt.
    pub prompts: Vec<(String, Vec<Step>)>,
    /// Offers `session/load`; replays `replay` on load.
    pub load: bool,
    pub replay: Vec<Step>,
    /// Offers `session/resume`.
    pub resume: bool,
    /// `session/load` fails.
    pub load_fails: bool,
    /// The protocol version `initialize` answers with.
    pub protocol_version: Option<u16>,
    /// Played in process, the agent is asked for version 2, as a built-in.
    #[serde(default)]
    pub v2: bool,
    /// The agent answers version 1 to a client that asks for 2.
    #[serde(default)]
    pub only_v1: bool,
    /// Recorded as `task/stop:<session>:<task>`.
    #[serde(default)]
    pub stop_task: StopTask,
    /// `session/new` answers `auth_required` until `authenticate` succeeds.
    pub login: bool,
    /// Steps played before answering `session/new` (updates for a session
    /// id the client does not know yet).
    pub before_new: Vec<Step>,
    /// Steps played, once, on the first prompt's session after its response,
    /// as a turn the client did not ask for (Remote Control, 040 R3).
    #[serde(default)]
    pub after_prompt: Vec<Step>,
    /// `(id, name)` modes, the first current.
    pub modes: Vec<(String, String)>,
    /// Model choices `(value, name)`, the first current.
    pub models: Vec<(String, String)>,
    /// Thought-level choices `(value, name)` offered as `effort`, the first
    /// current.
    #[serde(default)]
    pub efforts: Vec<(String, String)>,
    /// These models have no `effort` (`085`).
    #[serde(default)]
    pub plain_models: Vec<String>,
    /// The options after the model and the effort.
    #[serde(default)]
    pub options: Vec<FakeOption>,
    /// Refuses these choices, as `<option>=<value>`.
    #[serde(default)]
    pub refuse_config: Vec<String>,
    /// Never answers a choice.
    #[serde(default)]
    pub silent_config: bool,
    /// A session opened again is back at the first values, as Claude Code
    /// does for one without a prompt.
    #[serde(default)]
    pub resume_forgets_config: bool,
    /// Exits when no turn ran for this long, like an idle agent (`--idle-secs`).
    pub idle_secs: Option<u64>,
    /// Offers `session/list` with these `(id, cwd, title, updated_at)`
    /// sessions; `session/list` with a cwd returns those in it.
    #[serde(default)]
    pub listed: Vec<(String, PathBuf, String, String)>,
    /// The session's `(input, output)` tokens in each prompt response.
    #[serde(default)]
    pub turn_usage: Option<(u64, u64)>,
    /// Offers `quota` and answers `quota/status` with these pools.
    #[serde(default)]
    pub quota: Option<Vec<FakePool>>,
    /// Reports these accounts (`085`), none while nobody is logged in.
    #[serde(default)]
    pub accounts: Option<Vec<FakeAccount>>,
    /// The state it reports in place of what `accounts` says.
    #[serde(default)]
    pub auth_state: Option<String>,
    /// Its ways to log in, as `(id, name, runs in a terminal)`; without any,
    /// `login` offers one of its own.
    #[serde(default)]
    pub logins: Vec<(String, String, bool)>,
    /// Offers to log out (`085`).
    #[serde(default)]
    pub logout: Option<FakeLogout>,
    /// Prompt capabilities: images and embedded context.
    #[serde(default)]
    pub image: bool,
    #[serde(default)]
    pub embedded: bool,
    /// Offers `session/fork` and `session/close`.
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub close: bool,
    /// Offers `session/delete`.
    #[serde(default)]
    pub delete: bool,
    /// Offers more folders than one, and records those of every open
    /// request as `folders:<request>:<paths>` (`085`).
    #[serde(default)]
    pub folders: bool,
    /// Folder names with which it opens no session.
    #[serde(default)]
    pub refuse_folders: Vec<String>,
    /// Offers the `_session/steering` extension.
    #[serde(default)]
    pub steering: bool,
    /// Echoes each prompt as a `user_message_chunk` with a message id.
    #[serde(default)]
    pub echo_ids: bool,
    /// Announces a `before:<id>` cursor for each echoed user message and an
    /// `after:<id>` cursor for each agent message with an id; they carry
    /// `fork` when `fork` is set.
    #[serde(default)]
    pub cursors: bool,
    /// Its cursors also carry `rewind`, and it answers `session/rewind` by
    /// reporting `session_rewound` first (`064`).
    #[serde(default)]
    pub rewind: bool,
    /// Announces MCP over HTTP and over SSE in `mcpCapabilities`.
    #[serde(default)]
    pub mcp_http: bool,
    #[serde(default)]
    pub mcp_sse: bool,
    /// MCP servers of the client's own, over this connection (`089`).
    pub mcp_acp: bool,
    /// The servers Claude Code reports for a session (`052`): the fake then
    /// answers `/mcp`, `/mcp reconnect|enable|disable` like the adapter does.
    #[serde(default)]
    pub mcp_live: Vec<FakeMcp>,
    #[serde(skip)]
    log: Arc<Mutex<Vec<String>>>,
    #[serde(skip)]
    live: Arc<Mutex<LiveState>>,
}

/// An account the fake agent reports (`085`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FakeAccount {
    pub label: String,
    pub description: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
    pub organization: Option<String>,
    pub active: Option<bool>,
}

/// What logging out does to the fake agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FakeLogout {
    /// It works, and these accounts are left.
    Leaves(Vec<FakeAccount>),
    Fails(String),
}

/// An option the fake agent offers (`085`); without values it is a switch,
/// off at first, else the first value is current.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FakeOption {
    pub id: String,
    pub name: String,
    /// As in the protocol, such as `speed` or `model_config`.
    pub category: String,
    pub description: Option<String>,
    pub values: Vec<(String, String)>,
}

impl FakeOption {
    pub fn new(id: &str, name: &str, category: &str) -> Self {
        FakeOption {
            id: id.into(),
            name: name.into(),
            category: category.into(),
            ..FakeOption::default()
        }
    }

    pub fn values(mut self, values: &[&str]) -> Self {
        self.values = values
            .iter()
            .map(|v| (v.to_lowercase(), v.to_string()))
            .collect();
        self
    }

    pub fn about(mut self, description: &str) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// One MCP server of the fake Claude Code (`052`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FakeMcp {
    pub name: String,
    /// `connected`, `failed`, `needs-auth`, `pending` or `disabled`.
    pub status: String,
    /// `project`, `user`, `local`, `claudeai`…
    pub source: String,
    pub tools: Vec<String>,
    pub error: Option<String>,
    /// The page a sign-in opens, for a server that needs it.
    pub auth_url: Option<String>,
}

impl FakeMcp {
    pub fn new(name: &str, status: &str, source: &str) -> Self {
        FakeMcp {
            name: name.into(),
            status: status.into(),
            source: source.into(),
            ..FakeMcp::default()
        }
    }

    pub fn tools(mut self, tools: &[&str]) -> Self {
        self.tools = tools.iter().map(|t| t.to_string()).collect();
        self
    }

    pub fn error(mut self, error: &str) -> Self {
        self.error = Some(error.into());
        self
    }

    pub fn auth_url(mut self, url: &str) -> Self {
        self.auth_url = Some(url.into());
        self
    }
}

/// What the fake Claude Code holds while it runs: its servers, whether a
/// session asked for `system/init` messages, and the sign-ins the test let
/// finish.
#[derive(Debug, Default)]
struct LiveState {
    servers: Vec<FakeMcp>,
    /// The id of Coris's own server in each session (`089`).
    own: HashMap<String, String>,
    emit_init: bool,
    finished: Vec<String>,
    released: Vec<String>,
    /// Steps played after the current turn's response.
    after_turn: Vec<Step>,
}

/// A quota pool the fake reports: its label and its meters `(label,
/// percent used, seconds to the reset)`.
pub type FakePool = (String, Vec<(String, u32, Option<u64>)>);

fn acp_pools(pools: &[FakePool]) -> Vec<AcpPool> {
    let now = crate::now_millis();
    pools
        .iter()
        .enumerate()
        .map(|(i, (label, meters))| {
            let meters = meters
                .iter()
                .enumerate()
                .map(|(j, (label, used, resets_in))| {
                    AcpMeter::new(format!("m{j}"))
                        .label(label.clone())
                        .used_percent(f64::from(*used))
                        .resets_at(resets_in.map(|s| rfc3339(now + s * 1000)))
                })
                .collect();
            AcpPool::new(format!("p{i}"), meters).label(label.clone())
        })
        .collect()
}

/// Unix milliseconds as an RFC 3339 UTC time, to the second.
fn rfc3339(millis: u64) -> String {
    let secs = millis / 1000;
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

fn own_id(servers: &[McpServer]) -> Option<String> {
    servers.iter().find_map(|s| match s {
        McpServer::Acp(own) => Some(own.server_id.0.to_string()),
        _ => None,
    })
}

impl Script {
    pub fn new() -> Self {
        Script::default()
    }

    pub fn on_prompt(mut self, text: &str, steps: Vec<Step>) -> Self {
        self.prompts.push((text.to_owned(), steps));
        self
    }

    /// A local command of the agent (`/context`): it answers with text and
    /// ends the turn, with no echo of the user's message.
    pub fn local_command(self, name: &str, answer: &str) -> Self {
        self.on_prompt(&format!("/{name}"), vec![Step::say("local", &[answer])])
    }

    /// Plays these steps on the session after the first prompt's response.
    pub fn after_prompt(mut self, steps: Vec<Step>) -> Self {
        self.after_prompt = steps;
        self
    }

    pub fn supports_load(mut self, load: bool, replay: Vec<Step>) -> Self {
        self.load = load;
        self.replay = replay;
        self
    }

    /// What a prompt may hold, and whether the agent steers, forks and
    /// closes sessions (`image, embedded, fork, close, steering`).
    pub fn caps(
        mut self,
        image: bool,
        embedded: bool,
        fork: bool,
        close: bool,
        steering: bool,
    ) -> Self {
        (
            self.image,
            self.embedded,
            self.fork,
            self.close,
            self.steering,
        ) = (image, embedded, fork, close, steering);
        self
    }

    /// Echoes user messages with ids, and announces cursors when `cursors`.
    pub fn echo_ids(mut self, cursors: bool) -> Self {
        self.echo_ids = true;
        self.cursors = cursors;
        self
    }

    /// The calls the fake received, such as `session/prompt:<text>`, for
    /// checks like FR-018.
    pub fn calls(&self) -> Vec<String> {
        self.log.lock().expect("script log").clone()
    }

    fn record(&self, call: String) {
        self.log.lock().expect("script log").push(call);
    }

    fn own_server(&self, session: &str, id: Option<String>) {
        let mut live = self.live.lock().expect("live state");
        match id {
            Some(id) => live.own.insert(session.to_owned(), id),
            None => live.own.remove(session),
        };
    }

    /// The agent's session `session` calls with this id from now on.
    #[cfg(test)]
    pub(crate) fn give_own(&self, session: &str, id: &str) {
        self.own_server(session, Some(id.to_owned()));
    }

    /// The id of Coris's own server in the agent's session `session`.
    pub fn own_id(&self, session: &str) -> Option<String> {
        let live = self.live.lock().expect("live state");
        live.own.get(session).cloned()
    }

    /// Records the MCP servers and `_meta` a session request carried, as
    /// `mcp:<method>:{"servers":…,"meta":…}`.
    fn record_mcp(
        &self,
        method: &str,
        servers: &[McpServer],
        meta: Option<&serde_json::Map<String, serde_json::Value>>,
    ) {
        let json = serde_json::json!({ "servers": servers, "meta": meta });
        self.record(format!("mcp:{method}:{json}"));
        let asked = meta
            .and_then(|m| m.get("claudeCode"))
            .and_then(|c| c.get("emitRawSDKMessages"))
            .is_some_and(|e| !e.is_null() && *e != serde_json::json!(false));
        if asked {
            self.live.lock().expect("live state").emit_init = true;
        }
    }

    /// The folders of an open request; an error when the script refuses one.
    fn take_folders(
        &self,
        method: &str,
        folders: &[PathBuf],
    ) -> Result<(), agent_client_protocol::Error> {
        if self.folders {
            let paths: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
            self.record(format!("folders:{method}:{}", paths.join(",")));
        }
        match folders
            .iter()
            .find(|f| self.refuse_folders.contains(&crate::folders::name(f)))
        {
            Some(_) => Err(agent_client_protocol::Error::internal_error().data("no such folder")),
            None => Ok(()),
        }
    }

    /// Claude Code's MCP servers for the session (`052`).
    pub fn mcp_live(mut self, servers: Vec<FakeMcp>) -> Self {
        self.mcp_live = servers;
        self
    }

    /// The user finished signing in `server` in the browser: its pending
    /// [`Step::SignIn`] completes.
    pub fn finish_sign_in(&self, server: &str) {
        self.live
            .lock()
            .expect("live state")
            .finished
            .push(server.to_owned());
    }

    /// Lets a [`Step::WaitFor`] of this name go on.
    pub fn release(&self, name: &str) {
        let mut live = self.live.lock().expect("live state");
        live.released.push(name.to_owned());
    }

    /// The fake's server `name` as it is now.
    pub fn mcp_status(&self, name: &str) -> Option<FakeMcp> {
        let live = self.live.lock().expect("live state");
        live.servers.iter().find(|s| s.name == name).cloned()
    }

    fn steps(&self, prompt: &str) -> Vec<Step> {
        self.prompts
            .iter()
            .find(|(p, _)| p == prompt)
            .or_else(|| self.prompts.iter().find(|(p, _)| p == "*"))
            .map(|(_, s)| s.clone())
            .unwrap_or_default()
    }

    pub fn to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(
            path,
            serde_json::to_string_pretty(self).map_err(std::io::Error::other)?,
        )
    }

    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(&text).map_err(std::io::Error::other)
    }

    /// The `demo` script of quickstart §2: streamed text, a thought, a plan,
    /// a read, an edit asking permission with a diff, a command asking
    /// permission, an edit written behind Coris's back, and a wait.
    pub fn demo(dir: &std::path::Path) -> Self {
        let readme = dir.join("README.md");
        let notes = dir.join("NOTES.md");
        let edit = (
            readme.clone(),
            Some("# Project\n".to_owned()),
            "# Project\n\nEdited by the fake agent.\n".to_owned(),
        );
        let mut script = Script::new()
            .on_prompt(
                "wait",
                vec![Step::say("w", &["Waiting… "]), Step::WaitCancel],
            )
            .on_prompt(
                "*",
                vec![
                    Step::think(&["Looking at the ", "project first."]),
                    Step::plan(&[
                        ("Read the README", PlanStatus::InProgress),
                        ("Edit it", PlanStatus::Pending),
                    ]),
                    Step::say("m1", &["Hello! ", "I will read ", "the README."]),
                    Step::tool("t1", ToolKind::Read, "Read README.md", ToolStatus::Running)
                        .locations(vec![readme.clone()]),
                    Step::Read {
                        path: readme.clone(),
                        line: None,
                        limit: None,
                    },
                    Step::update("t1", Some(ToolStatus::Completed), None),
                    Step::plan(&[
                        ("Read the README", PlanStatus::Done),
                        ("Edit it", PlanStatus::InProgress),
                    ]),
                    Step::AskPermission {
                        tool_call: "t2".into(),
                        title: "Edit README.md".into(),
                        kind: ToolKind::Edit,
                        command: None,
                        diff: Some(edit.clone()),
                        options: vec![
                            (
                                "accept".into(),
                                "Accept".into(),
                                PermissionOptionKind::AllowOnce,
                            ),
                            (
                                "reject".into(),
                                "Reject".into(),
                                PermissionOptionKind::RejectOnce,
                            ),
                        ],
                        plan: None,
                        branches: vec![(
                            Some(PermissionOptionKind::AllowOnce),
                            vec![Step::Write {
                                path: readme.clone(),
                                text: edit.2.clone(),
                            }],
                        )],
                    },
                    Step::update("t2", Some(ToolStatus::Completed), None),
                    Step::ask_command("t3", "ls").then_on(
                        Some(PermissionOptionKind::AllowOnce),
                        vec![
                            Step::tool("t3", ToolKind::Run, "ls", ToolStatus::Completed)
                                .output(&["README.md"])
                                .command("ls"),
                        ],
                    ),
                    Step::EditBehindBack {
                        tool_call: "t4".into(),
                        path: notes,
                        text: "Notes written by the agent itself.\n".into(),
                    },
                    Step::plan(&[
                        ("Read the README", PlanStatus::Done),
                        ("Edit it", PlanStatus::Done),
                    ]),
                    Step::say("m2", &["Done."]),
                ],
            );
        // Modes, models and efforts like Claude Code's, for the composer's
        // menus.
        script.modes = [
            ("default", "Ask"),
            ("acceptEdits", "Accept edits"),
            ("plan", "Plan"),
            ("auto", "Auto"),
        ]
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .to_vec();
        script.models = [("default", "Default"), ("big", "Big"), ("small", "Small")]
            .map(|(v, n)| (v.to_owned(), n.to_owned()))
            .to_vec();
        script.efforts = [("low", "Low"), ("medium", "Medium"), ("high", "High")]
            .map(|(v, n)| (v.to_owned(), n.to_owned()))
            .to_vec();
        script.options = vec![
            FakeOption::new("ultra", "Ultracode", "model_config")
                .about("Dynamic workflows on every task"),
            FakeOption::new("fast", "Fast mode", "speed")
                .about("Faster responses on supported models"),
            FakeOption::new("tier", "Speed", "speed").values(&["Standard", "Fast", "Ultrafast"]),
        ];
        script.accounts = Some(vec![FakeAccount {
            label: "Claude Max".into(),
            email: Some("dev@example-pay.com".into()),
            organization: Some("example-pay".into()),
            ..FakeAccount::default()
        }]);
        script.logins = vec![
            ("subscription".into(), "Claude Subscription".into(), true),
            ("console".into(), "Anthropic Console".into(), true),
        ];
        script.logout = Some(FakeLogout::Leaves(Vec::new()));
        script.folders = true;
        script.quota = Some(vec![
            (
                "Plan usage".into(),
                vec![
                    ("5-hour limit".into(), 38, Some(8_040)),
                    ("Weekly limit".into(), 61, Some(388_800)),
                ],
            ),
            (
                "Big weekly".into(),
                vec![("Weekly limit".into(), 82, Some(388_800))],
            ),
        ]);
        script
    }
}

/// The fake's ends of its line channels, and how it exits.
struct Wire {
    incoming: mpsc::UnboundedReceiver<String>,
    outgoing: Arc<Mutex<Option<mpsc::UnboundedSender<std::io::Result<String>>>>>,
    exit: Arc<dyn Fn(i32) + Send + Sync>,
    stderr: Arc<dyn Fn(&str) + Send + Sync>,
}

/// Runs the fake in this process; returns the client's pipes.
pub(crate) fn serve_in_process(script: Script, log: TrafficLog) -> Pipes {
    let (client_out, fake_in) = mpsc::unbounded::<String>();
    let (fake_out, client_in) = mpsc::unbounded::<std::io::Result<String>>();
    let outgoing = Arc::new(Mutex::new(Some(fake_out)));
    let closer = outgoing.clone();
    let err_log = log.clone();
    // The client's lines pass through the log on the way in and out.
    let (logged_out, mut to_fake) = mpsc::unbounded::<String>();
    let (logged_in_tx, logged_in) = mpsc::unbounded::<std::io::Result<String>>();
    let (fake_in_tx, fake_in_rx) = (client_out, fake_in);
    let in_log = log.clone();
    std::thread::Builder::new()
        .name("coris-fake-wire".into())
        .spawn(move || {
            futures::executor::block_on(async move {
                let mut client_in = client_in;
                loop {
                    futures::select! {
                        line = to_fake.next() => match line {
                            Some(line) => {
                                in_log.push("→", &line);
                                let _ = fake_in_tx.unbounded_send(line);
                            }
                            None => break,
                        },
                        line = client_in.next() => match line {
                            Some(line) => {
                                if let Ok(l) = &line {
                                    in_log.push("←", l);
                                }
                                let _ = logged_in_tx.unbounded_send(line);
                            }
                            None => break,
                        },
                    }
                }
            });
        })
        .expect("spawn the fake wire");
    serve(
        script,
        Wire {
            incoming: fake_in_rx,
            outgoing,
            exit: Arc::new(move |_| {
                closer.lock().expect("wire lock").take();
            }),
            stderr: Arc::new(move |line| err_log.push("!", line)),
        },
    );
    Pipes {
        outgoing: logged_out,
        incoming: logged_in,
    }
}

/// Runs the fake over this process's stdin and stdout (`coris-fake-agent`).
pub fn serve_stdio(script: Script) {
    let (tx, incoming) = mpsc::unbounded::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead as _;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.unbounded_send(line).is_err() {
                break;
            }
        }
    });
    let (out, mut lines) = mpsc::unbounded::<std::io::Result<String>>();
    let writer = std::thread::spawn(move || {
        use std::io::Write as _;
        futures::executor::block_on(async move {
            let mut stdout = std::io::stdout();
            while let Some(Ok(line)) = lines.next().await {
                if writeln!(stdout, "{line}")
                    .and_then(|()| stdout.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
    });
    let done = serve(
        script,
        Wire {
            incoming,
            outgoing: Arc::new(Mutex::new(Some(out))),
            exit: Arc::new(|code| std::process::exit(code)),
            stderr: Arc::new(|line| eprintln!("{line}")),
        },
    );
    let _ = done.join();
    let _ = writer.join();
}

/// One session's cancel signal.
#[derive(Default)]
struct CancelSignal {
    cancelled: bool,
    waiters: Vec<oneshot::Sender<()>>,
}

#[derive(Clone)]
struct Fake {
    script: Script,
    cancels: Arc<Mutex<HashMap<String, CancelSignal>>>,
    /// Config values the client chose, by option id.
    chosen: Arc<Mutex<HashMap<String, String>>>,
    authenticated: Arc<Mutex<bool>>,
    /// The accounts left by a logout, until the next login.
    left: Arc<Mutex<Option<Vec<FakeAccount>>>>,
    next_session: Arc<AtomicU64>,
    next_message: Arc<AtomicU64>,
    /// Unix millis of the last turn's end, for the idle exit.
    last_turn: Arc<AtomicU64>,
    turns: Arc<AtomicU64>,
    /// `after_prompt` was played.
    after_played: Arc<std::sync::atomic::AtomicBool>,
    wire: WireHandles,
}

impl Fake {
    fn login_methods(&self) -> Vec<AuthMethod> {
        let own = self
            .script
            .login
            .then(|| AuthMethod::Agent(AuthMethodAgent::new("fake-login", "Log in to Fake")));
        let logins = self.script.logins.iter().map(|(id, name, terminal)| {
            let (id, name) = (id.clone(), name.clone());
            match terminal {
                true => AuthMethod::Terminal(
                    AuthMethodTerminal::new(id, name).args(vec!["login".to_owned()]),
                ),
                false => AuthMethod::Agent(AuthMethodAgent::new(id, name)),
            }
        });
        match self.script.logins.is_empty() {
            true => own.into_iter().collect(),
            false => logins.collect(),
        }
    }

    fn auth_status(&self) -> (AuthState, Vec<AuthAccount>) {
        let left = self.left.lock().expect("auth lock").clone();
        let out = self.script.login && !*self.authenticated.lock().expect("auth lock");
        let accounts = match (left, out) {
            (Some(left), _) => left,
            (None, true) => Vec::new(),
            (None, false) => self.script.accounts.clone().unwrap_or_default(),
        };
        let state = match &self.script.auth_state {
            Some(state) => AuthState::Other(state.clone()),
            None if accounts.is_empty() => AuthState::Unauthenticated,
            None => AuthState::Authenticated,
        };
        let accounts = accounts
            .into_iter()
            .map(|a| {
                AuthAccount::new(a.label)
                    .description(a.description)
                    .name(a.name)
                    .email(a.email)
                    .organization(a.organization)
                    .active(a.active)
            })
            .collect();
        (state, accounts)
    }
}

#[derive(Clone)]
struct WireHandles {
    outgoing: Arc<Mutex<Option<mpsc::UnboundedSender<std::io::Result<String>>>>>,
    exit: Arc<dyn Fn(i32) + Send + Sync>,
    stderr: Arc<dyn Fn(&str) + Send + Sync>,
}

fn serve(script: Script, wire: Wire) -> std::thread::JoinHandle<()> {
    let Wire {
        incoming,
        outgoing,
        exit,
        stderr,
    } = wire;
    script.live.lock().expect("live state").servers = script.mcp_live.clone();
    let fake = Fake {
        script,
        cancels: Arc::default(),
        chosen: Arc::default(),
        authenticated: Arc::default(),
        left: Arc::default(),
        next_session: Arc::default(),
        next_message: Arc::default(),
        last_turn: Arc::new(AtomicU64::new(crate::now_millis())),
        after_played: Arc::default(),
        turns: Arc::default(),
        wire: WireHandles {
            outgoing: outgoing.clone(),
            exit,
            stderr,
        },
    };
    let sink_side = outgoing;
    let translate = Arc::new(Mutex::new(wire_v2::WireV2::default()));
    let to_client = translate.clone();
    let sink = futures::sink::unfold((), move |(), line: String| {
        let lines = to_client.lock().expect("translation lock").agent_line(line);
        let sink_side = sink_side.clone();
        async move {
            let guard = sink_side.lock().expect("wire lock");
            let gone = || std::io::Error::from(std::io::ErrorKind::BrokenPipe);
            let tx = guard.as_ref().ok_or_else(gone)?;
            for line in lines {
                tx.unbounded_send(Ok(line)).map_err(|_| gone())?;
            }
            Ok(())
        }
    });
    let script = fake.script.clone();
    let stopped = fake.wire.outgoing.clone();
    let incoming = incoming.filter_map(move |line| {
        let mut translate = translate.lock().expect("translation lock");
        // Version 1 has no such request: it is answered here.
        let line = match translate.stop_task(&line, script.stop_task) {
            Some((asked, answer)) => {
                script.record(asked);
                if let Some(tx) = stopped.lock().expect("wire lock").as_ref() {
                    for line in answer {
                        let _ = tx.unbounded_send(Ok(line));
                    }
                }
                None
            }
            None => Some(Ok(translate.client_line(line, script.only_v1))),
        };
        futures::future::ready(line)
    });
    let transport = Lines::new(Box::pin(sink), incoming);
    if let Some(secs) = fake.script.idle_secs {
        let f = fake.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let idle = crate::now_millis().saturating_sub(f.last_turn.load(Ordering::Relaxed));
                if f.turns.load(Ordering::Relaxed) == 0 && idle >= secs * 1000 {
                    (f.wire.exit)(0);
                    return;
                }
            }
        });
    }
    std::thread::Builder::new()
        .name("coris-fake-agent".into())
        .spawn(move || {
            let _ = futures::executor::block_on(run_fake(fake, transport));
        })
        .expect("spawn the fake agent")
}

async fn run_fake(
    fake: Fake,
    transport: impl agent_client_protocol::ConnectTo<agent_client_protocol::Agent> + 'static,
) -> Result<(), agent_client_protocol::Error> {
    let fq = fake.clone();
    let notes = fake.script.clone();
    let (f11, f12, f13) = (fake.clone(), fake.clone(), fake.clone());
    let (f14, f15, f16, f17) = (fake.clone(), fake.clone(), fake.clone(), fake.clone());
    let (f1, f2, f3, f4, f5, f6, f7, f8, f9, f10) = (
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake.clone(),
        fake,
    );
    agent_client_protocol::Agent
        .v1()
        .name("coris-fake-agent")
        .on_receive_request(
            async move |r: InitializeRequest, responder, _cx| {
                f1.script.record("initialize".into());
                let declared = r
                    .client_capabilities
                    .session
                    .as_ref()
                    .is_some_and(|s| s.prompt_suggestions.is_some());
                if declared {
                    f1.script.record("init:promptSuggestions".into());
                }
                let rewind = r
                    .client_capabilities
                    .session
                    .as_ref()
                    .is_some_and(|s| s.rewind.is_some() && s.cursors.is_some());
                if rewind {
                    f1.script.record("init:rewind".into());
                }
                if r.client_capabilities.plan.is_some() {
                    f1.script.record("init:plan".into());
                }
                if let Some(version) = f1.script.protocol_version.filter(|v| *v != 1) {
                    // Past the SDK, which speaks v1 only: a raw answer.
                    let id = serde_json::to_value(responder.id()).unwrap_or_default();
                    let line = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": version, "agentCapabilities": {}, "authMethods": [] }
                    });
                    if let Some(tx) = f1.wire.outgoing.lock().expect("wire lock").as_ref() {
                        let _ = tx.unbounded_send(Ok(line.to_string()));
                    }
                    drop(responder);
                    return Ok(());
                }
                let version = ProtocolVersion::V1;
                let mut session = SessionCapabilities::new();
                if f1.script.resume {
                    session = session.resume(SessionResumeCapabilities::new());
                }
                if !f1.script.listed.is_empty() {
                    session = session.list(SessionListCapabilities::new());
                }
                if f1.script.fork {
                    session = session.fork(SessionForkCapabilities::new());
                }
                if f1.script.close {
                    session = session.close(SessionCloseCapabilities::new());
                }
                if f1.script.delete {
                    session = session.delete(SessionDeleteCapabilities::new());
                }
                if f1.script.folders {
                    session = session
                        .additional_directories(SessionAdditionalDirectoriesCapabilities::new());
                }
                let mut capabilities = AgentCapabilities::new()
                    .load_session(f1.script.load)
                    .prompt_capabilities(
                        PromptCapabilities::new()
                            .image(f1.script.image)
                            .embedded_context(f1.script.embedded),
                    )
                    .session_capabilities(session)
                    .mcp_capabilities(
                        McpCapabilities::new()
                            .http(f1.script.mcp_http)
                            .sse(f1.script.mcp_sse)
                            .acp(f1.script.mcp_acp),
                    );
                let mut auth = AgentAuthCapabilities::new();
                if f1.script.accounts.is_some() {
                    auth = auth.status(AuthStatusCapabilities::new());
                }
                if f1.script.logout.is_some() {
                    auth = auth.logout(LogoutCapabilities::new());
                }
                capabilities = capabilities.auth(auth);
                if f1.script.quota.is_some() {
                    capabilities = capabilities.quota(QuotaCapabilities::new());
                }
                let mut response = InitializeResponse::new(version).agent_capabilities(capabilities);
                if f1.script.steering {
                    let mut meta = serde_json::Map::new();
                    meta.insert("steering".into(), serde_json::json!({ "supported": true }));
                    response = response.meta(meta);
                }
                response = response.auth_methods(f1.login_methods());
                responder.respond(response)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_r: AuthenticateRequest, responder, _cx| {
                f2.script.record("authenticate".into());
                *f2.authenticated.lock().expect("auth lock") = true;
                *f2.left.lock().expect("auth lock") = None;
                responder.respond(AuthenticateResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_r: AuthStatusRequest, responder, _cx| {
                f16.script.record("auth/status".into());
                let (state, accounts) = f16.auth_status();
                responder.respond(AuthStatusResponse::new(state).accounts(accounts))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_r: LogoutRequest, responder, cx| {
                f17.script.record("auth/logout".into());
                let left = match &f17.script.logout {
                    Some(FakeLogout::Leaves(left)) => left.clone(),
                    Some(FakeLogout::Fails(reason)) => {
                        return responder.respond_with_error(
                            agent_client_protocol::Error::new(-32603, reason.clone()),
                        );
                    }
                    None => {
                        return responder
                            .respond_with_error(agent_client_protocol::Error::method_not_found());
                    }
                };
                *f17.left.lock().expect("auth lock") = Some(left);
                responder.respond(LogoutResponse::new())?;
                let (state, accounts) = f17.auth_status();
                cx.send_notification(AuthStatusUpdateNotification::new(state).accounts(accounts))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: NewSessionRequest, responder, cx| {
                f3.script.record("session/new".into());
                f3.script.record_mcp("new", &r.mcp_servers, r.meta.as_ref());
                let own = own_id(&r.mcp_servers);
                if let Err(error) = f3.script.take_folders("new", &r.additional_directories) {
                    return responder.respond_with_error(error);
                }
                if f3.script.login && !*f3.authenticated.lock().expect("auth lock") {
                    return responder.respond_with_error(
                        agent_client_protocol::Error::auth_required().data("Log in to Fake first"),
                    );
                }
                let n = f3.next_session.fetch_add(1, Ordering::Relaxed) + 1;
                let id = format!("fake-{n}");
                f3.script.own_server(&id, own);
                let f = f3.clone();
                let sid = id.clone();
                let early = f3.script.before_new.clone();
                let cx2 = cx.clone();
                cx.spawn(async move {
                    let cx = cx2;
                    for step in &early {
                        f.play_step(&cx, &sid, step).await;
                    }
                    let mut response = NewSessionResponse::new(sid.clone());
                    if let Some(modes) = f.modes() {
                        response = response.modes(modes);
                    }
                    if let Some(config) = f.config() {
                        response = response.config_options(config);
                    }
                    responder.respond(response)
                })?;
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: LoadSessionRequest, responder, cx| {
                let id = r.session_id.0.to_string();
                f4.script.record(format!("session/load:{id}"));
                f4.script.record_mcp("load", &r.mcp_servers, r.meta.as_ref());
                f4.script.own_server(&id, own_id(&r.mcp_servers));
                if let Err(error) = f4.script.take_folders("load", &r.additional_directories) {
                    return responder.respond_with_error(error);
                }
                if !f4.script.load {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                if f4.script.load_fails {
                    return responder.respond_with_error(
                        agent_client_protocol::Error::internal_error().data("session not found"),
                    );
                }
                let f = f4.clone();
                let cx2 = cx.clone();
                cx.spawn(async move {
                    let cx = cx2;
                    for step in &f.script.replay {
                        f.play_step(&cx, &id, step).await;
                    }
                    responder.respond(LoadSessionResponse::new().config_options(f.reopened()))
                })?;
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: ResumeSessionRequest, responder, _cx| {
                f5.script.record(format!("session/resume:{}", r.session_id.0));
                f5.script.record_mcp("resume", &r.mcp_servers, r.meta.as_ref());
                f5.script.own_server(&r.session_id.0, own_id(&r.mcp_servers));
                if let Err(error) = f5.script.take_folders("resume", &r.additional_directories) {
                    return responder.respond_with_error(error);
                }
                if !f5.script.resume {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                responder.respond(ResumeSessionResponse::new().config_options(f5.reopened()))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: PromptRequest, responder, cx| {
                let text: String = r
                    .prompt
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::Text(t) => Some(t.text.as_str()),
                        _ => None,
                    })
                    .collect();
                f6.script.record(format!("session/prompt:{text}"));
                for block in &r.prompt {
                    match block {
                        ContentBlock::Image(i) => {
                            f6.script.record(format!("prompt/part:[image {}]", i.mime_type));
                        }
                        ContentBlock::ResourceLink(l) => {
                            f6.script.record(format!("prompt/part:[link {}]", l.uri));
                        }
                        ContentBlock::Resource(e) => {
                            let uri = match &e.resource {
                                agent_client_protocol::v1::schema::EmbeddedResourceResource::TextResourceContents(t) => &t.uri,
                                agent_client_protocol::v1::schema::EmbeddedResourceResource::BlobResourceContents(b) => &b.uri,
                                _ => continue,
                            };
                            f6.script.record(format!("prompt/part:[embedded {uri}]"));
                        }
                        _ => {}
                    }
                }
                let id = r.session_id.0.to_string();
                f6.cancels
                    .lock()
                    .expect("cancel lock")
                    .insert(id.clone(), CancelSignal::default());
                f6.turns.fetch_add(1, Ordering::Relaxed);
                let f = f6.clone();
                let steps = f6.live_turn(&id, &text, f6.script.steps(&text));
                let cx2 = cx.clone();
                cx.spawn(async move {
                    let cx = cx2;
                    let outcome = f.play(&cx, &id, &steps, &text).await;
                    f.turns.fetch_sub(1, Ordering::Relaxed);
                    f.last_turn.store(crate::now_millis(), Ordering::Relaxed);
                    let usage = f
                        .script
                        .turn_usage
                        .map(|(input, output)| Usage::new(input + output, input, output));
                    let answered = match outcome {
                        Ok(stop) => responder.respond(PromptResponse::new(stop).usage(usage)),
                        Err(error) => responder.respond_with_error(error),
                    };
                    let after = std::mem::take(&mut f.script.live.lock().expect("live state").after_turn);
                    for step in &after {
                        match step {
                            Step::SignIn { server, url } => {
                                f.sign_in(&cx, &id, server, url).await;
                            }
                            step => f.play_step(&cx, &id, step).await,
                        }
                    }
                    if !f.script.after_prompt.is_empty()
                        && !f.after_played.swap(true, Ordering::Relaxed)
                    {
                        for step in &f.script.after_prompt {
                            if matches!(step, Step::AskPermission { .. }) {
                                let step = std::slice::from_ref(step);
                                let _ = f.play(&cx, &id, step, "").await;
                            } else {
                                f.play_step(&cx, &id, step).await;
                            }
                        }
                    }
                    answered
                })?;
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: SetSessionModeRequest, responder, cx| {
                f7.script.record(format!("session/set_mode:{}", r.mode_id.0));
                responder.respond(SetSessionModeResponse::new())?;
                cx.send_notification(SessionNotification::new(
                    r.session_id,
                    SessionUpdate::CurrentModeUpdate(CurrentModeUpdate::new(r.mode_id)),
                ))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: SetSessionConfigOptionRequest, responder, cx| {
                let value = match (r.value.as_value_id(), r.value.as_bool()) {
                    (Some(v), _) => v.0.to_string(),
                    (None, Some(on)) => on.to_string(),
                    _ => String::new(),
                };
                let choice = format!("{}={value}", r.config_id.0);
                f8.script.record(format!("session/set_config_option:{choice}"));
                if f8.script.silent_config {
                    return cx.spawn(async move {
                        futures::future::pending::<()>().await;
                        drop(responder);
                        Ok(())
                    });
                }
                if f8.script.refuse_config.contains(&choice) {
                    return responder.respond_with_error(
                        agent_client_protocol::Error::invalid_params().data("not available"),
                    );
                }
                f8.chosen
                    .lock()
                    .expect("config lock")
                    .insert(r.config_id.0.to_string(), value);
                responder.respond(SetSessionConfigOptionResponse::new(
                    f8.config().unwrap_or_default(),
                ))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: ListSessionsRequest, responder, _cx| {
                f10.script.record("session/list".into());
                let sessions = f10
                    .script
                    .listed
                    .iter()
                    .filter(|(_, cwd, _, _)| r.cwd.as_ref().is_none_or(|c| c == cwd))
                    .map(|(id, cwd, title, at)| {
                        AcpSessionInfo::new(id.clone(), cwd.clone())
                            .title(title.clone())
                            .updated_at(at.clone())
                    })
                    .collect();
                responder.respond(ListSessionsResponse::new(sessions))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_r: QuotaStatusRequest, responder, _cx| {
                fq.script.record("quota/status".into());
                let pools = fq.script.quota.as_deref().map(acp_pools).unwrap_or_default();
                responder.respond(QuotaStatusResponse::new(pools))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |n: MessageMcpNotification, _cx| {
                notes.record(format!("mcp/message:{}", n.method));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: ForkSessionRequest, responder, _cx| {
                let cursor = r.cursor_id.as_ref().map(|c| c.0.to_string()).unwrap_or_default();
                f11.script.record(format!("session/fork:{}:{cursor}", r.session_id.0));
                f11.script.record(format!("fork-cwd:{}", r.cwd.display()));
                f11.script.record_mcp("fork", &r.mcp_servers, r.meta.as_ref());
                if let Err(error) = f11.script.take_folders("fork", &r.additional_directories) {
                    return responder.respond_with_error(error);
                }
                if !f11.script.fork {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                let n = f11.next_session.fetch_add(1, Ordering::Relaxed) + 1;
                let id = format!("fake-{n}");
                f11.script.own_server(&id, own_id(&r.mcp_servers));
                responder.respond(ForkSessionResponse::new(id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: CloseSessionRequest, responder, _cx| {
                f12.script.record(format!("session/close:{}", r.session_id.0));
                if !f12.script.close {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                responder.respond(CloseSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: RewindSessionRequest, responder, cx| {
                let cursor = r.cursor_id.0.to_string();
                f15.script
                    .record(format!("session/rewind:{}:{cursor}", r.session_id.0));
                if !f15.script.rewind {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                f15.notify(
                    &cx,
                    &r.session_id.0,
                    SessionUpdate::SessionRewound(SessionRewound::new(cursor)),
                );
                responder.respond(RewindSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: DeleteSessionRequest, responder, _cx| {
                f14.script.record(format!("session/delete:{}", r.session_id.0));
                if !f14.script.delete {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                responder.respond(DeleteSessionResponse::new())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |n: CancelNotification, _cx| {
                let id = n.session_id.0.to_string();
                f9.script.record(format!("session/cancel:{id}"));
                let mut cancels = f9.cancels.lock().expect("cancel lock");
                let signal = cancels.entry(id).or_default();
                signal.cancelled = true;
                for waiter in signal.waiters.drain(..) {
                    let _ = waiter.send(());
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: UntypedMessage, responder, _cx| {
                if r.method() != "_session/steering" || !f13.script.steering {
                    return responder.respond_with_error(agent_client_protocol::Error::method_not_found());
                }
                let text: String = r
                    .params()
                    .get("prompt")
                    .and_then(|p| p.as_array())
                    .map(|blocks| {
                        blocks
                            .iter()
                            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                            .collect()
                    })
                    .unwrap_or_default();
                f13.script.record(format!("session/steering:{text}"));
                // A steer lands only while a turn runs.
                let result = if f13.turns.load(Ordering::Relaxed) > 0 {
                    "injected"
                } else {
                    "promptRequired"
                };
                responder.respond(serde_json::json!({ "result": result, "priority": "next" }))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(transport)
        .await
}

impl Fake {
    fn modes(&self) -> Option<SessionModeState> {
        let first = self.script.modes.first()?;
        Some(SessionModeState::new(
            first.0.clone(),
            self.script
                .modes
                .iter()
                .map(|(id, name)| SessionMode::new(id.clone(), name.clone()))
                .collect(),
        ))
    }

    /// The options of a session opened again.
    fn reopened(&self) -> Option<Vec<SessionConfigOption>> {
        if !self.script.resume_forgets_config {
            return None;
        }
        self.chosen.lock().expect("config lock").clear();
        self.config()
    }

    fn config(&self) -> Option<Vec<SessionConfigOption>> {
        let chosen = self.chosen.lock().expect("config lock");
        let option = |id: &str, name: &str, list: &[(String, String)], category| {
            let first = list.first()?;
            let current = chosen.get(id).unwrap_or(&first.0).clone();
            Some(
                SessionConfigOption::select(
                    id.to_owned(),
                    name.to_owned(),
                    current,
                    list.iter()
                        .map(|(v, n)| SessionConfigSelectOption::new(v.clone(), n.clone()))
                        .collect::<Vec<_>>(),
                )
                .category(category),
            )
        };
        let model = option(
            "model",
            "Model",
            &self.script.models,
            SessionConfigOptionCategory::Model,
        )?;
        let on = chosen.get("model").unwrap_or(&self.script.models[0].0);
        let effort = option(
            "effort",
            "Effort",
            &self.script.efforts,
            SessionConfigOptionCategory::ThoughtLevel,
        )
        .filter(|_| !self.script.plain_models.contains(on));
        let others = self.script.options.iter().filter_map(|o| {
            let category = serde_json::from_value(o.category.clone().into()).ok()?;
            let made = if o.values.is_empty() {
                let on = chosen.get(&o.id).is_some_and(|v| v == "true");
                SessionConfigOption::boolean(o.id.clone(), o.name.clone(), on).category(category)
            } else {
                option(&o.id, &o.name, &o.values, category)?
            };
            Some(made.description(o.description.clone()))
        });
        Some(std::iter::once(model).chain(effort).chain(others).collect())
    }

    async fn cancelled(&self, session: &str) {
        let rx = {
            let mut cancels = self.cancels.lock().expect("cancel lock");
            let signal = cancels.entry(session.to_owned()).or_default();
            if signal.cancelled {
                return;
            }
            let (tx, rx) = oneshot::channel();
            signal.waiters.push(tx);
            rx
        };
        let _ = rx.await;
    }

    /// A `cursor_update` that forks when the script offers fork.
    fn cursor(
        &self,
        cx: &ConnectionTo<Client>,
        session: &str,
        id: String,
        anchor: AcpCursorAnchor,
    ) {
        let mut update = CursorUpdate::new(id).anchor(anchor);
        let mut caps = CursorCapabilities::new();
        if self.script.fork {
            caps = caps.fork(CursorForkCapabilities::new());
        }
        if self.script.rewind {
            caps = caps.rewind(CursorRewindCapabilities::new());
        }
        if self.script.fork || self.script.rewind {
            update = update.capabilities(caps);
        }
        self.notify(cx, session, SessionUpdate::CursorUpdate(update));
    }

    /// The steps of a turn of the fake Claude Code (`052`): its servers'
    /// `system/init` first when a session asked for it, and for `/mcp …` the
    /// adapter's own answer in place of the script's steps.
    fn live_turn(&self, session: &str, text: &str, steps: Vec<Step>) -> Vec<Step> {
        let mut live = self.script.live.lock().expect("live state");
        if live.servers.is_empty() {
            return steps;
        }
        let mut turn = Vec::new();
        if live.emit_init {
            turn.push(Step::Ext(
                "_claude/sdkMessage".into(),
                fake_init(session, &live.servers),
            ));
        }
        let Some(command) = text.strip_prefix("/mcp") else {
            turn.extend(steps);
            return turn;
        };
        let mut lines = Vec::new();
        let mut words = command.split_whitespace();
        let (action, name) = (words.next(), words.next());
        let mut after = Vec::new();
        let targets: Vec<usize> = (0..live.servers.len())
            .filter(|&i| match name {
                Some(n) => live.servers[i].name == n,
                None => !matches!(live.servers[i].status.as_str(), "connected" | "disabled"),
            })
            .collect();
        for i in targets {
            let server = &mut live.servers[i];
            match action {
                Some("reconnect") => match server.status.as_str() {
                    "pending" => {
                        server.status = "connected".into();
                    }
                    "needs-auth" => {
                        lines.push(format!(
                            "- Couldn't reconnect `{}`: Server status: needs-auth",
                            server.name
                        ));
                        if let Some(url) = server.auth_url.clone() {
                            after.push(Step::SignIn {
                                server: server.name.clone(),
                                url,
                            });
                        }
                    }
                    "failed" => lines.push(format!(
                        "- Couldn't reconnect `{}`: {}",
                        server.name,
                        escape_md(server.error.as_deref().unwrap_or("failed"))
                    )),
                    _ => {}
                },
                Some("enable") if server.status == "disabled" => {
                    server.status = "connected".into();
                    lines.push(format!("- Enabled `{}`", server.name));
                }
                Some("disable") if server.status != "disabled" => {
                    server.status = "disabled".into();
                    lines.push(format!("- Disabled `{}`", server.name));
                }
                _ => {}
            }
        }
        live.after_turn.extend(after);
        let mut answer = lines.join("\n");
        if !answer.is_empty() {
            answer.push_str("\n\n");
        }
        answer.push_str(&fake_mcp_markdown(&live.servers));
        turn.push(Step::say("local", &[&answer]));
        // What the script adds to `/mcp`: the titles the adapter derives.
        turn.extend(steps);
        turn
    }

    /// The adapter's sign-in of an MCP server: the URL elicitation, then the
    /// wait for [`Script::finish_sign_in`] and `elicitation/complete`.
    async fn sign_in(&self, cx: &ConnectionTo<Client>, session: &str, server: &str, url: &str) {
        let id = format!("mcp-oauth-{server}");
        let request: CreateElicitationRequest = serde_json::from_value(serde_json::json!({
            "mode": "url",
            "sessionId": session,
            "message": format!("Authenticate with MCP server {server}"),
            "url": url,
            "elicitationId": id,
        }))
        .expect("an elicitation request");
        let answer = cx.send_request(request).block_task().await;
        let accepted = answer
            .ok()
            .and_then(|r| serde_json::to_value(r).ok())
            .is_some_and(|v| v.get("action").and_then(|a| a.as_str()) == Some("accept"));
        self.script.record(format!(
            "signin:{server}:{}",
            if accepted { "accepted" } else { "declined" }
        ));
        if !accepted {
            return;
        }
        for _ in 0..3000 {
            let done = {
                let mut live = self.script.live.lock().expect("live state");
                let done = live.finished.iter().any(|f| f == server);
                if done && let Some(s) = live.servers.iter_mut().find(|s| s.name == server) {
                    s.status = "connected".into();
                }
                done
            };
            if done {
                let _ = cx.send_notification(CompleteElicitationNotification::new(id));
                self.script.record(format!("signin:{server}:complete"));
                return;
            }
            let _ = crate::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A message only version 2 has, for the translation on the wire.
    fn notify_v2(&self, cx: &ConnectionTo<Client>, session: &str, message: serde_json::Value) {
        let params = serde_json::json!({ "sessionId": session, "message": message });
        if let Ok(message) = UntypedMessage::new(wire_v2::ONLY_V2, params) {
            let _ = cx.send_notification(message);
        }
    }

    fn notify(&self, cx: &ConnectionTo<Client>, session: &str, update: SessionUpdate) {
        let _ = cx.send_notification(SessionNotification::new(session.to_owned(), update));
    }

    fn say(&self, cx: &ConnectionTo<Client>, session: &str, text: String) {
        self.notify(
            cx,
            session,
            SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(
                TextContent::new(text),
            ))),
        );
    }

    /// Plays the steps; the turn's stop reason, or an error.
    async fn play(
        &self,
        cx: &ConnectionTo<Client>,
        session: &str,
        steps: &[Step],
        prompt: &str,
    ) -> Result<AcpStopReason, agent_client_protocol::Error> {
        let mut queue: Vec<Step> = steps.iter().rev().cloned().collect();
        // Steps that come before any update: a late acceptance, a refusal.
        while let Some(step) = queue.last() {
            match step {
                Step::AcceptLate(ms) => {
                    let ms = *ms;
                    queue.pop();
                    let _ = crate::sleep(Duration::from_millis(ms)).await;
                }
                Step::RefusePrompt(reason) => {
                    return Err(agent_client_protocol::Error::invalid_params().data(reason.clone()));
                }
                _ => break,
            }
        }
        if self.script.echo_ids {
            let n = self.next_message.fetch_add(1, Ordering::Relaxed) + 1;
            let id = format!("u{n}");
            self.notify(
                cx,
                session,
                SessionUpdate::UserMessageChunk(
                    ContentChunk::new(ContentBlock::Text(TextContent::new(prompt.to_owned())))
                        .message_id(id.as_str()),
                ),
            );
            if self.script.cursors {
                self.cursor(
                    cx,
                    session,
                    format!("before:{id}"),
                    AcpCursorAnchor::UserMessage(CursorMessageAnchor::new(
                        id,
                        CursorAnchorPosition::Before,
                    )),
                );
            }
        }
        self.play_queue(cx, session, queue).await
    }

    /// The steps left, last first.
    async fn play_queue(
        &self,
        cx: &ConnectionTo<Client>,
        session: &str,
        mut queue: Vec<Step>,
    ) -> Result<AcpStopReason, agent_client_protocol::Error> {
        let root = session;
        while let Some(step) = queue.pop() {
            let (here, step) = match step {
                Step::On { session, step } => (session, *step),
                step => (root.to_owned(), step),
            };
            let session = here.as_str();
            match step {
                Step::WaitCancel => {
                    self.cancelled(session).await;
                    return Ok(AcpStopReason::Cancelled);
                }
                Step::EndCancelled => return Ok(AcpStopReason::Cancelled),
                Step::AbortError => {
                    self.cancelled(session).await;
                    return Err(
                        agent_client_protocol::Error::internal_error().data("Request aborted")
                    );
                }
                Step::AskPermission {
                    tool_call,
                    title,
                    kind,
                    command,
                    diff,
                    options,
                    plan,
                    branches,
                } => {
                    let mut fields = ToolCallUpdateFields::new()
                        .title(title)
                        .kind(acp_kind(kind))
                        .status(ToolCallStatus::Pending);
                    if let Some(command) = command {
                        fields = fields.raw_input(serde_json::json!({ "command": command }));
                    }
                    if let Some((path, old, new)) = diff {
                        fields = fields.content(vec![ToolCallContent::Diff(
                            Diff::new(path, new).old_text(old),
                        )]);
                    }
                    if let Some(plan) = plan {
                        fields = fields.kind(AcpToolKind::SwitchMode);
                        if !plan.is_empty() {
                            fields = fields.raw_input(serde_json::json!({ "plan": plan }));
                        }
                    }
                    let request = RequestPermissionRequest::new(
                        session.to_owned(),
                        ToolCallUpdate::new(tool_call, fields),
                        options
                            .iter()
                            .map(|(id, name, kind)| {
                                AcpOption::new(id.clone(), name.clone(), acp_option_kind(*kind))
                            })
                            .collect(),
                    );
                    let answer = cx.send_request(request).block_task().await?;
                    let chosen = match answer.outcome {
                        RequestPermissionOutcome::Selected(s) => options
                            .iter()
                            .find(|(id, _, _)| *id == *s.option_id.0)
                            .map(|(_, _, kind)| *kind),
                        _ => None,
                    };
                    self.script.record(format!(
                        "permission:{}",
                        chosen.map_or("cancelled".to_owned(), |k| format!("{k:?}"))
                    ));
                    if let Some((_, steps)) = branches.iter().find(|(k, _)| *k == chosen) {
                        queue.extend(steps.iter().rev().cloned());
                    }
                    if chosen.is_none() {
                        // Steps of the cancelled branch, then the turn ends.
                        while let Some(step) = queue.pop() {
                            self.play_step(cx, session, &step).await;
                        }
                        return Ok(AcpStopReason::Cancelled);
                    }
                }
                Step::Ask {
                    tool_call,
                    message,
                    properties,
                } => {
                    let request: CreateElicitationRequest =
                        serde_json::from_value(serde_json::json!({
                            "mode": "form",
                            "sessionId": session,
                            "toolCallId": tool_call,
                            "message": message,
                            "requestedSchema": { "type": "object", "properties": properties },
                        }))
                        .expect("an elicitation request");
                    let answer = cx.send_request(request).block_task().await;
                    self.script.record(match answer {
                        Ok(r) => {
                            format!("question:{}", serde_json::to_string(&r).unwrap_or_default())
                        }
                        Err(_) => "question:error".to_owned(),
                    });
                }
                Step::Elicit(mut json) => {
                    json["sessionId"] = serde_json::json!(session);
                    let request: CreateElicitationRequest =
                        serde_json::from_value(json).expect("an elicitation request");
                    let answer = cx.send_request(request).block_task().await;
                    self.script.record(match answer {
                        Ok(r) => {
                            format!("question:{}", serde_json::to_string(&r).unwrap_or_default())
                        }
                        Err(_) => "question:error".to_owned(),
                    });
                }
                Step::SignIn { server, url } => self.sign_in(cx, session, &server, &url).await,
                Step::OwnTool {
                    id,
                    tool,
                    arguments,
                    gives_up,
                } => {
                    let call = self.own_tool(cx, session, (&id, &tool), arguments, gives_up);
                    let stopped = self.cancelled(session);
                    let (call, stopped) = (std::pin::pin!(call), std::pin::pin!(stopped));
                    if let futures::future::Either::Right(_) =
                        futures::future::select(call, stopped).await
                    {
                        return Ok(AcpStopReason::Cancelled);
                    }
                }
                Step::Exit(code) => {
                    (self.wire.exit)(code);
                    return Ok(AcpStopReason::EndTurn);
                }
                step => self.play_step(cx, session, &step).await,
            }
        }
        Ok(AcpStopReason::EndTurn)
    }

    /// Calls a tool of the server this session was given.
    async fn own_tool(
        &self,
        cx: &ConnectionTo<Client>,
        session: &str,
        (id, tool): (&str, &str),
        arguments: serde_json::Value,
        gives_up: Option<Duration>,
    ) {
        let Some(server) = self.script.own_id(session) else {
            return self.script.record(format!("told:{tool}:no server"));
        };
        let serde_json::Value::Object(params) =
            serde_json::json!({ "name": tool, "arguments": arguments })
        else {
            unreachable!("an object");
        };
        let request = MessageMcpRequest::new(server, id.to_owned(), "tools/call")
            .params(params)
            .session_id(AcpSessionId::new(session.to_owned()))
            .tool_call_id(ToolCallId::new(id.to_owned()));
        let sent = cx.send_request(request);
        let handle = sent.cancellation_handle();
        let answer = sent.block_task();
        let limit = async move {
            let _ = match gives_up {
                Some(after) => crate::sleep(after).await,
                None => futures::future::pending().await,
            };
        };
        let (answer, limit) = (std::pin::pin!(answer), std::pin::pin!(limit));
        let told = match futures::future::select(answer, limit).await {
            futures::future::Either::Left((answer, _)) => match answer {
                Ok(MessageMcpResponse::Result { result, .. }) => format!(
                    "{}:{}",
                    if result["isError"] == true {
                        "error"
                    } else {
                        "ok"
                    },
                    result["content"][0]["text"].as_str().unwrap_or_default()
                ),
                other => format!("fault:{other:?}"),
            },
            futures::future::Either::Right(_) => {
                let _ = handle.cancel();
                "gave up".to_owned()
            }
        };
        self.script.record(format!("told:{tool}:{told}"));
    }

    /// One step that needs no answer from the turn's flow.
    async fn play_step(&self, cx: &ConnectionTo<Client>, session: &str, step: &Step) {
        match step {
            Step::On { session, step } => Box::pin(self.play_step(cx, session, step)).await,
            Step::Notify(json) => {
                let update: SessionUpdate =
                    serde_json::from_value(json.clone()).expect("a session update");
                self.notify(cx, session, update);
            }
            Step::Ext(method, params) => {
                if let Ok(message) = UntypedMessage::new(method, params.clone()) {
                    let _ = cx.send_notification(message);
                }
            }
            Step::UserSay { id, chunks } => {
                for chunk in chunks {
                    self.notify(
                        cx,
                        session,
                        SessionUpdate::UserMessageChunk(
                            ContentChunk::new(ContentBlock::Text(TextContent::new(chunk.clone())))
                                .message_id(id.as_str()),
                        ),
                    );
                }
            }
            Step::Say { id, chunks } => {
                for chunk in chunks {
                    let mut c =
                        ContentChunk::new(ContentBlock::Text(TextContent::new(chunk.clone())));
                    if let Some(id) = id {
                        c = c.message_id(id.as_str());
                    }
                    self.notify(cx, session, SessionUpdate::AgentMessageChunk(c));
                }
                if let (true, Some(id)) = (self.script.cursors, id) {
                    self.cursor(
                        cx,
                        session,
                        format!("after:{id}"),
                        AcpCursorAnchor::AgentMessage(CursorMessageAnchor::new(
                            id.clone(),
                            CursorAnchorPosition::After,
                        )),
                    );
                }
            }
            Step::Compact {
                id,
                summary,
                status,
            } => {
                let acp = match status {
                    crate::conversation::CompactionStatus::InProgress => {
                        AcpCompactionStatus::InProgress
                    }
                    crate::conversation::CompactionStatus::Completed => {
                        AcpCompactionStatus::Completed
                    }
                    crate::conversation::CompactionStatus::Failed => AcpCompactionStatus::Failed,
                    crate::conversation::CompactionStatus::Cancelled => {
                        AcpCompactionStatus::Cancelled
                    }
                };
                self.notify(
                    cx,
                    session,
                    SessionUpdate::CompactionUpdate(CompactionUpdate::new(id.clone(), acp)),
                );
                if !summary.is_empty() {
                    self.notify(
                        cx,
                        session,
                        SessionUpdate::CompactionSummaryChunk(CompactionSummaryChunk::new(
                            id.clone(),
                            ContentBlock::Text(TextContent::new(summary.clone())),
                        )),
                    );
                }
            }
            Step::Think { chunks } => {
                for chunk in chunks {
                    self.notify(
                        cx,
                        session,
                        SessionUpdate::AgentThoughtChunk(ContentChunk::new(ContentBlock::Text(
                            TextContent::new(chunk.clone()),
                        ))),
                    );
                }
            }
            // Only to a client that says it shows plans, as Codex.
            Step::PlanText { id, text } => {
                // Version 2 has no such capability: it always comes.
                if self.script.v2 || self.script.calls().iter().any(|c| c == "init:plan") {
                    self.notify(
                        cx,
                        session,
                        SessionUpdate::PlanUpdate(PlanUpdate::new(PlanUpdateContent::Markdown(
                            PlanMarkdown::new(id.clone(), text.clone()),
                        ))),
                    );
                } else {
                    self.say(cx, session, text.clone());
                }
            }
            Step::Plan { items } => self.notify(
                cx,
                session,
                SessionUpdate::Plan(Plan::new(
                    items
                        .iter()
                        .map(|(text, status)| {
                            PlanEntry::new(
                                text.clone(),
                                PlanEntryPriority::Medium,
                                match status {
                                    PlanStatus::Pending => PlanEntryStatus::Pending,
                                    PlanStatus::InProgress => PlanEntryStatus::InProgress,
                                    PlanStatus::Done => PlanEntryStatus::Completed,
                                },
                            )
                        })
                        .collect(),
                )),
            ),
            Step::Tool {
                id,
                kind,
                title,
                status,
                locations,
                line,
                command,
                output,
                diff,
                subagent,
                parent,
            } => {
                let mut content: Vec<ToolCallContent> = output
                    .iter()
                    .map(|o| ToolCallContent::Content(Content::new(o.clone())))
                    .collect();
                if let Some((path, old, new)) = diff {
                    content.push(ToolCallContent::Diff(
                        Diff::new(path.clone(), new.clone()).old_text(old.clone()),
                    ));
                }
                let mut call = AcpToolCall::new(id.clone(), title.clone())
                    .kind(acp_kind(*kind))
                    .status(acp_status(*status))
                    .content(content)
                    .locations(
                        locations
                            .iter()
                            .enumerate()
                            .map(|(i, p)| {
                                ToolCallLocation::new(p).line(if i == 0 { *line } else { None })
                            })
                            .collect(),
                    );
                if let Some(command) = command {
                    call = call.raw_input(serde_json::json!({ "command": command }));
                }
                let mut code = serde_json::Map::new();
                if let Some((kind, prompt)) = subagent {
                    call = call.raw_input(serde_json::json!({
                        "description": title,
                        "prompt": prompt,
                        "subagent_type": kind,
                    }));
                    code.insert("toolName".into(), "Agent".into());
                } else if title == "Monitor" {
                    code.insert("toolName".into(), "Monitor".into());
                }
                if let Some(parent) = parent {
                    code.insert("parentToolUseId".into(), parent.clone().into());
                }
                if !code.is_empty() {
                    let mut meta = serde_json::Map::new();
                    meta.insert("claudeCode".into(), code.into());
                    call = call.meta(meta);
                }
                self.notify(cx, session, SessionUpdate::ToolCall(call));
            }
            Step::Findings {
                id,
                list,
                status,
                parent,
            } => {
                let mut code = serde_json::json!({ "toolName": "ReportFindings" });
                if let Some(parent) = parent {
                    code["parentToolUseId"] = parent.clone().into();
                }
                let mut meta = serde_json::Map::new();
                meta.insert("claudeCode".into(), code);
                self.notify(
                    cx,
                    session,
                    SessionUpdate::ToolCall(
                        AcpToolCall::new(id.clone(), "Report findings: none found")
                            .kind(AcpToolKind::Think)
                            .status(ToolCallStatus::Pending)
                            .name("ReportFindings".to_owned())
                            .raw_input(serde_json::json!({}))
                            .meta(meta.clone()),
                    ),
                );
                let entries = list.as_array().map_or(0, Vec::len);
                for fields in [
                    ToolCallUpdateFields::new().raw_input(serde_json::json!({ "level": "medium" })),
                    ToolCallUpdateFields::new()
                        .title(format!("Report {entries} findings"))
                        .raw_input(serde_json::json!({ "level": "medium", "findings": list })),
                    ToolCallUpdateFields::new().status(acp_status(*status)),
                ] {
                    let update = ToolCallUpdate::new(id.clone(), fields).meta(meta.clone());
                    self.notify(cx, session, SessionUpdate::ToolCallUpdate(update));
                }
            }
            Step::Update { id, status, output } => {
                let mut fields = ToolCallUpdateFields::new();
                if let Some(status) = status {
                    fields = fields.status(acp_status(*status));
                }
                if let Some(output) = output {
                    fields = fields.content(
                        output
                            .iter()
                            .map(|o| ToolCallContent::Content(Content::new(o.clone())))
                            .collect::<Vec<_>>(),
                    );
                }
                self.notify(
                    cx,
                    session,
                    SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(id.clone(), fields)),
                );
            }
            Step::Read { path, line, limit } => {
                let request = ReadTextFileRequest::new(session.to_owned(), path.clone())
                    .line(*line)
                    .limit(*limit);
                let text = match cx.send_request(request).block_task().await {
                    Ok(r) => format!("read: {}", r.content),
                    Err(e) => format!("read error: {}", e.message),
                };
                self.say(cx, session, text.clone());
            }
            Step::Write { path, text } => {
                let request =
                    WriteTextFileRequest::new(session.to_owned(), path.clone(), text.clone());
                let text = match cx.send_request(request).block_task().await {
                    Ok(_) => "write ok".to_owned(),
                    Err(e) => format!("write error: {}", e.message),
                };
                self.say(cx, session, text.clone());
            }
            Step::EditBehindBack {
                tool_call,
                path,
                text,
            } => {
                let call = AcpToolCall::new(tool_call.clone(), format!("Edit {}", path.display()))
                    .kind(AcpToolKind::Edit)
                    .status(ToolCallStatus::InProgress)
                    .locations(vec![ToolCallLocation::new(path.clone())]);
                self.notify(cx, session, SessionUpdate::ToolCall(call));
                // Real agents announce a call before running it.
                let _ = crate::sleep(Duration::from_millis(50)).await;
                let _ = std::fs::write(path, text);
                self.notify(
                    cx,
                    session,
                    SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                        tool_call.clone(),
                        ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
                    )),
                );
            }
            Step::Usage {
                used,
                size,
                cost_cents,
            } => {
                let update = UsageUpdate::new(*used, *size)
                    .cost(cost_cents.map(|c| Cost::new(c as f64 / 100.0, "USD")));
                self.notify(cx, session, SessionUpdate::UsageUpdate(update));
            }
            Step::Quota(pools) => {
                let _ = cx.send_notification(QuotaStatusUpdateNotification::new(acp_pools(pools)));
            }
            Step::Title(title) => {
                let update = SessionInfoUpdate::new().title(title.clone());
                self.notify(cx, session, SessionUpdate::SessionInfoUpdate(update));
            }
            Step::Commands(commands) => {
                let commands = commands
                    .iter()
                    .map(|(name, description, hint)| {
                        AvailableCommand::new(name.clone(), description.clone()).input(
                            hint.clone().map(|h| {
                                AvailableCommandInput::Unstructured(UnstructuredCommandInput::new(
                                    h,
                                ))
                            }),
                        )
                    })
                    .collect();
                let update = AvailableCommandsUpdate::new(commands);
                self.notify(cx, session, SessionUpdate::AvailableCommandsUpdate(update));
            }
            Step::Stderr(line) => (self.wire.stderr)(line),
            Step::Garbage(line) => {
                if let Some(tx) = self.wire.outgoing.lock().expect("wire lock").as_ref() {
                    let _ = tx.unbounded_send(Ok(line.clone()));
                }
            }
            Step::Sleep(ms) => {
                let _ = crate::sleep(Duration::from_millis(*ms)).await;
            }
            Step::CompleteLink(id) => {
                let _ = cx.send_notification(CompleteElicitationNotification::new(id.clone()));
            }
            Step::Exit(code) => (self.wire.exit)(*code),
            Step::Background {
                commands,
                calls,
                agents,
            } => {
                let list = serde_json::json!(
                    { "commands": commands, "calls": calls, "agents": agents });
                self.notify_v2(cx, session, serde_json::json!({ "background": list }));
            }
            Step::TaskOutput { id, text, replace } => {
                let output = serde_json::json!({ "id": id, "text": text, "replace": replace });
                self.notify_v2(cx, session, serde_json::json!({ "output": output }));
            }
            Step::TaskExit { id, code } => {
                let exit = serde_json::json!({ "id": id, "code": code });
                self.notify_v2(cx, session, serde_json::json!({ "exit": exit }));
            }
            Step::SelfTurn(steps) => {
                self.cancels
                    .lock()
                    .expect("cancel lock")
                    .insert(session.to_owned(), CancelSignal::default());
                self.notify_v2(cx, session, serde_json::json!({ "turn": "begins" }));
                let queue = steps.iter().rev().cloned().collect();
                let end = Box::pin(self.play_queue(cx, session, queue)).await;
                let stop = end.unwrap_or(AcpStopReason::Cancelled);
                self.notify_v2(cx, session, serde_json::json!({ "turn": stop }));
            }
            Step::Repeat(times, steps) => {
                for _ in 0..*times {
                    for step in steps {
                        Box::pin(self.play_step(cx, session, step)).await;
                    }
                }
            }
            Step::WaitFor(name) => {
                let released = || {
                    let live = self.script.live.lock().expect("live state");
                    live.released.contains(name)
                };
                for _ in 0..3000 {
                    if released() {
                        break;
                    }
                    let _ = crate::sleep(Duration::from_millis(10)).await;
                }
            }
            Step::WaitCancel
            | Step::EndCancelled
            | Step::AbortError
            | Step::AcceptLate(_)
            | Step::RefusePrompt(_)
            | Step::Ask { .. }
            | Step::Elicit(_)
            | Step::SignIn { .. }
            | Step::OwnTool { .. }
            | Step::AskPermission { .. } => {}
        }
    }
}

/// Claude Code's tool prefix of a server: every character outside
/// `[A-Za-z0-9_-]` becomes `_`.
fn fake_prefix(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("mcp__{safe}__")
}

/// The `system/init` message of a turn, as the adapter forwards it.
fn fake_init(session: &str, servers: &[FakeMcp]) -> serde_json::Value {
    let tools: Vec<String> = servers
        .iter()
        .filter(|s| s.status == "connected")
        .flat_map(|s| {
            s.tools
                .iter()
                .map(|t| format!("{}{t}", fake_prefix(&s.name)))
        })
        .collect();
    serde_json::json!({
        "sessionId": session,
        "message": {
            "type": "system",
            "subtype": "init",
            "mcp_servers": servers
                .iter()
                .map(|s| serde_json::json!({ "name": s.name, "status": s.status, "source": s.source }))
                .collect::<Vec<_>>(),
            "tools": tools,
        },
    })
}

fn escape_md(text: &str) -> String {
    text.replace('_', "\\_")
}

/// The answer of `/mcp`, in the adapter's Markdown (`052` research R2).
fn fake_mcp_markdown(servers: &[FakeMcp]) -> String {
    if servers.is_empty() {
        return "No MCP servers are configured.".into();
    }
    let groups = [
        ("failed", "Failed", "failed"),
        ("needs-auth", "Needs authentication", "needs authentication"),
        ("pending", "Connecting", "connecting"),
        ("connected", "Connected", "connected"),
        ("disabled", "Disabled", "disabled"),
    ];
    let count = |status: &str| servers.iter().filter(|s| s.status == status).count();
    let parts: Vec<String> = groups
        .iter()
        .filter(|(status, ..)| count(status) > 0)
        .map(|(status, _, word)| format!("{} {word}", count(status)))
        .collect();
    let mut blocks = vec![format!(
        "**MCP servers:** {} ({})",
        servers.len(),
        parts.join(", ")
    )];
    for (status, heading, _) in &groups[..4] {
        let members: Vec<String> = servers
            .iter()
            .filter(|s| s.status == *status)
            .map(|s| match *status {
                "failed" => match &s.error {
                    Some(e) => format!("- `{}`: {}", s.name, escape_md(e)),
                    None => format!("- `{}`", s.name),
                },
                "connected" => match s.tools.len() {
                    0 => format!("- `{}`", s.name),
                    1 => format!("- `{}`: 1 tool", s.name),
                    n => format!("- `{}`: {n} tools", s.name),
                },
                _ => format!("- `{}`", s.name),
            })
            .collect();
        if !members.is_empty() {
            blocks.push(format!("**{heading}**\n{}", members.join("\n")));
        }
    }
    let disabled: Vec<String> = servers
        .iter()
        .filter(|s| s.status == "disabled")
        .map(|s| format!("`{}`", s.name))
        .collect();
    if !disabled.is_empty() {
        blocks.push(format!("**Disabled:** {}", disabled.join(", ")));
    }
    if servers
        .iter()
        .any(|s| !matches!(s.status.as_str(), "connected" | "disabled"))
    {
        blocks.push(
            "Run `/mcp reconnect <server>` to reconnect one server, or `/mcp reconnect` to reconnect every server that is not connected and not disabled."
                .into(),
        );
    }
    blocks.join("\n\n")
}

fn acp_kind(kind: ToolKind) -> AcpToolKind {
    match kind {
        ToolKind::Read => AcpToolKind::Read,
        ToolKind::Edit | ToolKind::Create => AcpToolKind::Edit,
        ToolKind::Delete => AcpToolKind::Delete,
        ToolKind::Move => AcpToolKind::Move,
        ToolKind::Search => AcpToolKind::Search,
        ToolKind::Run => AcpToolKind::Execute,
        ToolKind::Fetch => AcpToolKind::Fetch,
        ToolKind::Think => AcpToolKind::Think,
        ToolKind::Other => AcpToolKind::Other,
    }
}

fn acp_status(status: ToolStatus) -> ToolCallStatus {
    match status {
        ToolStatus::Pending => ToolCallStatus::Pending,
        ToolStatus::Running => ToolCallStatus::InProgress,
        ToolStatus::Completed => ToolCallStatus::Completed,
        ToolStatus::Failed | ToolStatus::Cancelled => ToolCallStatus::Failed,
    }
}

fn acp_option_kind(kind: PermissionOptionKind) -> AcpOptionKind {
    match kind {
        PermissionOptionKind::AllowOnce => AcpOptionKind::AllowOnce,
        PermissionOptionKind::AllowAlways => AcpOptionKind::AllowAlways,
        PermissionOptionKind::RejectOnce => AcpOptionKind::RejectOnce,
        PermissionOptionKind::RejectAlways => AcpOptionKind::RejectAlways,
    }
}

/// What `npm install` of `version` of a built-in's adapter leaves in the
/// npm prefix `dir` (`061`). The program does nothing.
#[cfg(unix)]
pub fn fake_adapter(dir: &std::path::Path, recipe: &crate::InstallRecipe, version: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let modules = dir.join("node_modules");
    let package = modules.join(&recipe.npm_package);
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(
        package.join("package.json"),
        serde_json::json!({ "name": recipe.npm_package, "version": version }).to_string(),
    )
    .unwrap();
    let bin = modules.join(".bin");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join(&recipe.bin);
    std::fs::write(&program, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(test)]
mod tests {

    /// The fake answers `/mcp` in the adapter's own Markdown (`052` R2).
    #[test]
    fn the_fake_mcp_answer_is_the_adapters_markdown() {
        let servers = vec![
            FakeMcp::new("spike-missing", "failed", "project")
                .error("ENOENT: no such file or directory, posix_spawn '/nonexistent/spike-mcp'"),
            FakeMcp::new("spike-http", "needs-auth", "project"),
            FakeMcp::new("claude.ai Claude Docs", "connected", "claudeai").tools(&[
                "batch", "create", "delete", "export", "guide", "query", "read", "update", "x",
            ]),
        ];
        assert_eq!(
            fake_mcp_markdown(&servers),
            "**MCP servers:** 3 (1 failed, 1 needs authentication, 1 connected)\n\n**Failed**\n- `spike-missing`: ENOENT: no such file or directory, posix\\_spawn '/nonexistent/spike-mcp'\n\n**Needs authentication**\n- `spike-http`\n\n**Connected**\n- `claude.ai Claude Docs`: 9 tools\n\nRun `/mcp reconnect <server>` to reconnect one server, or `/mcp reconnect` to reconnect every server that is not connected and not disabled."
        );
        let init = fake_init("s", &servers);
        assert_eq!(init["message"]["mcp_servers"][1]["status"], "needs-auth");
        assert_eq!(
            init["message"]["tools"][0],
            "mcp__claude_ai_Claude_Docs__batch"
        );
    }
    use super::*;

    #[test]
    fn a_script_round_trips_through_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("script.json");
        let script = Script::demo(tmp.path()).supports_load(true, vec![Step::say("", &["old"])]);
        script.to_file(&path).unwrap();
        let back = Script::from_file(&path).unwrap();
        assert_eq!(back.prompts, script.prompts);
        assert!(back.load);
        assert_eq!(back.replay, script.replay);
    }

    #[test]
    fn prompts_match_exactly_then_by_wildcard() {
        let script = Script::new()
            .on_prompt("a", vec![Step::say("", &["A"])])
            .on_prompt("*", vec![Step::say("", &["any"])]);
        assert_eq!(script.steps("a"), [Step::say("", &["A"])]);
        assert_eq!(script.steps("b"), [Step::say("", &["any"])]);
    }
}
