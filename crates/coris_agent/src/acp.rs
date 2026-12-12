//! The only module that names `agent_client_protocol` (Principle V): the
//! ACP v1 connection, the requests Coris sends, the agent's requests it
//! serves, and the conversion of every protocol type into Coris's own.
//!
//! A protocol upgrade touches this file alone. Nothing it exports carries an
//! SDK type: agent requests reach the driver as [`Incoming`] values whose
//! replies are plain closures.

use std::path::PathBuf;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthCapabilities, AuthMethod, AuthenticateRequest, CancelNotification, ClientCapabilities,
    ContentBlock, FileSystemCapabilities, InitializeRequest, LoadSessionRequest, NewSessionRequest,
    PermissionOptionKind as AcpOptionKind, PlanEntry, PlanEntryStatus, PlanUpdateContent,
    PromptRequest, ReadTextFileRequest, ReadTextFileResponse, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, ResumeSessionRequest,
    SelectedPermissionOutcome, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectOptions, SessionModeState, SessionNotification,
    SessionUpdate, SetSessionConfigOptionRequest, SetSessionModeRequest,
    StopReason as AcpStopReason, TextContent, ToolCallContent, ToolCallStatus,
    ToolKind as AcpToolKind, WriteTextFileRequest, WriteTextFileResponse,
};
use agent_client_protocol::{Agent, Client, Lines};
use futures::channel::mpsc;
use futures::future::BoxFuture;
use futures::{FutureExt as _, SinkExt as _};

use crate::conversation::{
    LoginMethod, PermissionKind, PermissionOption, PermissionOptionKind, PlanItem, PlanStatus,
    ProposedDiff, ToolCallFields, ToolKind, ToolStatus, Update,
};
use crate::process::Pipes;
use crate::{AgentError, ConfigChoice, ConfigKind, ConfigValue, ModeChoice, SessionModes};

/// What the agent offered in `initialize`.
#[derive(Debug, Clone, Default)]
pub(crate) struct AgentInfo {
    pub load_session: bool,
    pub resume_session: bool,
    pub login_methods: Vec<LoginMethod>,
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
#[derive(Debug, Clone)]
pub(crate) enum AgentUpdate {
    Conversation(Update),
    Mode(String),
    Config(Vec<ConfigChoice>),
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
        options: Vec<PermissionOption>,
        /// `Some(option id)` selects; `None` answers Cancelled.
        reply: Reply<Option<String>>,
        /// Completes when the agent sends `$/cancel_request` for it.
        cancelled: BoxFuture<'static, ()>,
    },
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
    let (updates, permissions, reads, writes) = (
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
        .on_receive_request(
            async move |r: RequestPermissionRequest, responder, _cx| {
                let cancellation = responder.cancellation();
                let kind = permission_kind(&r);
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
                let fields =
                    tool_fields(r.tool_call.tool_call_id.0.to_string(), r.tool_call.fields);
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
                    options,
                    reply,
                    cancelled: async move { cancellation.cancelled().await }.boxed(),
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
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
    pub async fn initialize(&self) -> Result<AgentInfo, AgentError> {
        let mut meta = serde_json::Map::new();
        meta.insert("terminal-auth".into(), serde_json::Value::Bool(true));
        let capabilities = ClientCapabilities::new()
            .fs(FileSystemCapabilities::new()
                .read_text_file(true)
                .write_text_file(true))
            .terminal(false)
            .auth(AuthCapabilities::new().terminal(true))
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
        let caps = response.agent_capabilities;
        Ok(AgentInfo {
            load_session: caps.load_session,
            resume_session: caps.session_capabilities.resume.is_some(),
            login_methods: response
                .auth_methods
                .into_iter()
                .map(login_method)
                .collect(),
        })
    }

    pub fn new_session(&self, cwd: PathBuf) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let sent = self
            .cx
            .send_request(NewSessionRequest::new(cwd))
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

    /// `session/load`: the agent replays the history, which the driver drops.
    pub fn load_session(
        &self,
        session: String,
        cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let sent = self
            .cx
            .send_request(LoadSessionRequest::new(session.clone(), cwd))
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
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let sent = self
            .cx
            .send_request(ResumeSessionRequest::new(session.clone(), cwd))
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

    /// `session/prompt` with the user's text, exactly as typed (R14).
    pub fn prompt(
        &self,
        session: &str,
        text: String,
    ) -> BoxFuture<'static, Result<StopReason, AcpError>> {
        let sent = self
            .cx
            .send_request(PromptRequest::new(
                session.to_owned(),
                vec![ContentBlock::Text(TextContent::new(text))],
            ))
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(match r.stop_reason {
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
            })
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
        SessionUpdate::AgentMessageChunk(c) => AgentUpdate::Conversation(Update::AgentChunk {
            text: chunk_text(c.content),
            message_id: c.message_id.map(|m| m.0.to_string()),
        }),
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
            );
            // A full tool call carries every field, even empty ones.
            fields.output.get_or_insert_with(Vec::new);
            fields.diffs.get_or_insert_with(Vec::new);
            AgentUpdate::Conversation(Update::ToolCall(fields))
        }
        SessionUpdate::ToolCallUpdate(u) => AgentUpdate::Conversation(Update::ToolCallUpdate(
            tool_fields(u.tool_call_id.0.to_string(), u.fields),
        )),
        SessionUpdate::Plan(p) => AgentUpdate::Conversation(Update::Plan(plan_items(p.entries))),
        SessionUpdate::PlanUpdate(p) => match p.plan {
            PlanUpdateContent::Items(items) => {
                AgentUpdate::Conversation(Update::Plan(plan_items(items.entries)))
            }
            _ => return None,
        },
        SessionUpdate::PlanRemoved(_) => AgentUpdate::Conversation(Update::PlanRemoved),
        SessionUpdate::CurrentModeUpdate(m) => AgentUpdate::Mode(m.current_mode_id.0.to_string()),
        SessionUpdate::ConfigOptionUpdate(c) => AgentUpdate::Config(config(c.config_options)),
        _ => return None,
    })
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

fn tool_fields(
    id: String,
    f: agent_client_protocol::v1::schema::ToolCallUpdateFields,
) -> ToolCallFields {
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
        locations: f.locations.map(|l| l.into_iter().map(|l| l.path).collect()),
        command,
        output,
        diffs,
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
        Some(AcpToolKind::Execute) => PermissionKind::Command,
        Some(AcpToolKind::Edit | AcpToolKind::Delete | AcpToolKind::Move) => PermissionKind::Edit,
        _ if has_diff => PermissionKind::Edit,
        _ => PermissionKind::Other,
    }
}
