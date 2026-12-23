//! The only module that names `agent_client_protocol` (Principle V): the
//! ACP v1 connection, the requests Coris sends, the agent's requests it
//! serves, and the conversion of every protocol type into Coris's own.
//!
//! A protocol upgrade touches this file alone. Nothing it exports carries an
//! SDK type: agent requests reach the driver as [`Incoming`] values whose
//! replies are plain closures.

use std::path::PathBuf;

use agent_client_protocol::schema::{MaybeUndefined, ProtocolVersion};
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthCapabilities, AuthMethod, AuthenticateRequest, AvailableCommandInput, CancelNotification,
    ClientCapabilities, ClientSessionCapabilities, CloseSessionRequest, CompactionCapabilities,
    CompactionStatus as AcpCompactionStatus, CompleteElicitationNotification, ContentBlock,
    CreateElicitationRequest, CursorAnchor as AcpCursorAnchor, CursorAnchorPosition,
    DeleteSessionRequest, EmbeddedResource, EmbeddedResourceResource, EnvVariable,
    FileSystemCapabilities, ForkSessionRequest, HttpHeader, ImageContent, InitializeRequest,
    ListSessionsRequest, LoadSessionRequest, McpServer, McpServerHttp, McpServerSse,
    McpServerStdio, NewSessionRequest, PermissionOptionKind as AcpOptionKind, PlanCapabilities,
    PlanEntry, PlanEntryStatus, PlanUpdateContent, PromptRequest, PromptSuggestionsCapabilities,
    PromptSuggestionsUpdate, QuotaStatusRequest, QuotaStatusUpdateNotification,
    ReadTextFileRequest, ReadTextFileResponse, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, ResourceLink, ResumeSessionRequest, RewindSessionRequest,
    SelectedPermissionOutcome, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectOptions, SessionCursorsCapabilities,
    SessionModeState, SessionNotification, SessionRewindCapabilities, SessionUpdate,
    SetSessionConfigOptionRequest, SetSessionModeRequest, StateUpdate, StopReason as AcpStopReason,
    SubagentCapabilities, TextContent, TextResourceContents, ToolCallContent, ToolCallStatus,
    ToolKind as AcpToolKind, WriteTextFileRequest, WriteTextFileResponse,
};
use agent_client_protocol::{Agent, Client, Lines};
use futures::channel::mpsc;
use futures::future::BoxFuture;
use futures::{FutureExt as _, SinkExt as _};

use crate::compose::{PromptCaps, PromptPart};
use crate::conversation::{
    CompactionStatus, CursorAnchor, EntityRef, LoginMethod, PermissionKind, PermissionOption,
    PermissionOptionKind, PlanItem, PlanStatus, ProposedDiff, Subagent, SubagentPatch,
    SubagentState, ToolCallFields, ToolKind, ToolStatus, Update,
};
mod question;

use crate::mcp::{Launch, McpLaunch};
use crate::process::Pipes;
use crate::{
    AgentError, ConfigChoice, ConfigKind, ConfigValue, ListedSession, ModeChoice, QuotaMeter,
    QuotaPool, SessionModes, SlashCommand,
};

/// What the agent offered in `initialize`.
#[derive(Debug, Clone, Default)]
pub(crate) struct AgentInfo {
    pub load_session: bool,
    pub resume_session: bool,
    pub list_sessions: bool,
    /// `quota/status` and `quota/status_update` (FR-022).
    pub quota: bool,
    pub login_methods: Vec<LoginMethod>,
    /// What a prompt may hold (research R1).
    pub prompt: PromptCaps,
    /// `session/fork` (needs cursors to fork before a message).
    pub fork: bool,
    /// `session/close`.
    pub close: bool,
    /// `session/delete`.
    pub delete: bool,
    /// The steering extension: `_meta.steering.supported`.
    pub steering: bool,
    /// `mcpCapabilities`: MCP servers over HTTP and over SSE (`051`).
    pub mcp_http: bool,
    pub mcp_sse: bool,
}

/// The MCP servers a session request carries, and the `_meta` for Claude
/// Code: the tools it hides (`051` R2), the `system/init` messages it
/// forwards (`052` R2), and, without `suggest`, no suggested next message
/// (`059` R2).
fn mcp(
    launch: &McpLaunch,
    suggest: bool,
) -> (
    Vec<McpServer>,
    Option<serde_json::Map<String, serde_json::Value>>,
) {
    let servers = launch
        .servers
        .iter()
        .map(|server| match &server.launch {
            Launch::Stdio { command, args, env } => McpServer::Stdio(
                McpServerStdio::new(server.name.clone(), command.clone())
                    .args(args.clone())
                    .env(
                        env.iter()
                            .map(|(n, v)| EnvVariable::new(n.clone(), v.clone()))
                            .collect(),
                    ),
            ),
            Launch::Http { url, headers } => McpServer::Http(
                McpServerHttp::new(server.name.clone(), url.clone()).headers(
                    headers
                        .iter()
                        .map(|(n, v)| HttpHeader::new(n.clone(), v.clone()))
                        .collect(),
                ),
            ),
            Launch::Sse { url, headers } => McpServer::Sse(
                McpServerSse::new(server.name.clone(), url.clone()).headers(
                    headers
                        .iter()
                        .map(|(n, v)| HttpHeader::new(n.clone(), v.clone()))
                        .collect(),
                ),
            ),
        })
        .collect();
    // Claude Code forwards each turn's `system/init`, which lists its MCP
    // servers (`052` R2); other agents ignore the key.
    let mut code = serde_json::json!({
        "emitRawSDKMessages": [{ "type": "system", "subtype": "init" }],
    });
    let mut options = serde_json::Map::new();
    let disallowed = launch.disallowed();
    if !disallowed.is_empty() {
        options.insert("disallowedTools".into(), disallowed.into());
    }
    if !suggest {
        options.insert("promptSuggestions".into(), false.into());
    }
    if !options.is_empty() {
        code["options"] = options.into();
    }
    let mut meta = serde_json::Map::new();
    meta.insert("claudeCode".into(), code);
    (servers, Some(meta))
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

fn fs_error(error: FsError) -> agent_client_protocol::Error {
    match error {
        FsError::InvalidParams(m) => agent_client_protocol::Error::invalid_params().data(m),
        FsError::NotFound(m) => agent_client_protocol::Error::new(-32002, m),
        FsError::Internal(m) => agent_client_protocol::Error::internal_error().data(m),
    }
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
}

/// Claude Code's adapter forwards the raw SDK messages a session asked for
/// (`_meta.claudeCode.emitRawSDKMessages`); only `system/init` is read.
#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, agent_client_protocol::JsonRpcNotification,
)]
#[notification(method = "_claude/sdkMessage")]
#[serde(rename_all = "camelCase")]
struct ClaudeSdkMessage {
    session_id: String,
    message: serde_json::Value,
}

/// The client's side of one connection.
#[derive(Clone)]
pub(crate) struct Conn {
    cx: ConnectionTo<Agent>,
}

/// Runs a client connection over `pipes`, handing the agent's requests to
/// `incoming`, until `main` returns or the connection fails.
pub(crate) async fn connect<R>(
    pipes: Pipes,
    incoming: mpsc::UnboundedSender<Incoming>,
    main: impl AsyncFnOnce(Conn) -> R,
) -> Result<R, AcpError> {
    let Pipes {
        outgoing,
        incoming: lines,
    } = pipes;
    let transport = Lines::new(outgoing.sink_map_err(std::io::Error::other), lines);
    let (updates, permissions, reads, writes, quotas, questions, sdk, done) = (
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming,
    );
    Client
        .v1()
        .name("coris")
        .on_receive_notification(
            async move |n: SessionNotification, _cx| {
                if let Some(update) = convert_update(n.update) {
                    let _ = updates.unbounded_send(Incoming::Update {
                        session: n.session_id.0.to_string(),
                        update,
                    });
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |n: ClaudeSdkMessage, _cx| {
                if let Some(init) = crate::mcp::session::parse_init(&n.message) {
                    let _ = sdk.unbounded_send(Incoming::Update {
                        session: n.session_id,
                        update: AgentUpdate::McpInit(init),
                    });
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |n: QuotaStatusUpdateNotification, _cx| {
                let _ = quotas.unbounded_send(Incoming::Quota(quota_pools(n.pools)));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: RequestPermissionRequest, responder, _cx| {
                let cancellation = responder.cancellation();
                let kind = permission_kind(&r);
                let plan = (kind == PermissionKind::Plan)
                    .then(|| plan_text(&r))
                    .flatten();
                let options = r
                    .options
                    .iter()
                    .map(|o| PermissionOption {
                        id: o.option_id.0.to_string(),
                        kind: match o.kind {
                            AcpOptionKind::AllowOnce => PermissionOptionKind::AllowOnce,
                            AcpOptionKind::AllowAlways => PermissionOptionKind::AllowAlways,
                            AcpOptionKind::RejectOnce => PermissionOptionKind::RejectOnce,
                            _ => PermissionOptionKind::RejectAlways,
                        },
                        label: o.name.clone(),
                    })
                    .collect();
                let fields = tool_fields(
                    r.tool_call.tool_call_id.0.to_string(),
                    r.tool_call.fields,
                    r.tool_call.meta.as_ref(),
                );
                let reply: Reply<Option<String>> = Box::new(move |choice| {
                    let outcome = match choice {
                        Some(id) => {
                            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id))
                        }
                        None => RequestPermissionOutcome::Cancelled,
                    };
                    let _ = responder.respond(RequestPermissionResponse::new(outcome));
                });
                let _ = permissions.unbounded_send(Incoming::Permission {
                    session: r.session_id.0.to_string(),
                    tool_call: fields,
                    kind,
                    plan,
                    options,
                    reply,
                    cancelled: async move { cancellation.cancelled().await }.boxed(),
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: CreateElicitationRequest, responder, _cx| {
                let cancellation = responder.cancellation();
                match question::request(&r) {
                    Some((session, request)) => {
                        let reply: Reply<crate::FormReply> = Box::new(move |reply| {
                            let _ = responder.respond(question::response(reply));
                        });
                        let _ = questions.unbounded_send(Incoming::Question {
                            session,
                            request,
                            reply,
                            cancelled: async move { cancellation.cancelled().await }.boxed(),
                        });
                    }
                    // Outside a session, or a kind Coris does not know.
                    None => {
                        let _ = responder.respond(question::response(crate::FormReply::Decline));
                    }
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |n: CompleteElicitationNotification, _cx| {
                let _ = done.unbounded_send(Incoming::ElicitationDone {
                    elicitation_id: n.elicitation_id.0.to_string(),
                });
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: ReadTextFileRequest, responder, _cx| {
                let reply: Reply<Result<String, FsError>> = Box::new(move |result| {
                    let _ = match result {
                        Ok(text) => responder.respond(ReadTextFileResponse::new(text)),
                        Err(e) => responder.respond_with_error(fs_error(e)),
                    };
                });
                let _ = reads.unbounded_send(Incoming::Read {
                    session: r.session_id.0.to_string(),
                    path: r.path,
                    line: r.line,
                    limit: r.limit,
                    reply,
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: WriteTextFileRequest, responder, _cx| {
                let reply: Reply<Result<(), FsError>> = Box::new(move |result| {
                    let _ = match result {
                        Ok(()) => responder.respond(WriteTextFileResponse::new()),
                        Err(e) => responder.respond_with_error(fs_error(e)),
                    };
                });
                let _ = writes.unbounded_send(Incoming::Write {
                    session: r.session_id.0.to_string(),
                    path: r.path,
                    content: r.content,
                    reply,
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
            Ok(main(Conn { cx }).await)
        })
        .await
        .map_err(acp_error)
}

impl Conn {
    /// `initialize`: v1 only, fs read and write, terminal login, no terminal
    /// (R4). Another protocol version is refused.
    pub async fn initialize(&self, suggest: bool) -> Result<AgentInfo, AgentError> {
        let mut meta = serde_json::Map::new();
        meta.insert("terminal-auth".into(), serde_json::Value::Bool(true));
        let capabilities = ClientCapabilities::new()
            .fs(FileSystemCapabilities::new()
                .read_text_file(true)
                .write_text_file(true))
            .terminal(false)
            // Questions, forms and links the agent and its servers ask (040).
            .elicitation(question::capabilities())
            .auth(AuthCapabilities::new().terminal(true))
            // Sub-agents come as child sessions only to a client that asks (`049`).
            .subagents(SubagentCapabilities::new())
            // Else Codex sends its plan as an ordinary message too (`069` R3).
            .plan(PlanCapabilities::new())
            // Fork points and compaction come only to a client that asks (R5, R9).
            .session({
                // Rewind at a cursor, for Edit and Restore (`064` R1).
                let session = ClientSessionCapabilities::new()
                    .compaction(CompactionCapabilities::new())
                    .cursors(SessionCursorsCapabilities::new())
                    .rewind(SessionRewindCapabilities::new());
                // Suggested next messages, text only (`059` R1, R2).
                if suggest {
                    session.prompt_suggestions(PromptSuggestionsCapabilities::new())
                } else {
                    session
                }
            })
            .meta(meta);
        let response = self
            .cx
            .send_request(
                InitializeRequest::new(ProtocolVersion::V1).client_capabilities(capabilities),
            )
            .block_task()
            .await
            .map_err(|e| {
                let e = acp_error(e);
                // The SDK refuses another version before Coris sees it.
                let version = ["unsupported ACP protocol version ", "peer negotiated "]
                    .iter()
                    .find_map(|marker| e.message.split(marker).nth(1))
                    .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
                    .and_then(|n| n.parse().ok());
                match version {
                    Some(version) => AgentError::UnsupportedProtocol(version),
                    None => AgentError::Protocol(e.message),
                }
            })?;
        if response.protocol_version != ProtocolVersion::V1 {
            let version = serde_json::to_value(response.protocol_version)
                .ok()
                .and_then(|v| v.as_u64())
                .unwrap_or_default();
            return Err(AgentError::UnsupportedProtocol(version as u16));
        }
        let steering = response
            .meta
            .as_ref()
            .and_then(|m| m.get("steering"))
            .and_then(|s| s.get("supported"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let caps = response.agent_capabilities;
        Ok(AgentInfo {
            prompt: PromptCaps {
                image: caps.prompt_capabilities.image,
                embedded_context: caps.prompt_capabilities.embedded_context,
            },
            fork: caps.session_capabilities.fork.is_some(),
            close: caps.session_capabilities.close.is_some(),
            delete: caps.session_capabilities.delete.is_some(),
            steering,
            mcp_http: caps.mcp_capabilities.http,
            mcp_sse: caps.mcp_capabilities.sse,
            load_session: caps.load_session,
            resume_session: caps.session_capabilities.resume.is_some(),
            list_sessions: caps.session_capabilities.list.is_some(),
            quota: caps.quota.is_some(),
            login_methods: response
                .auth_methods
                .into_iter()
                .map(login_method)
                .collect(),
        })
    }

    pub fn new_session(
        &self,
        cwd: PathBuf,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(NewSessionRequest::new(cwd).mcp_servers(servers).meta(meta))
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(Opened {
                session_id: r.session_id.0.to_string(),
                modes: r.modes.map(modes),
                config: r.config_options.map(config),
            })
        }
        .boxed()
    }

    /// Clear: `session/close` for the old conversation when the agent offers
    /// it, then `session/new` in the same folder. A close that fails is
    /// ignored: the old id is forgotten either way.
    pub fn clear_session(
        &self,
        old: Option<String>,
        cwd: PathBuf,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let cx = self.cx.clone();
        let (servers, meta) = mcp(launch, suggest);
        async move {
            if let Some(old) = old {
                let _ = cx
                    .send_request(CloseSessionRequest::new(old))
                    .block_task()
                    .await;
            }
            let r = cx
                .send_request(NewSessionRequest::new(cwd).mcp_servers(servers).meta(meta))
                .block_task()
                .await
                .map_err(acp_error)?;
            Ok(Opened {
                session_id: r.session_id.0.to_string(),
                modes: r.modes.map(modes),
                config: r.config_options.map(config),
            })
        }
        .boxed()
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
        cwd: PathBuf,
        mode: Option<String>,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let cx = self.cx.clone();
        let (servers, meta) = mcp(launch, suggest);
        let mut request = ForkSessionRequest::new(session, cwd)
            .mcp_servers(servers)
            .meta(meta);
        if let Some(cursor) = cursor {
            request = request.cursor_id(agent_client_protocol::v1::schema::CursorId::new(cursor));
        }
        let sent = self.cx.send_request(request).block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            let id = r.session_id.0.to_string();
            let mut modes = r.modes.map(modes);
            if let Some(mode) = mode {
                let set = cx
                    .send_request(SetSessionModeRequest::new(id.clone(), mode.clone()))
                    .block_task()
                    .await;
                if let Err(e) = set {
                    let _ = cx
                        .send_request(CloseSessionRequest::new(id))
                        .block_task()
                        .await;
                    return Err(acp_error(e));
                }
                if let Some(modes) = &mut modes {
                    modes.current = Some(mode);
                }
            }
            Ok(Opened {
                session_id: id,
                modes,
                config: r.config_options.map(config),
            })
        }
        .boxed()
    }

    /// `session/close` when the agent has it, then `session/delete` when it
    /// has that; failures are ignored, the session is forgotten either way.
    pub fn close_and_delete(
        &self,
        session: String,
        close: bool,
        delete: bool,
    ) -> BoxFuture<'static, ()> {
        let cx = self.cx.clone();
        async move {
            if close {
                let _ = cx
                    .send_request(CloseSessionRequest::new(session.clone()))
                    .block_task()
                    .await;
            }
            if delete {
                let _ = cx
                    .send_request(DeleteSessionRequest::new(session))
                    .block_task()
                    .await;
            }
        }
        .boxed()
    }

    /// `session/load`: the agent replays the history, which the driver drops.
    pub fn load_session(
        &self,
        session: String,
        cwd: PathBuf,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(
                LoadSessionRequest::new(session.clone(), cwd)
                    .mcp_servers(servers)
                    .meta(meta),
            )
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(Opened {
                session_id: session,
                modes: r.modes.map(modes),
                config: r.config_options.map(config),
            })
        }
        .boxed()
    }

    pub fn resume_session(
        &self,
        session: String,
        cwd: PathBuf,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(
                ResumeSessionRequest::new(session.clone(), cwd)
                    .mcp_servers(servers)
                    .meta(meta),
            )
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(Opened {
                session_id: session,
                modes: r.modes.map(modes),
                config: r.config_options.map(config),
            })
        }
        .boxed()
    }

    /// `session/rewind` to a cursor the agent marked for it (`064` R1). The
    /// agent reports the cut with `session_rewound` before it answers.
    pub fn rewind(
        &self,
        session: &str,
        cursor: String,
    ) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(RewindSessionRequest::new(session.to_owned(), cursor))
            .block_task();
        async move {
            sent.await.map_err(acp_error)?;
            Ok(())
        }
        .boxed()
    }

    /// `_session/steering`: the message joins the running turn without
    /// cancelling it; `promptRequired` when no turn runs.
    pub fn steer(
        &self,
        session: &str,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'static, Result<Steered, AcpError>> {
        let blocks: Vec<ContentBlock> = parts.into_iter().map(content_block).collect();
        let message = agent_client_protocol::UntypedMessage::new(
            "_session/steering",
            serde_json::json!({
                "sessionId": session,
                "prompt": blocks,
                "_meta": { "steering": { "idleBehavior": "promptRequired" } },
            }),
        );
        let sent = message.map(|m| self.cx.send_request(m).block_task());
        async move {
            let sent = sent.map_err(acp_error)?;
            let answer = sent.await.map_err(acp_error)?;
            Ok(match answer.get("result").and_then(|r| r.as_str()) {
                Some("promptRequired") => Steered::PromptRequired,
                _ => Steered::Injected,
            })
        }
        .boxed()
    }

    /// `session/prompt` with the user's text, exactly as typed (R14).
    pub fn prompt(
        &self,
        session: &str,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'static, Result<Prompted, AcpError>> {
        let sent = self
            .cx
            .send_request(PromptRequest::new(
                session.to_owned(),
                parts.into_iter().map(content_block).collect::<Vec<_>>(),
            ))
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            let tokens = r.usage.map(|u| crate::TurnTokens {
                input: u.input_tokens,
                output: u.output_tokens,
                thought: u.thought_tokens,
                cache_read: u.cached_read_tokens,
                cache_write: u.cached_write_tokens,
            });
            let stop = match r.stop_reason {
                AcpStopReason::EndTurn => StopReason::EndTurn,
                AcpStopReason::Cancelled => StopReason::Cancelled,
                AcpStopReason::MaxTokens => {
                    StopReason::Other("the agent reached its token limit".into())
                }
                AcpStopReason::MaxTurnRequests => {
                    StopReason::Other("the agent reached its request limit for a turn".into())
                }
                AcpStopReason::Refusal => StopReason::Other("the agent refused".into()),
                _ => StopReason::Other("the turn ended".into()),
            };
            Ok(Prompted { stop, tokens })
        }
        .boxed()
    }

    /// `quota/status`: the agent's quota snapshot (FR-022).
    pub fn quota_status(&self) -> BoxFuture<'static, Result<Vec<QuotaPool>, AcpError>> {
        let cx = self.cx.clone();
        async move {
            let r = cx
                .send_request(QuotaStatusRequest::new())
                .block_task()
                .await
                .map_err(acp_error)?;
            Ok(quota_pools(r.pools))
        }
        .boxed()
    }

    /// `session/list` in `cwd`, following the agent's pages up to
    /// [`LIST_PAGES`].
    pub fn list_sessions(
        &self,
        cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Vec<ListedSession>, AcpError>> {
        let cx = self.cx.clone();
        async move {
            let mut listed = Vec::new();
            let mut cursor = None;
            for _ in 0..LIST_PAGES {
                let r = cx
                    .send_request(ListSessionsRequest::new().cwd(cwd.clone()).cursor(cursor))
                    .block_task()
                    .await
                    .map_err(acp_error)?;
                listed.extend(r.sessions.into_iter().map(|s| ListedSession {
                    agent_session_id: s.session_id.0.to_string(),
                    cwd: s.cwd,
                    title: s.title.filter(|t| !t.trim().is_empty()),
                    updated_at: s.updated_at.as_deref().and_then(iso_millis),
                }));
                cursor = r.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
            Ok(listed)
        }
        .boxed()
    }

    pub fn cancel(&self, session: &str) {
        let _ = self
            .cx
            .send_notification(CancelNotification::new(session.to_owned()));
    }

    pub fn set_mode(
        &self,
        session: &str,
        mode: String,
    ) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(SetSessionModeRequest::new(session.to_owned(), mode))
            .block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    pub fn set_config(
        &self,
        session: &str,
        id: String,
        value: String,
    ) -> BoxFuture<'static, Result<Vec<ConfigChoice>, AcpError>> {
        let sent = self
            .cx
            .send_request(SetSessionConfigOptionRequest::new(
                session.to_owned(),
                id,
                SessionConfigOptionValue::value_id(value),
            ))
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(config(r.config_options))
        }
        .boxed()
    }

    /// `authenticate` with the method the user picked; never a secret.
    pub fn authenticate(&self, method: String) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(AuthenticateRequest::new(method))
            .block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    /// Completes when the agent closes its output (exit or crash).
    pub fn closed(&self) -> BoxFuture<'static, ()> {
        let cx = self.cx.clone();
        async move { cx.incoming_closed().await }.boxed()
    }
}

/// Pages of `session/list` read at most: enough for a history popover.
const LIST_PAGES: usize = 5;

/// Unix milliseconds of an ISO 8601 / RFC 3339 time such as
/// `2026-12-12T16:22:28.123Z` or `…+07:00`; `None` when it does not parse.
fn quota_pools(pools: Vec<agent_client_protocol::v1::schema::QuotaPool>) -> Vec<QuotaPool> {
    pools
        .into_iter()
        .map(|p| QuotaPool {
            label: p.label.filter(|l| !l.trim().is_empty()),
            meters: p
                .meters
                .into_iter()
                .map(|m| QuotaMeter {
                    label: m.label.filter(|l| !l.trim().is_empty()),
                    used_percent: m
                        .used_percent
                        .filter(|v| v.is_finite() && *v >= 0.)
                        .map(|v| v.round() as u32),
                    resets_at: m.resets_at.as_deref().and_then(iso_millis),
                })
                .collect(),
        })
        .collect()
}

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

fn login_method(method: AuthMethod) -> LoginMethod {
    match method {
        AuthMethod::Terminal(t) => LoginMethod {
            id: t.id.0.to_string(),
            name: t.name,
            description: t.description,
            terminal_args: Some(t.args),
        },
        AuthMethod::Agent(a) => LoginMethod {
            id: a.id.0.to_string(),
            name: a.name,
            description: a.description,
            terminal_args: None,
        },
        #[allow(unreachable_patterns)]
        _ => LoginMethod {
            id: String::new(),
            name: "Unknown".into(),
            description: None,
            terminal_args: None,
        },
    }
}

fn modes(state: SessionModeState) -> SessionModes {
    let mut available: Vec<ModeChoice> = state
        .available_modes
        .into_iter()
        .map(|m| {
            let id = m.id.0.to_string();
            ModeChoice {
                skips_permissions: ModeChoice::skips(&id, &m.name),
                id,
                name: m.name,
                description: m.description,
            }
        })
        .collect();
    // A mode that skips permissions is listed last (R6).
    available.sort_by_key(|m| m.skips_permissions);
    SessionModes {
        current: Some(state.current_mode_id.0.to_string()),
        available,
    }
}

/// The select options of the agent's configuration; booleans are not drawn.
fn config(options: Vec<SessionConfigOption>) -> Vec<ConfigChoice> {
    options
        .into_iter()
        .filter_map(|o| match o.kind {
            SessionConfigKind::Select(select) => {
                let values = match select.options {
                    SessionConfigSelectOptions::Ungrouped(list) => list,
                    SessionConfigSelectOptions::Grouped(groups) => {
                        groups.into_iter().flat_map(|g| g.options).collect()
                    }
                    #[allow(unreachable_patterns)]
                    _ => Vec::new(),
                };
                let id = o.id.0.to_string();
                let kind = match o.category {
                    Some(SessionConfigOptionCategory::Model) => ConfigKind::Model,
                    Some(SessionConfigOptionCategory::ThoughtLevel) => ConfigKind::Effort,
                    _ if id == "model" => ConfigKind::Model,
                    _ => ConfigKind::Other,
                };
                Some(ConfigChoice {
                    id,
                    name: o.name,
                    kind,
                    current: select.current_value.0.to_string(),
                    values: values
                        .into_iter()
                        .map(|v| ConfigValue {
                            value: v.value.0.to_string(),
                            name: v.name,
                            description: v.description,
                        })
                        .collect(),
                })
            }
            _ => None,
        })
        .collect()
}

/// A prompt part as a protocol content block; images are base64-encoded.
fn content_block(part: PromptPart) -> ContentBlock {
    use base64::Engine as _;
    match part {
        PromptPart::Text(text) => ContentBlock::Text(TextContent::new(text)),
        PromptPart::Image { mime, data } => ContentBlock::Image(ImageContent::new(
            base64::engine::general_purpose::STANDARD.encode(&*data),
            mime,
        )),
        PromptPart::Link {
            uri,
            name,
            mime,
            size,
        } => ContentBlock::ResourceLink(
            ResourceLink::new(name, uri)
                .mime_type(mime)
                .size(size.map(|s| s as i64)),
        ),
        PromptPart::Embedded { uri, mime, text } => ContentBlock::Resource(EmbeddedResource::new(
            EmbeddedResourceResource::TextResourceContents(
                TextResourceContents::new(text, uri).mime_type(mime),
            ),
        )),
    }
}

fn text_of(block: ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text(t) => Some(t.text),
        _ => None,
    }
}

/// A content block Coris does not draw becomes a one-line placeholder (R8).
fn placeholder(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Image(_) => "[image]".into(),
        ContentBlock::Audio(_) => "[audio]".into(),
        ContentBlock::ResourceLink(link) => format!("[{}]", link.name),
        ContentBlock::Resource(_) => "[resource]".into(),
        _ => "[content]".into(),
    }
}

/// Every v1 update Coris uses, in its own terms; unknown kinds are dropped.
fn convert_update(update: SessionUpdate) -> Option<AgentUpdate> {
    let chunk_text = |block: ContentBlock| {
        let fallback = placeholder(&block);
        text_of(block).unwrap_or(fallback)
    };
    Some(match update {
        SessionUpdate::UserMessageChunk(c) => AgentUpdate::Conversation(Update::UserChunk {
            text: chunk_text(c.content),
            message_id: c.message_id.map(|m| m.0.to_string()),
        }),
        // Claude Code's word that MCP servers failed: a notice, not text (`052` R5).
        SessionUpdate::AgentMessageChunk(c)
            if c.meta
                .as_ref()
                .and_then(|m| m.get("claudeCode")?.get("kind")?.as_str())
                == Some("mcpServerStatus") =>
        {
            let code = c.meta.as_ref()?.get("claudeCode")?.clone();
            let text = text_of(c.content).unwrap_or_default();
            AgentUpdate::McpNotice(crate::mcp::session::parse_notice(&code, &text)?)
        }
        // A sub-agent's message, marked as Claude Code marks it (`037`).
        SessionUpdate::AgentMessageChunk(c) => match claude_code_meta(c.meta.as_ref()).1 {
            Some(id) => AgentUpdate::Conversation(Update::SubagentChunk {
                id,
                text: chunk_text(c.content),
                message_id: c.message_id.map(|m| m.0.to_string()),
            }),
            None => AgentUpdate::Conversation(Update::AgentChunk {
                text: chunk_text(c.content),
                message_id: c.message_id.map(|m| m.0.to_string()),
            }),
        },
        SessionUpdate::AgentThoughtChunk(c) if claude_code_meta(c.meta.as_ref()).1.is_some() => {
            return None;
        }
        SessionUpdate::AgentThoughtChunk(c) => AgentUpdate::Conversation(Update::ThoughtChunk {
            text: chunk_text(c.content),
            message_id: c.message_id.map(|m| m.0.to_string()),
        }),
        SessionUpdate::ToolCall(t) => {
            let mut fields = tool_fields(
                t.tool_call_id.0.to_string(),
                agent_client_protocol::v1::schema::ToolCallUpdateFields::new()
                    .kind(t.kind)
                    .status(t.status)
                    .title(t.title)
                    .content(t.content)
                    .locations(t.locations)
                    .raw_input(t.raw_input),
                t.meta.as_ref(),
            );
            // A full tool call carries every field, even empty ones.
            fields.output.get_or_insert_with(Vec::new);
            fields.diffs.get_or_insert_with(Vec::new);
            AgentUpdate::Conversation(Update::ToolCall(fields))
        }
        SessionUpdate::ToolCallUpdate(u) => AgentUpdate::Conversation(Update::ToolCallUpdate(
            tool_fields(u.tool_call_id.0.to_string(), u.fields, u.meta.as_ref()),
        )),
        SessionUpdate::Plan(p) => AgentUpdate::Conversation(Update::Plan(plan_items(p.entries))),
        SessionUpdate::PlanUpdate(p) => match p.plan {
            PlanUpdateContent::Items(items) => {
                AgentUpdate::Conversation(Update::Plan(plan_items(items.entries)))
            }
            PlanUpdateContent::Markdown(plan) => AgentUpdate::Conversation(Update::PlanText {
                id: plan.plan_id.0.to_string(),
                text: plan.content,
            }),
            _ => return None,
        },
        SessionUpdate::PlanRemoved(p) => AgentUpdate::Conversation(Update::PlanRemoved {
            id: p.plan_id.0.to_string(),
        }),
        SessionUpdate::CurrentModeUpdate(m) => AgentUpdate::Mode(m.current_mode_id.0.to_string()),
        SessionUpdate::ConfigOptionUpdate(c) => AgentUpdate::Config(config(c.config_options)),
        SessionUpdate::UsageUpdate(u) => AgentUpdate::Usage {
            context: (u.used, u.size),
            cost: u.cost.map(|c| (c.amount, c.currency)),
        },
        SessionUpdate::CursorUpdate(c) => AgentUpdate::Conversation(Update::Cursor {
            id: c.cursor_id.0.to_string(),
            anchor: c.anchor.and_then(cursor_anchor),
            fork: match &c.capabilities {
                MaybeUndefined::Value(caps) => Some(caps.fork.is_some()),
                MaybeUndefined::Null => Some(false),
                MaybeUndefined::Undefined => None,
            },
            rewind: match &c.capabilities {
                MaybeUndefined::Value(caps) => Some(caps.rewind.is_some()),
                MaybeUndefined::Null => Some(false),
                MaybeUndefined::Undefined => None,
            },
        }),
        SessionUpdate::SessionRewound(r) => AgentUpdate::Rewound(r.cursor_id.0.to_string()),
        SessionUpdate::CompactionUpdate(c) => AgentUpdate::Conversation(Update::Compaction {
            id: c.compaction_id.0.to_string(),
            status: match c.status {
                AcpCompactionStatus::InProgress => CompactionStatus::InProgress,
                AcpCompactionStatus::Completed => CompactionStatus::Completed,
                AcpCompactionStatus::Failed => CompactionStatus::Failed,
                AcpCompactionStatus::Cancelled => CompactionStatus::Cancelled,
                _ => return None,
            },
            summary: match c.summary {
                MaybeUndefined::Value(blocks) => {
                    Some(blocks.into_iter().filter_map(text_of).collect::<String>())
                }
                MaybeUndefined::Null => Some(String::new()),
                MaybeUndefined::Undefined => None,
            },
            before: None,
            after: None,
        }),
        SessionUpdate::CompactionSummaryChunk(c) => {
            AgentUpdate::Conversation(Update::CompactionChunk {
                id: c.compaction_id.0.to_string(),
                text: chunk_text(c.content),
            })
        }
        SessionUpdate::SessionInfoUpdate(u) => match u.title {
            MaybeUndefined::Value(t) if !t.trim().is_empty() => AgentUpdate::Title(t.trim().into()),
            _ => return None,
        },
        SessionUpdate::AvailableCommandsUpdate(u) => AgentUpdate::Commands(
            u.available_commands
                .into_iter()
                .map(|c| SlashCommand {
                    name: c.name.trim_start_matches('/').to_owned(),
                    description: c.description,
                    hint: c.input.and_then(|i| match i {
                        AvailableCommandInput::Unstructured(u) => Some(u.hint),
                        _ => None,
                    }),
                })
                .collect(),
        ),
        SessionUpdate::SubagentUpdate(u) => {
            let text = |v: MaybeUndefined<String>| match v {
                MaybeUndefined::Value(t) => Some(t.trim().to_owned()),
                MaybeUndefined::Null => Some(String::new()),
                MaybeUndefined::Undefined => None,
            };
            let (state, error) = match u.state {
                MaybeUndefined::Value(state) => subagent_state(state),
                MaybeUndefined::Null => (Some(SubagentState::Unknown), None),
                MaybeUndefined::Undefined => (None, None),
            };
            AgentUpdate::Subagent(Box::new(SubagentPatch {
                id: u.session_id.0.to_string(),
                parent: None,
                task: text(u.title),
                kind: text(u.description),
                state,
                error,
                cancel: match u.capabilities {
                    MaybeUndefined::Value(caps) => Some(caps.cancel.is_some()),
                    MaybeUndefined::Null => Some(false),
                    MaybeUndefined::Undefined => None,
                },
            }))
        }
        SessionUpdate::SessionMessage(m) => {
            let id = |v: MaybeUndefined<agent_client_protocol::v1::schema::SessionId>| match v {
                MaybeUndefined::Value(id) => Some(id.0.to_string()),
                _ => None,
            };
            let MaybeUndefined::Value(content) = m.content else {
                return None;
            };
            AgentUpdate::Message {
                sender: id(m.sender_session_id),
                recipient: id(m.recipient_session_id),
                text: content.into_iter().filter_map(text_of).collect(),
            }
        }
        SessionUpdate::PromptSuggestionsUpdate(u) => AgentUpdate::Suggestion(suggestion(u)),
        _ => return None,
    })
}

/// The first suggestion made of text alone, its blocks joined; `None` when
/// there is none or it is blank (`059` R3).
fn suggestion(update: PromptSuggestionsUpdate) -> Option<String> {
    update
        .suggestions
        .into_iter()
        .find(|s| s.prompt.iter().all(|b| matches!(b, ContentBlock::Text(_))))
        .map(|s| s.prompt.into_iter().filter_map(text_of).collect::<String>())
        .filter(|text| !text.trim().is_empty())
}

/// A child's reported state, and its error when it failed.
fn subagent_state(state: StateUpdate) -> (Option<SubagentState>, Option<String>) {
    use agent_client_protocol::v1::schema::IdleStopReason;
    match state {
        StateUpdate::Running(_) => (Some(SubagentState::Running), None),
        StateUpdate::RequiresAction(_) => (Some(SubagentState::Waiting), None),
        StateUpdate::Unknown(_) => (Some(SubagentState::Unknown), None),
        StateUpdate::Idle(idle) => match idle.stop_reason {
            Some(IdleStopReason::Cancelled) => (Some(SubagentState::Stopped), None),
            Some(IdleStopReason::Error(e)) => (
                Some(SubagentState::Failed),
                e.error.map(|e| e.message).filter(|m| !m.is_empty()),
            ),
            _ => (Some(SubagentState::Done), None),
        },
        _ => (None, None),
    }
}

/// Where a cursor lies, in Coris's terms. A cursor Coris cannot place (an
/// unknown anchor, or a side other than the one it understands) is dropped
/// and never guessed at (research R5).
fn cursor_anchor(anchor: AcpCursorAnchor) -> Option<CursorAnchor> {
    let before = |p: &CursorAnchorPosition| matches!(p, CursorAnchorPosition::Before);
    let after = |p: &CursorAnchorPosition| matches!(p, CursorAnchorPosition::After);
    match anchor {
        AcpCursorAnchor::UserMessage(a) if before(&a.position) => {
            Some(CursorAnchor::BeforeUser(a.message_id.0.to_string()))
        }
        AcpCursorAnchor::AgentMessage(a) if after(&a.position) => Some(CursorAnchor::After(
            EntityRef::Agent(a.message_id.0.to_string()),
        )),
        AcpCursorAnchor::AgentThought(a) if after(&a.position) => Some(CursorAnchor::After(
            EntityRef::Thought(a.message_id.0.to_string()),
        )),
        AcpCursorAnchor::ToolCall(a) if after(&a.position) => Some(CursorAnchor::After(
            EntityRef::Tool(a.tool_call_id.0.to_string()),
        )),
        AcpCursorAnchor::Compaction(a) if after(&a.position) => Some(CursorAnchor::After(
            EntityRef::Compaction(a.compaction_id.0.to_string()),
        )),
        _ => None,
    }
}

fn plan_items(entries: Vec<PlanEntry>) -> Vec<PlanItem> {
    entries
        .into_iter()
        .map(|e| PlanItem {
            text: e.content,
            priority: serde_json::to_value(&e.priority)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            status: match e.status {
                PlanEntryStatus::Pending => PlanStatus::Pending,
                PlanEntryStatus::InProgress => PlanStatus::InProgress,
                _ => PlanStatus::Done,
            },
        })
        .collect()
}

/// A tool call's `_meta.claudeCode` (Claude Code's adapter): the tool's name
/// and, on a call a sub-agent made, the id of the sub-agent's call.
fn claude_code_meta(
    meta: Option<&serde_json::Map<String, serde_json::Value>>,
) -> (Option<String>, Option<String>) {
    let code = meta.and_then(|m| m.get("claudeCode"));
    let field = |key: &str| {
        code.and_then(|c| c.get(key))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    };
    (field("toolName"), field("parentToolUseId"))
}

fn tool_fields(
    id: String,
    f: agent_client_protocol::v1::schema::ToolCallUpdateFields,
    meta: Option<&serde_json::Map<String, serde_json::Value>>,
) -> ToolCallFields {
    let (tool_name, parent) = claude_code_meta(meta);
    // Claude Code's Agent (formerly Task) tool runs a sub-agent (`037`).
    let subagent = matches!(tool_name.as_deref(), Some("Agent" | "Task")).then(|| {
        let input = |key: &str| {
            f.raw_input
                .as_ref()
                .and_then(|i| i.get(key))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned()
        };
        Subagent {
            kind: input("subagent_type"),
            prompt: input("prompt"),
            task: input("description"),
            ..Subagent::default()
        }
    });
    let (output, diffs) = match f.content {
        Some(content) => {
            let mut output = Vec::new();
            let mut diffs = Vec::new();
            for c in content {
                match c {
                    ToolCallContent::Content(c) => {
                        let fallback = placeholder(&c.content);
                        output.push(text_of(c.content).unwrap_or(fallback));
                    }
                    ToolCallContent::Diff(d) => diffs.push(ProposedDiff {
                        path: d.path,
                        old_text: d.old_text,
                        new_text: d.new_text,
                    }),
                    _ => {}
                }
            }
            (Some(output), Some(diffs))
        }
        None => (None, None),
    };
    let command = f
        .raw_input
        .as_ref()
        .and_then(|input| match input.get("command")? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Array(parts) => Some(
                parts
                    .iter()
                    .filter_map(|p| p.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        });
    ToolCallFields {
        id,
        kind: f.kind.map(|k| match k {
            AcpToolKind::Read => ToolKind::Read,
            AcpToolKind::Edit => ToolKind::Edit,
            AcpToolKind::Delete => ToolKind::Delete,
            AcpToolKind::Move => ToolKind::Move,
            AcpToolKind::Search => ToolKind::Search,
            AcpToolKind::Execute => ToolKind::Run,
            AcpToolKind::Fetch => ToolKind::Fetch,
            AcpToolKind::Think => ToolKind::Think,
            _ => ToolKind::Other,
        }),
        title: f.title,
        status: f.status.map(|s| match s {
            ToolCallStatus::Pending => ToolStatus::Pending,
            ToolCallStatus::InProgress => ToolStatus::Running,
            ToolCallStatus::Completed => ToolStatus::Completed,
            _ => ToolStatus::Failed,
        }),
        line: f
            .locations
            .as_ref()
            .and_then(|l| l.first())
            .and_then(|l| l.line),
        locations: f.locations.map(|l| l.into_iter().map(|l| l.path).collect()),
        command,
        output,
        diffs,
        subagent,
        parent,
    }
}

fn permission_kind(r: &RequestPermissionRequest) -> PermissionKind {
    let has_diff = r
        .tool_call
        .fields
        .content
        .as_ref()
        .is_some_and(|c| c.iter().any(|c| matches!(c, ToolCallContent::Diff(_))));
    match r.tool_call.fields.kind {
        Some(AcpToolKind::SwitchMode) => PermissionKind::Plan,
        Some(AcpToolKind::Execute) => PermissionKind::Command,
        Some(AcpToolKind::Edit | AcpToolKind::Delete | AcpToolKind::Move) => PermissionKind::Edit,
        _ if has_diff => PermissionKind::Edit,
        Some(AcpToolKind::Read | AcpToolKind::Search) => PermissionKind::Read,
        Some(AcpToolKind::Fetch) => PermissionKind::Fetch,
        _ => PermissionKind::Other,
    }
}

/// The plan a request holds (`069` R1): its input's `plan`, else the text
/// of the call. `None` when it is blank.
fn plan_text(r: &RequestPermissionRequest) -> Option<String> {
    let fields = &r.tool_call.fields;
    let input = fields
        .raw_input
        .as_ref()
        .and_then(|input| input.get("plan")?.as_str())
        .map(str::to_owned);
    input
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            let texts: Vec<String> = fields
                .content
                .iter()
                .flatten()
                .filter_map(|c| match c {
                    ToolCallContent::Content(c) => text_of(c.content.clone()),
                    _ => None,
                })
                .collect();
            Some(texts.join("\n\n"))
        })
        .filter(|t| !t.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_update(json: serde_json::Value) -> ToolCallFields {
        let update: SessionUpdate = serde_json::from_value(json).unwrap();
        match convert_update(update) {
            Some(AgentUpdate::Conversation(Update::ToolCall(f) | Update::ToolCallUpdate(f))) => f,
            _ => panic!("a tool call"),
        }
    }

    fn convert(json: serde_json::Value) -> Option<AgentUpdate> {
        convert_update(serde_json::from_value(json).unwrap())
    }

    /// The line of the first location is kept for following (`030` R1).
    #[test]
    fn the_first_locations_line_is_kept() {
        let with = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t1",
            "title": "Read a.rs",
            "kind": "read",
            "locations": [{ "path": "/w/a.rs", "line": 10 }, { "path": "/w/b.rs", "line": 3 }],
        }));
        assert_eq!(
            with.locations,
            Some(vec!["/w/a.rs".into(), "/w/b.rs".into()])
        );
        assert_eq!(with.line, Some(10));
        let without = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t2",
            "title": "Read a.rs",
            "locations": [{ "path": "/w/a.rs" }],
        }));
        assert_eq!(without.line, None);
        let none = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "t2",
            "status": "completed",
        }));
        assert_eq!((none.locations, none.line), (None, None));
    }

    /// Off adds `promptSuggestions: false` beside the hidden tools (`059`).
    #[test]
    fn suggestions_off_joins_the_hidden_tools() {
        let launch = McpLaunch {
            tools_off: vec![("files".into(), "write".into())],
            ..McpLaunch::default()
        };
        let options = |launch: &McpLaunch, suggest| {
            let (_, meta) = mcp(launch, suggest);
            meta.unwrap()["claudeCode"].get("options").cloned()
        };
        assert_eq!(
            options(&launch, false).unwrap(),
            serde_json::json!({ "disallowedTools": ["mcp__files__write"], "promptSuggestions": false })
        );
        assert_eq!(
            options(&launch, true).unwrap(),
            serde_json::json!({ "disallowedTools": ["mcp__files__write"] })
        );
        assert_eq!(options(&McpLaunch::default(), true), None);
    }

    /// The first plain-text suggestion, else a withdrawal (`059` contract).
    #[test]
    fn the_first_plain_text_suggestion_is_used() {
        let read = |suggestions: serde_json::Value| match convert(serde_json::json!({
            "sessionUpdate": "prompt_suggestions_update",
            "suggestions": suggestions,
        })) {
            Some(AgentUpdate::Suggestion(text)) => text,
            _ => panic!("a suggestion"),
        };
        let text = |t: &str| serde_json::json!({ "type": "text", "text": t });
        let link =
            serde_json::json!({ "type": "resource_link", "name": "a.rs", "uri": "file:///a.rs" });
        assert_eq!(read(serde_json::json!([])), None);
        assert_eq!(
            read(
                serde_json::json!([{ "prompt": [text("Add a test")] }, { "prompt": [text("b")] }])
            ),
            Some("Add a test".into())
        );
        assert_eq!(
            read(serde_json::json!([{ "prompt": [link.clone()] }, { "prompt": [text("second")] }])),
            Some("second".into())
        );
        assert_eq!(
            read(serde_json::json!([{ "prompt": [text("Fix "), text("it\nnow")] }])),
            Some("Fix it\nnow".into())
        );
        assert_eq!(
            read(serde_json::json!([{ "prompt": [text("a"), link] }])),
            None
        );
        assert_eq!(
            read(serde_json::json!([{ "prompt": [text("  \n ")] }])),
            None
        );
    }

    /// A sub-agent's chunks, marked by Claude Code, are its own (`049`).
    #[test]
    fn a_sub_agents_chunks_are_its_own() {
        let meta = serde_json::json!({ "claudeCode": { "parentToolUseId": "toolu_1" } });
        let said = convert(serde_json::json!({
            "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "Found it" },
            "_meta": meta,
        }));
        assert!(matches!(
            said,
            Some(AgentUpdate::Conversation(Update::SubagentChunk { id, text, .. }))
                if id == "toolu_1" && text == "Found it"
        ));
        let thought = convert(serde_json::json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": { "type": "text", "text": "hmm" },
            "_meta": meta,
        }));
        assert!(thought.is_none());
    }

    /// A child session's report: its state, error and whether it can stop;
    /// an omitted field keeps what is known (`049`).
    #[test]
    fn subagent_updates_read_as_patches() {
        let patch = |json: serde_json::Value| match convert(json) {
            Some(AgentUpdate::Subagent(p)) => p,
            _ => panic!("a sub-agent"),
        };
        let first = patch(serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "c1",
            "title": "Find callers",
            "description": "Explore",
            "capabilities": { "cancel": {} },
            "state": { "state": "running" },
        }));
        assert_eq!(first.task.as_deref(), Some("Find callers"));
        assert_eq!(first.kind.as_deref(), Some("Explore"));
        assert_eq!(
            (first.state, first.cancel),
            (Some(SubagentState::Running), Some(true))
        );
        for (state, want) in [
            (
                serde_json::json!({ "state": "requires_action" }),
                SubagentState::Waiting,
            ),
            (
                serde_json::json!({ "state": "idle", "stopReason": "end_turn" }),
                SubagentState::Done,
            ),
            (
                serde_json::json!({ "state": "idle", "stopReason": "cancelled" }),
                SubagentState::Stopped,
            ),
            (
                serde_json::json!({ "state": "unknown" }),
                SubagentState::Unknown,
            ),
        ] {
            let p = patch(serde_json::json!({
                "sessionUpdate": "subagent_update", "sessionId": "c1", "state": state,
            }));
            assert_eq!((p.state, p.task, p.cancel), (Some(want), None, None));
        }
        let failed = patch(serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "c1",
            "capabilities": null,
            "state": {
                "state": "idle",
                "stopReason": "error",
                "error": { "code": -32603, "message": "Rate limited" },
            },
        }));
        assert_eq!(failed.state, Some(SubagentState::Failed));
        assert_eq!(failed.error.as_deref(), Some("Rate limited"));
        assert_eq!(failed.cancel, Some(false));
        let message = convert(serde_json::json!({
            "sessionUpdate": "session_message",
            "messageId": "toolu_1",
            "senderSessionId": "root",
            "recipientSessionId": "c1",
            "content": [{ "type": "text", "text": "List every caller" }],
        }));
        assert!(matches!(
            message,
            Some(AgentUpdate::Message { sender: Some(s), recipient: Some(r), text })
                if s == "root" && r == "c1" && text == "List every caller"
        ));
    }

    /// Claude Code's Agent tool is a sub-agent; a call it makes names it as
    /// its parent (`037`).
    #[test]
    fn claude_codes_agent_calls_read_as_sub_agents() {
        let agent = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "toolu_1",
            "title": "Map the parser",
            "kind": "think",
            "status": "in_progress",
            "rawInput": {
                "description": "Map the parser",
                "prompt": "Find where tokens are read",
                "subagent_type": "Explore"
            },
            "_meta": { "claudeCode": { "toolName": "Agent" } }
        }));
        assert_eq!(
            agent.subagent,
            Some(Subagent {
                kind: "Explore".into(),
                prompt: "Find where tokens are read".into(),
                task: "Map the parser".into(),
                ..Subagent::default()
            })
        );
        assert_eq!(agent.parent, None);
        let child = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "toolu_2",
            "title": "Read lexer.rs",
            "kind": "read",
            "_meta": { "claudeCode": { "toolName": "Read", "parentToolUseId": "toolu_1" } }
        }));
        assert_eq!(child.subagent, None);
        assert_eq!(child.parent.as_deref(), Some("toolu_1"));
        // Another agent's call, with no such `_meta`, is neither.
        let plain = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "x",
            "status": "completed"
        }));
        assert_eq!((plain.subagent, plain.parent), (None, None));
    }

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
