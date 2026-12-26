//! ACP version 2, spoken with the built-in agents (`073` R1, R2, the
//! contract `acp-v2.md`): the only version whose sessions report background
//! work.
//!
//! Many payloads are the same JSON in both versions. Those are read as their
//! version 1 types ([`same`]) and take that path, so both versions draw the
//! same; what differs is mapped here.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::{MaybeUndefined, ProtocolVersion};
use agent_client_protocol::v1::schema as v1s;
use agent_client_protocol::v2::schema::{
    AuthAccount, AuthMethod, AuthState, AuthStatusRequest, AuthStatusUpdateNotification,
    AvailableCommand, BackgroundWork, CancelSessionNotification, CancelTerminalRequest,
    CancelToolCallRequest, ClientAuthCapabilities, ClientCapabilities, ClientSessionCapabilities,
    CloseSessionRequest, CompleteElicitationNotification, ContentBlock, CreateElicitationRequest,
    CreateElicitationResponse, DeleteSessionRequest, Diff, DiffChangeOperation, EnvVariable,
    ForkSessionRequest, HttpHeader, Implementation, InitializeRequest, ListSessionsRequest,
    LoginAuthRequest, LogoutAuthRequest, McpError, McpServer, McpServerAcp, McpServerHttp,
    McpServerStdio, MessageMcpNotification, MessageMcpRequest, MessageMcpResponse,
    NewSessionRequest, PermissionOptionKind as AcpOptionKind, PromptRequest,
    PromptSuggestionsCapabilities, QuotaStatusRequest, QuotaStatusUpdateNotification, ReplayFrom,
    ReplayFromStart, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    RequestPermissionSubject, ResumeSessionRequest, RewindSessionRequest,
    SelectedPermissionOutcome, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionRewindCapabilities, SessionUpdate,
    SetSessionConfigOptionRequest, StateUpdate, StopReason as AcpStopReason, SubagentUpdate,
    TerminalAuthCapabilities, TerminalExitStatus, TerminalUpdate, ToolCallContent, ToolCallStatus,
    ToolCallUpdate, UpdateSessionNotification, Usage,
};
use agent_client_protocol::v2::{ConnectionTo, InitializeOutcome};
use agent_client_protocol::{Agent, Client, Lines};
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::{FutureExt as _, SinkExt as _};

use super::*;
use crate::conversation::{PermissionOptionKind, ProposedDiff, ToolStatus};
use crate::mcp::{Launch, own};
use crate::{BackgroundTask, StoppedBy, TaskChange, TaskId, TaskKind, TaskOutput, TaskState};
use crate::{ModeChoice, SWITCH_ON};

/// What Claude Code first shows as the output of a command it sent to the
/// background; replaced once the command writes (`073` R9).
const PLACEHOLDER: &[u8] = b"Command running in background with ID: ";

/// A payload both versions send as the same JSON, as the other type.
fn same<T: serde::Serialize, U: serde::de::DeserializeOwned>(value: &T) -> Option<U> {
    serde_json::from_value(serde_json::to_value(value).ok()?).ok()
}

/// The client's side of one connection.
#[derive(Clone)]
pub(crate) struct Conn {
    cx: ConnectionTo<Agent>,
    incoming: mpsc::UnboundedSender<Incoming>,
    sessions: Sessions,
    /// The agent offers `_session/steering`.
    steering: Arc<std::sync::atomic::AtomicBool>,
}

type Sessions = Arc<Mutex<HashMap<String, Session>>>;

/// What the connection remembers of one agent session.
#[derive(Default)]
struct Session {
    /// Coris's prompt whose turn has not ended.
    open: Option<OpenPrompt>,
    /// Prompts sent into a running turn and not yet taken.
    steers: usize,
    running: bool,
    /// The running turn is not one Coris asked for.
    foreign: bool,
    /// A message Coris did not send came since the session was last idle.
    by_user: bool,
    /// The configuration option that is the session's mode.
    mode: Option<String>,
    /// Messages whose text has come, so a repeat of the whole is not added.
    said: HashSet<String>,
    /// Tool calls that show a terminal: their other output, and its id.
    shows: HashMap<String, (Vec<String>, String)>,
    terminals: HashMap<String, Terminal>,
    calls: HashMap<String, Call>,
    /// Listed as background work once: what they do is a task's. Whether
    /// each is a terminal, else a call.
    tasks: HashMap<String, bool>,
    /// Those of the last list.
    listed: HashSet<String>,
    /// Sub-agents of the last list.
    agents: usize,
}

struct OpenPrompt {
    /// The agent took it: the next end of a turn is its own.
    taken: bool,
    ended: oneshot::Sender<Result<Prompted, AcpError>>,
}

struct Terminal {
    started_at: u64,
    command: Option<String>,
    can_stop: bool,
    /// Held until the terminal is a task, which takes it.
    output: TaskOutput,
    end: Option<(TaskState, Option<String>)>,
}

impl Default for Terminal {
    fn default() -> Self {
        Terminal {
            started_at: crate::now_millis(),
            command: None,
            can_stop: false,
            output: TaskOutput::default(),
            end: None,
        }
    }
}

impl Terminal {
    /// As version 1 sends it: text with plain line feeds.
    fn text(&self) -> String {
        String::from_utf8_lossy(self.output.bytes()).replace("\r\n", "\n")
    }
}

/// What a tool call is, should it be listed as background work.
struct Call {
    started_at: u64,
    title: Option<String>,
    command: Option<String>,
    monitor: bool,
    can_stop: bool,
    text: Option<String>,
    end: Option<TaskState>,
}

impl Default for Call {
    fn default() -> Self {
        Call {
            started_at: crate::now_millis(),
            title: None,
            command: None,
            monitor: false,
            can_stop: false,
            text: None,
            end: None,
        }
    }
}

/// How a program ended (`073` R4).
fn exit(status: &TerminalExitStatus) -> (TaskState, Option<String>) {
    match (status.exit_code, &status.signal) {
        (_, Some(signal)) => (TaskState::Failed, Some(format!("signal {signal}"))),
        (Some(0), None) => (TaskState::Finished, None),
        (Some(code), None) => (TaskState::Failed, Some(format!("exit code {code}"))),
        (None, None) => (TaskState::Ended, None),
    }
}

/// `output` without the agent's note that the command went to the
/// background, when it is the last thing in it.
fn without_placeholder(output: &[u8]) -> &[u8] {
    let starts_line = |at: usize| at == 0 || output[at - 1] == b'\n';
    let at = (0..output.len())
        .rev()
        .find(|at| starts_line(*at) && output[*at..].starts_with(PLACEHOLDER));
    &output[..at.unwrap_or(output.len())]
}

fn decode(data: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap_or_default()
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
    let sessions = Sessions::default();
    let (tracked, conn_sessions) = (sessions.clone(), sessions);
    let (updates, permissions, quotas, accounts, questions, done, calls) = (
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
        incoming.clone(),
    );
    Client
        .v2()
        .name("coris")
        .on_receive_notification(
            async move |n: UpdateSessionNotification, _cx| {
                let id = n.session_id.0.to_string();
                let child = child_state(&n.update);
                let mut converted = Vec::new();
                {
                    let mut sessions = tracked.lock().expect("sessions lock");
                    let session = sessions.entry(id.clone()).or_default();
                    converted.extend(session.update(n.update).into_iter().map(|u| (&id, u)));
                    if let Some((child, state)) = &child {
                        let session = sessions.entry(child.clone()).or_default();
                        let changes = session.background(state);
                        converted.extend(changes.into_iter().map(|u| (child, u)));
                    }
                }
                for (session, update) in converted {
                    let _ = updates.unbounded_send(Incoming::Update {
                        session: session.clone(),
                        update,
                    });
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |n: QuotaStatusUpdateNotification, _cx| {
                if let Some(pools) = same(&n.pools) {
                    let _ = quotas.unbounded_send(Incoming::Quota(v1::quota_pools(pools)));
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |n: AuthStatusUpdateNotification, _cx| {
                let _ = accounts.unbounded_send(Incoming::Account(account(&n.state, &n.accounts)));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: RequestPermissionRequest, responder, _cx| {
                let cancellation = responder.cancellation();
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
                let reply: Reply<Option<String>> = Box::new(move |choice| {
                    let outcome = match choice {
                        Some(id) => {
                            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id))
                        }
                        None => RequestPermissionOutcome::Cancelled(Default::default()),
                    };
                    let _ = responder.respond(RequestPermissionResponse::new(outcome));
                });
                let session = r.session_id.0.to_string();
                let (tool_call, kind, plan) = permission(r);
                let _ = permissions.unbounded_send(Incoming::Permission {
                    session,
                    tool_call,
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
                let respond = move |reply| {
                    let response: Option<CreateElicitationResponse> =
                        same(&question::response(reply));
                    let _ = match response {
                        Some(response) => responder.respond(response),
                        None => responder
                            .respond_with_error(agent_client_protocol::Error::internal_error()),
                    };
                };
                match same(&r).and_then(|r: v1s::CreateElicitationRequest| question::request(&r)) {
                    Some((session, request)) => {
                        let _ = questions.unbounded_send(Incoming::Question {
                            session,
                            request,
                            reply: Box::new(respond),
                            cancelled: async move { cancellation.cancelled().await }.boxed(),
                        });
                    }
                    // Outside a session, or a kind Coris does not know.
                    None => respond(crate::FormReply::Decline),
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |r: MessageMcpRequest, responder, cx| {
                if r.method == own::CALL {
                    // Without one the agent gives up while the user reads
                    // (`089` R3).
                    let waits = MessageMcpNotification::new(
                        r.server_id.clone(),
                        r.request_id.clone(),
                        "notifications/message",
                    );
                    let _ = cx.send_notification(waits.params(own::waits()));
                }
                let cancellation = responder.cancellation();
                let _ = calls.unbounded_send(Incoming::Mcp {
                    server: r.server_id.0.to_string(),
                    tool_call: r.tool_call_id.map(|id| id.0.to_string()),
                    method: r.method,
                    params: r.params.map(Into::into).unwrap_or_default(),
                    reply: Box::new(move |result| {
                        let _ = responder.respond(match result {
                            Ok(result) => MessageMcpResponse::success(result),
                            Err((code, text)) => {
                                MessageMcpResponse::error(McpError::new(code, text))
                            }
                        });
                    }),
                    cancelled: async move { cancellation.cancelled().await }.boxed(),
                });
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
        .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
            let conn = Conn {
                cx,
                incoming,
                sessions: conn_sessions,
                steering: Arc::default(),
            };
            Ok(main(conn).await)
        })
        .await
        .map_err(acp_error)
}

impl Conn {
    fn with<T>(&self, session: &str, f: impl FnOnce(&mut Session) -> T) -> T {
        with(&self.sessions, session, f)
    }

    pub async fn initialize(&self, suggest: bool) -> Result<Initialized, AgentError> {
        let mut meta = serde_json::Map::new();
        meta.insert("terminal-auth".into(), serde_json::Value::Bool(true));
        // Sub-agents, compaction and cursors come to every client.
        let mut session = ClientSessionCapabilities::new().rewind(SessionRewindCapabilities::new());
        if suggest {
            session = session.prompt_suggestions(PromptSuggestionsCapabilities::new());
        }
        let mut capabilities = ClientCapabilities::new()
            .auth(ClientAuthCapabilities::new().terminal(TerminalAuthCapabilities::new()))
            .session(session)
            .meta(meta);
        capabilities.elicitation = same(&question::capabilities());
        let request = InitializeRequest::new(
            ProtocolVersion::V2,
            Implementation::new("coris", env!("CARGO_PKG_VERSION")),
        )
        .capabilities(capabilities);
        let outcome = self.cx.send_initialize(request).block_task().await;
        let response = match outcome {
            Ok(InitializeOutcome::Initialized(response)) => response,
            Ok(_) => return Ok(Initialized::OnlyV1),
            Err(e) => {
                let e = acp_error(e);
                return Err(match unsupported_version(&e.message) {
                    Some(version) => AgentError::UnsupportedProtocol(version),
                    None => AgentError::Protocol(e.message),
                });
            }
        };
        let steering = response
            .meta
            .as_ref()
            .and_then(|m| m.get("steering")?.get("supported")?.as_bool())
            .unwrap_or(false);
        self.steering
            .store(steering, std::sync::atomic::Ordering::Relaxed);
        let caps = response.capabilities;
        let session = caps.session.unwrap_or_default();
        let prompt = session.prompt.unwrap_or_default();
        Ok(Initialized::Ready(AgentInfo {
            reports_turns: true,
            prompt: PromptCaps {
                image: prompt.image.is_some(),
                embedded_context: prompt.embedded_context.is_some(),
            },
            fork: session.fork.is_some(),
            folders: session.additional_directories.is_some(),
            delete: session.delete.is_some(),
            // Every agent of this version has these.
            close: true,
            load_session: true,
            resume_session: true,
            list_sessions: true,
            // A prompt during a turn joins it.
            steering: true,
            mcp_stdio: (session.mcp.as_ref()).is_some_and(|m| m.stdio.is_some()),
            mcp_acp: (session.mcp.as_ref()).is_some_and(|m| m.acp.is_some()),
            mcp_http: session.mcp.is_some_and(|m| m.http.is_some()),
            // This version has no such transport (`051`).
            mcp_sse: false,
            quota: caps.quota.is_some(),
            account: caps.auth.is_some_and(|a| a.status.is_some()),
            // This version has it with every login.
            logout: !response.auth_methods.is_empty(),
            login_methods: response
                .auth_methods
                .into_iter()
                .map(login_method)
                .collect(),
        }))
    }

    /// The answer to a request that opened a session: its commands are sent
    /// as an update, the mode's option becomes the modes.
    fn opened(
        &self,
        session_id: String,
        options: Vec<SessionConfigOption>,
        commands: Vec<AvailableCommand>,
    ) -> Opened {
        let modes = modes(&options);
        self.with(&session_id, |s| s.mode = mode_option(&options));
        if !commands.is_empty()
            && let Some(update) = v1_update(&serde_json::json!({
                "sessionUpdate": "available_commands_update",
                "availableCommands": commands,
            }))
        {
            let _ = self.incoming.unbounded_send(Incoming::Update {
                session: session_id.clone(),
                update,
            });
        }
        let config = (!options.is_empty()).then(|| config(&options));
        Opened {
            session_id,
            modes,
            config,
        }
    }

    pub fn new_session(
        &self,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        self.clear_session(None, at, launch, suggest)
    }

    pub fn clear_session(
        &self,
        old: Option<String>,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let conn = self.clone();
        let request = NewSessionRequest::new(at.cwd)
            .additional_directories(at.folders)
            .mcp_servers(servers(launch))
            .meta(meta(launch, suggest));
        async move {
            if let Some(old) = old {
                conn.close_and_delete(old, true, false).await;
            }
            let r = conn
                .cx
                .send_request(request)
                .block_task()
                .await
                .map_err(acp_error)?;
            let id = r.session_id.0.to_string();
            Ok(conn.opened(id, r.config_options, r.available_commands))
        }
        .boxed()
    }

    pub fn fork_session(
        &self,
        session: String,
        cursor: Option<String>,
        at: Workdirs,
        mode: Option<String>,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let conn = self.clone();
        let mut request = ForkSessionRequest::new(session, at.cwd)
            .additional_directories(at.folders)
            .mcp_servers(servers(launch))
            .meta(meta(launch, suggest));
        if let Some(cursor) = cursor {
            request.cursor_id = Some(agent_client_protocol::v2::schema::CursorId::new(cursor));
        }
        async move {
            let r = conn
                .cx
                .send_request(request)
                .block_task()
                .await
                .map_err(acp_error)?;
            let id = r.session_id.0.to_string();
            let mut opened = conn.opened(id.clone(), r.config_options, r.available_commands);
            if let Some(mode) = mode {
                if let Err(e) = conn.set_mode(&id, mode.clone()).await {
                    conn.close_and_delete(id, true, false).await;
                    return Err(e);
                }
                if let Some(modes) = &mut opened.modes {
                    modes.current = Some(mode);
                }
            }
            Ok(opened)
        }
        .boxed()
    }

    pub fn close_and_delete(
        &self,
        session: String,
        close: bool,
        delete: bool,
    ) -> BoxFuture<'static, ()> {
        let (cx, sessions) = (self.cx.clone(), self.sessions.clone());
        async move {
            if close {
                let _ = cx
                    .send_request(CloseSessionRequest::new(session.clone()))
                    .block_task()
                    .await;
            }
            if delete {
                let _ = cx
                    .send_request(DeleteSessionRequest::new(session.clone()))
                    .block_task()
                    .await;
            }
            sessions.lock().expect("sessions lock").remove(&session);
        }
        .boxed()
    }

    fn reopen(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
        replay: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let conn = self.clone();
        let mut request = ResumeSessionRequest::new(session.clone(), at.cwd)
            .additional_directories(at.folders)
            .mcp_servers(servers(launch))
            .meta(meta(launch, suggest));
        if replay {
            request.replay_from = Some(ReplayFrom::Start(ReplayFromStart::new()));
        }
        let sent = self.cx.send_request(request).block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(conn.opened(session, r.config_options, r.available_commands))
        }
        .boxed()
    }

    pub fn load_session(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        self.reopen(session, at, launch, suggest, true)
    }

    pub fn resume_session(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        self.reopen(session, at, launch, suggest, false)
    }

    pub fn rewind(
        &self,
        session: &str,
        cursor: String,
    ) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(RewindSessionRequest::new(session.to_owned(), cursor))
            .block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    /// `_session/steering` when the agent has it, else a prompt, which this
    /// version lets join the running turn.
    pub fn steer(
        &self,
        session: &str,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'static, Result<Steered, AcpError>> {
        let blocks = blocks(parts);
        if self.steering.load(std::sync::atomic::Ordering::Relaxed) {
            let message = agent_client_protocol::UntypedMessage::new(
                "_session/steering",
                serde_json::json!({
                    "sessionId": session,
                    "prompt": blocks,
                    "_meta": { "steering": { "idleBehavior": "promptRequired" } },
                }),
            );
            let sent = message.map(|m| self.cx.send_request(m).block_task());
            return async move {
                let answer = sent.map_err(acp_error)?.await.map_err(acp_error)?;
                Ok(match answer.get("result").and_then(|r| r.as_str()) {
                    Some("promptRequired") => Steered::PromptRequired,
                    _ => Steered::Injected,
                })
            }
            .boxed();
        }
        let running = self.with(session, |s| {
            s.steers += usize::from(s.running);
            s.running
        });
        if !running {
            return async { Ok(Steered::PromptRequired) }.boxed();
        }
        let (sessions, id) = (self.sessions.clone(), session.to_owned());
        let sent = self
            .cx
            .send_request(PromptRequest::new(session.to_owned(), blocks))
            .block_task();
        async move {
            let answer = sent.await;
            with(&sessions, &id, |s| s.steers = s.steers.saturating_sub(1));
            answer.map(|_| Steered::Injected).map_err(acp_error)
        }
        .boxed()
    }

    /// The answer to `session/prompt` only says that the agent took it; the
    /// turn's end comes as a `state_update`.
    pub fn prompt(
        &self,
        session: &str,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'static, Result<Prompted, AcpError>> {
        let (ended, end) = oneshot::channel();
        self.with(session, |s| {
            s.open = Some(OpenPrompt {
                taken: false,
                ended,
            });
        });
        let (sessions, id) = (self.sessions.clone(), session.to_owned());
        // Ordered: the answer is read before the updates that follow it.
        let sent = self
            .cx
            .send_request(PromptRequest::new(session.to_owned(), blocks(parts)))
            .on_receiving_result(async move |answer| {
                with(&sessions, &id, |s| match answer {
                    Ok(_) => s.taken(),
                    Err(e) => s.finish(Err(acp_error(e))),
                });
                Ok(())
            });
        async move {
            sent.map_err(acp_error)?;
            // Dropped without an end: the connection closed.
            end.await.unwrap_or_else(|_| {
                Err(AcpError {
                    code: 0,
                    message: "the connection closed".into(),
                    closed: true,
                })
            })
        }
        .boxed()
    }

    pub fn quota_status(&self) -> BoxFuture<'static, Result<Vec<QuotaPool>, AcpError>> {
        let sent = self.cx.send_request(QuotaStatusRequest::new()).block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(same(&r.pools).map(v1::quota_pools).unwrap_or_default())
        }
        .boxed()
    }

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
                    cwd: s.cwd.into_inner(),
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
            .send_notification(CancelSessionNotification::new(session.to_owned()));
    }

    pub fn stop_task(&self, session: &str, task: &str) -> BoxFuture<'static, Result<(), AcpError>> {
        let terminal = self.with(session, |s| s.is_task(task, true));
        let (session, task) = (session.to_owned(), task.to_owned());
        if terminal {
            let request = CancelTerminalRequest::new(session, task);
            let sent = self.cx.send_request(request).block_task();
            async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
        } else {
            let request = CancelToolCallRequest::new(session, task);
            let sent = self.cx.send_request(request).block_task();
            async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
        }
    }

    pub fn set_mode(
        &self,
        session: &str,
        mode: String,
    ) -> BoxFuture<'static, Result<(), AcpError>> {
        let option = self
            .with(session, |s| s.mode.clone())
            .unwrap_or_else(|| "mode".into());
        let set = self.set_config(session, option, mode, false);
        async move { set.await.map(|_| ()) }.boxed()
    }

    pub fn set_config(
        &self,
        session: &str,
        id: String,
        value: String,
        switch: bool,
    ) -> BoxFuture<'static, Result<Vec<ConfigChoice>, AcpError>> {
        let value = if switch {
            SessionConfigOptionValue::boolean(value == SWITCH_ON)
        } else {
            SessionConfigOptionValue::id(value)
        };
        let sent = self
            .cx
            .send_request(SetSessionConfigOptionRequest::new(
                session.to_owned(),
                id,
                value,
            ))
            .block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(config(&r.config_options))
        }
        .boxed()
    }

    pub fn authenticate(&self, method: String) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(LoginAuthRequest::new(method))
            .block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    pub fn auth_status(&self) -> BoxFuture<'static, Result<AccountState, AcpError>> {
        let sent = self.cx.send_request(AuthStatusRequest::new()).block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(account(&r.state, &r.accounts))
        }
        .boxed()
    }

    pub fn logout(&self) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self.cx.send_request(LogoutAuthRequest::new()).block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    pub fn closed(&self) -> BoxFuture<'static, ()> {
        let cx = self.cx.clone();
        async move { cx.incoming_closed().await }.boxed()
    }
}

fn with<T>(sessions: &Sessions, session: &str, f: impl FnOnce(&mut Session) -> T) -> T {
    f(sessions
        .lock()
        .expect("sessions lock")
        .entry(session.to_owned())
        .or_default())
}

impl Session {
    /// The agent took Coris's prompt.
    fn taken(&mut self) {
        if let Some(open) = &mut self.open {
            open.taken = true;
        }
    }

    fn finish(&mut self, end: Result<Prompted, AcpError>) {
        if let Some(open) = self.open.take() {
            let _ = open.ended.send(end);
        }
    }

    /// Every update Coris uses, in its own terms; unknown ones are dropped.
    fn update(&mut self, update: SessionUpdate) -> Vec<AgentUpdate> {
        let one = |update: Option<AgentUpdate>| update.into_iter().collect();
        match update {
            SessionUpdate::UserMessage(m) => {
                let id = m.message_id.0.to_string();
                let heard = self.user_spoke();
                let update = self.whole(id, m.content, |text, message_id| Update::UserChunk {
                    text,
                    message_id,
                });
                one(update.filter(|_| heard))
            }
            SessionUpdate::UserMessageChunk(c) => {
                let heard = self.user_spoke();
                self.said.insert(c.message_id.0.to_string());
                one(shared(&SessionUpdate::UserMessageChunk(c)).filter(|_| heard))
            }
            SessionUpdate::AgentMessage(m) => {
                let id = m.message_id.0.to_string();
                one(
                    self.whole(id, m.content, |text, message_id| Update::AgentChunk {
                        text,
                        message_id,
                    }),
                )
            }
            SessionUpdate::AgentThought(m) => {
                let id = m.message_id.0.to_string();
                one(
                    self.whole(id, m.content, |text, message_id| Update::ThoughtChunk {
                        text,
                        message_id,
                    }),
                )
            }
            SessionUpdate::AgentMessageChunk(c) => {
                self.said.insert(c.message_id.0.to_string());
                one(shared(&SessionUpdate::AgentMessageChunk(c)))
            }
            SessionUpdate::AgentThoughtChunk(c) => {
                self.said.insert(c.message_id.0.to_string());
                one(shared(&SessionUpdate::AgentThoughtChunk(c)))
            }
            SessionUpdate::StateUpdate(state) => {
                // First, so the end of a turn is read with what goes on.
                let mut updates = self.background(&state);
                updates.extend(self.state(state));
                updates
            }
            SessionUpdate::ReplayComplete(_) => {
                self.by_user = false;
                Vec::new()
            }
            SessionUpdate::ToolCallUpdate(t) => {
                let mut tasks = self.call(&t);
                let (mut fields, terminal) = tool_fields(t);
                if let Some(output) = &mut fields.output {
                    match terminal {
                        Some(terminal) => {
                            self.shows
                                .insert(fields.id.clone(), (output.clone(), terminal.clone()));
                            output.extend(self.terminal_text(&terminal));
                        }
                        None => {
                            self.shows.remove(&fields.id);
                        }
                    }
                }
                tasks.insert(0, AgentUpdate::Conversation(Update::ToolCallUpdate(fields)));
                tasks
            }
            SessionUpdate::TerminalUpdate(t) => self.terminal(t),
            SessionUpdate::TerminalOutputChunk(c) => {
                self.output(c.terminal_id.0.to_string(), decode(&c.data), false)
            }
            SessionUpdate::ConfigOptionUpdate(c) => {
                if let Some(option) = mode_option(&c.config_options) {
                    self.mode = Some(option);
                }
                let mode = modes(&c.config_options).and_then(|m| m.current);
                std::iter::once(AgentUpdate::Config(config(&c.config_options)))
                    .chain(mode.map(AgentUpdate::Mode))
                    .collect()
            }
            // Without both figures there is nothing to draw.
            SessionUpdate::UsageUpdate(u) => one(match (u.used, u.size) {
                (MaybeUndefined::Value(used), MaybeUndefined::Value(size)) => {
                    Some(AgentUpdate::Usage {
                        context: (used, size),
                        cost: u.cost.take().map(|c| (c.amount, c.currency)),
                    })
                }
                _ => None,
            }),
            // The same JSON in both versions.
            update => one(shared(&update)),
        }
    }

    /// A message of the user arrived. While a prompt of Coris waits to be
    /// taken it is that prompt. False when the message is one that was sent
    /// into a turn and came after its end: it is in the transcript already.
    fn user_spoke(&mut self) -> bool {
        if self.open.as_ref().is_some_and(|o| !o.taken) {
            self.taken();
            return true;
        }
        self.by_user = true;
        self.steers == 0 || self.running
    }

    /// A whole message; one whose text came in chunks is not said twice.
    fn whole(
        &mut self,
        id: String,
        content: MaybeUndefined<Vec<ContentBlock>>,
        update: impl FnOnce(String, Option<String>) -> Update,
    ) -> Option<AgentUpdate> {
        let text: String = content.take()?.iter().map(text_or_placeholder).collect();
        if text.is_empty() || !self.said.insert(id.clone()) {
            return None;
        }
        Some(AgentUpdate::Conversation(update(text, Some(id))))
    }

    fn state(&mut self, state: StateUpdate) -> Vec<AgentUpdate> {
        match state {
            StateUpdate::Running(_) | StateUpdate::RequiresAction(_) => {
                let started = !std::mem::replace(&mut self.running, true);
                if started && self.open.is_none() {
                    self.foreign = true;
                    return vec![AgentUpdate::Turn(TurnChange::Started {
                        by_user: self.by_user,
                    })];
                }
            }
            StateUpdate::Idle(idle) => {
                self.running = false;
                self.by_user = false;
                let foreign = std::mem::take(&mut self.foreign);
                // Repeated without a reason when only the background changed:
                // never the end of a prompt.
                let Some(reason) = idle.stop_reason else {
                    return foreign
                        .then(|| {
                            let end = ended(AcpStopReason::EndTurn, None);
                            AgentUpdate::Turn(TurnChange::Ended(end))
                        })
                        .into_iter()
                        .collect();
                };
                let end = ended(reason, idle.usage.map(|u| *u));
                // A prompt not yet taken waits for a later turn.
                if self.open.as_ref().is_some_and(|o| o.taken) {
                    self.finish(end.clone());
                    return vec![AgentUpdate::Turn(TurnChange::PromptEnded(end))];
                } else if foreign {
                    return vec![AgentUpdate::Turn(TurnChange::Ended(end))];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// The text of a terminal that has ended.
    fn terminal_text(&self, id: &str) -> Option<String> {
        self.terminals
            .get(id)
            .filter(|t| t.end.is_some() && !t.output.bytes().is_empty())
            .map(Terminal::text)
    }

    fn terminal(&mut self, update: TerminalUpdate) -> Vec<AgentUpdate> {
        let id = update.terminal_id.0.to_string();
        let mut updates = match update.output {
            MaybeUndefined::Value(output) => self.output(id.clone(), decode(&output.data), true),
            MaybeUndefined::Null => self.output(id.clone(), Vec::new(), true),
            MaybeUndefined::Undefined => Vec::new(),
        };
        let terminal = self.terminals.entry(id.clone()).or_default();
        let can_stop = match update.capabilities {
            MaybeUndefined::Value(c) => Some(c.cancel.is_some()),
            MaybeUndefined::Null => Some(false),
            MaybeUndefined::Undefined => None,
        };
        let name = update.command.take();
        terminal.can_stop = can_stop.unwrap_or(terminal.can_stop);
        terminal.command = name.clone().or(terminal.command.take());
        let ended = update.exit_status.take().map(|status| exit(&status));
        terminal.end = ended.clone().or(terminal.end.take());
        if self.is_task(&id, true) {
            if name.is_some() || can_stop.is_some() {
                updates.push(AgentUpdate::Task(TaskChange::Updated {
                    id: TaskId(id.clone()),
                    name,
                    can_stop,
                }));
            }
            updates.extend(ended.map(|(state, reason)| end(id, state, reason)));
            return updates;
        }
        if ended.is_none() {
            return updates;
        }
        let text = self.terminal_text(&id);
        self.shows
            .iter()
            .filter(|(_, (_, terminal))| *terminal == id)
            .map(|(call, (output, _))| {
                AgentUpdate::Conversation(Update::ToolCallUpdate(ToolCallFields {
                    id: call.clone(),
                    output: Some(output.iter().cloned().chain(text.clone()).collect()),
                    ..ToolCallFields::default()
                }))
            })
            .collect()
    }

    fn is_task(&self, id: &str, terminal: bool) -> bool {
        self.tasks.get(id) == Some(&terminal)
    }

    /// Output of a terminal: a task's is passed on, any other is held.
    fn output(&mut self, id: String, bytes: Vec<u8>, replace: bool) -> Vec<AgentUpdate> {
        if self.is_task(&id, true) {
            return vec![AgentUpdate::Task(TaskChange::Output {
                id: TaskId(id),
                bytes,
                replace,
            })];
        }
        let output = &mut self.terminals.entry(id).or_default().output;
        if replace {
            output.set(&bytes);
        } else {
            output.push(&bytes);
        }
        Vec::new()
    }

    /// Remembers what a tool call is, and tells what changed of its task.
    fn call(&mut self, t: &ToolCallUpdate) -> Vec<AgentUpdate> {
        let id = t.tool_call_id.0.to_string();
        let call = self.calls.entry(id.clone()).or_default();
        if let MaybeUndefined::Value(title) = &t.title {
            call.title = Some(title.clone());
        }
        if let MaybeUndefined::Value(input) = &t.raw_input
            && let Some(command) = input.get("command").and_then(|c| c.as_str())
        {
            call.command = Some(command.to_owned());
        }
        if let MaybeUndefined::Value(meta) = &t.meta
            && let Some(name) = meta.get("claudeCode").and_then(|m| m.get("toolName"))
        {
            call.monitor = name == "Monitor";
        }
        let can_stop = match &t.capabilities {
            MaybeUndefined::Value(c) => Some(c.cancel.is_some()),
            MaybeUndefined::Null => Some(false),
            MaybeUndefined::Undefined => None,
        };
        call.can_stop = can_stop.unwrap_or(call.can_stop);
        if let MaybeUndefined::Value(status) = &t.status {
            call.end = match status {
                ToolCallStatus::Completed => Some(TaskState::Finished),
                ToolCallStatus::Failed => Some(TaskState::Failed),
                ToolCallStatus::Cancelled => Some(TaskState::Stopped(StoppedBy::Agent)),
                _ => None,
            };
        }
        let text = match &t.content {
            MaybeUndefined::Value(content) => {
                let texts = content.iter().filter_map(|part| match part {
                    ToolCallContent::Content(c) => Some(text_or_placeholder(&c.content)),
                    _ => None,
                });
                Some(texts.collect::<Vec<_>>().join("\n")).filter(|t| !t.is_empty())
            }
            _ => None,
        };
        // A command has the id of its call: that task is the terminal's.
        if self.tasks.get(&id) != Some(&false) {
            call.text = text.or(call.text.take()).filter(|_| call.end.is_none());
            return Vec::new();
        }
        let id = TaskId(id);
        let updated = (can_stop.is_some() || t.title.is_value()).then(|| TaskChange::Updated {
            id: id.clone(),
            name: call.command.clone().or(call.title.clone()),
            can_stop,
        });
        let output = text.map(|text| TaskChange::Output {
            id: id.clone(),
            bytes: text.into_bytes(),
            replace: true,
        });
        let changes = updated.into_iter().chain(output).map(AgentUpdate::Task);
        let ended = call.end.filter(|_| t.status.is_value());
        changes
            .chain(ended.map(|state| end(id.0, state, None)))
            .collect()
    }

    /// The session's background work, all of it; nothing when the state does
    /// not say (`073` R3).
    fn background(&mut self, state: &StateUpdate) -> Vec<AgentUpdate> {
        let Some(work) = state.background() else {
            return Vec::new();
        };
        let mut updates = Vec::new();
        let mut listed = HashSet::new();
        let mut agents = 0;
        for item in work {
            let (id, terminal) = match item {
                BackgroundWork::Terminal(t) => (t.terminal_id.0.to_string(), true),
                BackgroundWork::ToolCall(t) => (t.tool_call_id.0.to_string(), false),
                // A sub-agent is not a task (`049`).
                BackgroundWork::Subagent(_) => {
                    agents += 1;
                    continue;
                }
                _ => continue,
            };
            listed.insert(id.clone());
            if !self.tasks.contains_key(&id) {
                self.tasks.insert(id.clone(), terminal);
                updates.extend(self.started(id, terminal));
            }
        }
        // Off the list is over; a result may still come.
        for id in std::mem::replace(&mut self.listed, listed) {
            if !self.listed.contains(&id) {
                updates.push(end(id, TaskState::Ended, None));
            }
        }
        if std::mem::replace(&mut self.agents, agents) != agents {
            updates.push(AgentUpdate::BackgroundAgents(agents));
        }
        updates
    }

    /// A task listed for the first time, with what is known of it.
    fn started(&mut self, id: String, terminal: bool) -> Vec<AgentUpdate> {
        // Both agents give a terminal the id of its call; another is found
        // by what it shows.
        let shown = self.shows.iter().find(|(_, (_, t))| *t == id);
        let call = match shown {
            Some((call, _)) if terminal => Some(call.clone()),
            _ => self.calls.contains_key(&id).then(|| id.clone()),
        };
        let known = call.as_ref().and_then(|c| self.calls.get(c));
        let named = known.and_then(|c| c.command.clone().or(c.title.clone()));
        let mut task = BackgroundTask {
            id: TaskId(id.clone()),
            owner: None,
            name: String::new(),
            kind: TaskKind::Command,
            can_stop: false,
            state: TaskState::Running,
            started_at: known.map_or_else(crate::now_millis, |c| c.started_at),
            ended_at: None,
            reason: None,
            stop_failed: false,
            output: TaskOutput::default(),
            call: call.clone(),
        };
        let (mut output, mut ended) = (None, None);
        let command = if terminal {
            self.terminals.get_mut(&id).and_then(|t| {
                task.can_stop = t.can_stop;
                task.started_at = task.started_at.min(t.started_at);
                let held = std::mem::take(&mut t.output);
                output = held
                    .is_shared()
                    .then(|| without_placeholder(held.bytes()).to_vec());
                ended = t.end.clone();
                t.command.clone()
            })
        } else {
            let monitor = known.is_some_and(|c| c.monitor);
            task.kind = if monitor {
                TaskKind::Monitor
            } else {
                TaskKind::Other
            };
            if let Some(known) = known {
                task.can_stop = known.can_stop;
                output = known.text.clone().map(String::into_bytes);
                ended = known.end.map(|state| (state, None));
            }
            None
        };
        task.name = command
            .or(named)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Background task".into());
        let mut updates = vec![AgentUpdate::Task(TaskChange::Started(task))];
        updates.extend(output.map(|bytes| {
            AgentUpdate::Task(TaskChange::Output {
                id: TaskId(id.clone()),
                bytes,
                replace: true,
            })
        }));
        updates.extend(ended.map(|(state, reason)| end(id, state, reason)));
        updates
    }
}

fn end(id: String, state: TaskState, reason: Option<String>) -> AgentUpdate {
    AgentUpdate::Task(TaskChange::Ended {
        id: TaskId(id),
        state,
        reason,
        at: crate::now_millis(),
    })
}

/// The state of a child session that its parent's stream carries.
fn child_state(update: &SessionUpdate) -> Option<(String, StateUpdate)> {
    match update {
        SessionUpdate::SubagentUpdate(SubagentUpdate {
            session_id,
            state: MaybeUndefined::Value(state),
            ..
        }) => Some((session_id.0.to_string(), state.clone())),
        _ => None,
    }
}

/// An update both versions send as the same JSON.
fn shared(update: &SessionUpdate) -> Option<AgentUpdate> {
    v1_update(&serde_json::to_value(update).ok()?)
}

fn v1_update(json: &serde_json::Value) -> Option<AgentUpdate> {
    v1::convert_update(same(json)?)
}

/// How a turn ended; a failed one is an error, as version 1 answers it.
fn ended(reason: AcpStopReason, usage: Option<Usage>) -> Result<Prompted, AcpError> {
    let stop = match reason {
        AcpStopReason::EndTurn => StopReason::EndTurn,
        AcpStopReason::Cancelled => StopReason::Cancelled,
        AcpStopReason::MaxTokens => StopReason::Other("the agent reached its token limit".into()),
        AcpStopReason::MaxTurnRequests => {
            StopReason::Other("the agent reached its request limit for a turn".into())
        }
        AcpStopReason::Refusal => StopReason::Other("the agent refused".into()),
        AcpStopReason::Error(e) => {
            let error = e.error.as_deref().and_then(same);
            return Err(error.map_or_else(
                || AcpError {
                    code: -32603,
                    message: "the turn failed".into(),
                    closed: false,
                },
                acp_error,
            ));
        }
        _ => StopReason::Other("the turn ended".into()),
    };
    let tokens = usage.map(|u| crate::TurnTokens {
        input: u.input_tokens,
        output: u.output_tokens,
        thought: u.thought_tokens,
        cache_read: u.cached_read_tokens,
        cache_write: u.cached_write_tokens,
    });
    Ok(Prompted { stop, tokens })
}

fn account(state: &AuthState, accounts: &[AuthAccount]) -> AccountState {
    same(state)
        .zip(same(&accounts))
        .map_or(AccountState::NotReported, |(s, a)| v1::account(s, a))
}

fn login_method(method: AuthMethod) -> LoginMethod {
    match method {
        AuthMethod::Terminal(t) => LoginMethod {
            id: t.method_id.0.to_string(),
            name: t.name,
            description: t.description,
            terminal_args: Some(t.args),
        },
        AuthMethod::Agent(a) => LoginMethod {
            id: a.method_id.0.to_string(),
            name: a.name,
            description: a.description,
            terminal_args: None,
        },
        _ => LoginMethod {
            id: String::new(),
            name: "Unknown".into(),
            description: None,
            terminal_args: None,
        },
    }
}

fn servers(launch: &McpLaunch) -> Vec<McpServer> {
    let headers = |list: &[(String, String)]| {
        list.iter()
            .map(|(n, v)| HttpHeader::new(n.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    launch
        .servers
        .iter()
        .filter_map(|server| match &server.launch {
            Launch::Stdio { command, args, env } => Some(McpServer::Stdio(
                McpServerStdio::new(server.name.clone(), command.clone())
                    .args(args.clone())
                    .env(
                        env.iter()
                            .map(|(n, v)| EnvVariable::new(n.clone(), v.clone()))
                            .collect::<Vec<_>>(),
                    ),
            )),
            Launch::Http { url, headers: h } => Some(McpServer::Http(
                McpServerHttp::new(server.name.clone(), url.clone()).headers(headers(h)),
            )),
            // Left out before, by `mcp_sse`.
            Launch::Sse { .. } => None,
        })
        // Coris's own, when the session gets it (`089`).
        .chain(
            launch
                .own_id
                .clone()
                .filter(|_| launch.own)
                .map(|id| McpServer::Acp(McpServerAcp::new(crate::between::SERVER, id))),
        )
        .collect()
}

fn meta(launch: &McpLaunch, suggest: bool) -> serde_json::Map<String, serde_json::Value> {
    let mut meta = serde_json::Map::new();
    meta.insert(
        "claudeCode".into(),
        serde_json::json!({ "options": claude_options(launch, suggest) }),
    );
    meta
}

fn blocks(parts: Vec<PromptPart>) -> Vec<ContentBlock> {
    parts
        .into_iter()
        .filter_map(|p| same(&v1::content_block(p)))
        .collect()
}

/// The configuration without the mode, which is [`modes`].
fn config(options: &[SessionConfigOption]) -> Vec<ConfigChoice> {
    let mode = mode_option(options);
    choices(
        options
            .iter()
            .filter(|o| Some(&*o.config_id.0) != mode.as_deref()),
    )
}

/// The options as version 1 reads them, where their ids are named otherwise.
fn choices<'a>(options: impl Iterator<Item = &'a SessionConfigOption>) -> Vec<ConfigChoice> {
    let renamed: Vec<v1s::SessionConfigOption> = options
        .filter_map(|option| {
            let mut json = serde_json::to_value(option).ok()?;
            rename(&mut json, "configId", "id");
            if let Some(groups) = json.get_mut("options").and_then(|o| o.as_array_mut()) {
                for group in groups {
                    rename(group, "groupId", "group");
                }
            }
            serde_json::from_value(json).ok()
        })
        .collect();
    v1::config(renamed)
}

fn rename(json: &mut serde_json::Value, from: &str, to: &str) {
    if let Some(map) = json.as_object_mut()
        && let Some(value) = map.remove(from)
    {
        map.insert(to.into(), value);
    }
}

fn mode_option(options: &[SessionConfigOption]) -> Option<String> {
    options
        .iter()
        .find(|o| o.category == Some(SessionConfigOptionCategory::Mode))
        .map(|o| o.config_id.0.to_string())
}

/// The option that is the session's mode, as version 1's modes.
fn modes(options: &[SessionConfigOption]) -> Option<SessionModes> {
    let id = mode_option(options)?;
    let choice = choices(options.iter().filter(|o| *o.config_id.0 == *id)).pop()?;
    let mut available: Vec<ModeChoice> = choice
        .values
        .into_iter()
        .map(|v| ModeChoice {
            skips_permissions: ModeChoice::skips(&v.value, &v.name),
            id: v.value,
            name: v.name,
            description: v.description,
        })
        .collect();
    // A mode that skips permissions is listed last (R6).
    available.sort_by_key(|m| m.skips_permissions);
    Some(SessionModes {
        current: Some(choice.current),
        available,
    })
}

fn text_or_placeholder(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Text(t) => t.text.clone(),
        block => same(block).map_or_else(|| "[content]".into(), |b| v1::placeholder(&b)),
    }
}

/// A field sent as `null` is cleared: `empty` when it was.
fn cleared<T>(field: MaybeUndefined<T>, empty: impl FnOnce() -> T) -> Option<T> {
    match field {
        MaybeUndefined::Value(value) => Some(value),
        MaybeUndefined::Null => Some(empty()),
        MaybeUndefined::Undefined => None,
    }
}

/// The call's fields and the terminal it shows. `output` is there whenever
/// the content is.
fn tool_fields(t: ToolCallUpdate) -> (ToolCallFields, Option<String>) {
    let status = t.status.take();
    let mut fields = v1s::ToolCallUpdateFields::new()
        .title(t.title.take())
        .raw_input(t.raw_input.take())
        .raw_output(t.raw_output.take())
        .name(t.name.take());
    if let Some(kind) = t.kind.take() {
        fields = fields.kind(same(&kind).unwrap_or(v1s::ToolKind::Other));
    }
    if let Some(locations) = cleared(t.locations, Vec::new) {
        fields = fields.locations(
            locations
                .iter()
                .filter_map(same)
                .collect::<Vec<v1s::ToolCallLocation>>(),
        );
    }
    let meta = t.meta.take();
    let mut fields = v1::tool_fields(t.tool_call_id.0.to_string(), fields, meta.as_ref());
    fields.status = status.map(|s| match s {
        ToolCallStatus::Pending => ToolStatus::Pending,
        ToolCallStatus::InProgress | ToolCallStatus::Paused => ToolStatus::Running,
        ToolCallStatus::Completed => ToolStatus::Completed,
        ToolCallStatus::Cancelled => ToolStatus::Cancelled,
        _ => ToolStatus::Failed,
    });
    let mut terminal = None;
    if let Some(content) = cleared(t.content, Vec::new) {
        let (mut returned, mut diffs) = (v1::Returned::default(), Vec::new());
        for part in content {
            match part {
                ToolCallContent::Content(c) => match same(&c.content) {
                    Some(block) => returned.add(block),
                    None => returned.output.push("[content]".into()),
                },
                ToolCallContent::Diff(d) => diffs.extend(proposed(*d)),
                ToolCallContent::Terminal(t) => terminal = Some(t.terminal_id.0.to_string()),
                _ => {}
            }
        }
        // This version ends each text but the last with a blank line.
        let last = returned.output.len().saturating_sub(1);
        for text in &mut returned.output[..last] {
            text.truncate(text.trim_end_matches('\n').len());
        }
        fields.output = Some(returned.output);
        fields.pictures = Some(returned.pictures);
        fields.diffs = Some(diffs);
    }
    (fields, terminal)
}

/// One diff per hunk of the patch; its paths come from the changes, never
/// from the patch itself.
fn proposed(diff: Diff) -> Vec<ProposedDiff> {
    let files = diff
        .patch
        .map(|p| patch::files(&p.text))
        .unwrap_or_default();
    diff.changes
        .into_iter()
        .zip(files)
        .flat_map(|(change, hunks)| {
            let (path, added) = match change.operation {
                DiffChangeOperation::Add(c) => (Some(c.path), true),
                DiffChangeOperation::Delete(c) | DiffChangeOperation::Modify(c) => {
                    (Some(c.path), false)
                }
                DiffChangeOperation::Move(c) | DiffChangeOperation::Copy(c) => {
                    (Some(c.path), false)
                }
                _ => (None, false),
            };
            hunks.into_iter().filter_map(move |hunk| {
                Some(ProposedDiff {
                    path: path.clone()?.into_inner(),
                    old_text: (!added).then_some(hunk.old),
                    new_text: hunk.new,
                })
            })
        })
        .collect()
}

/// What a permission request asks about, its kind and the plan it holds.
fn permission(r: RequestPermissionRequest) -> (ToolCallFields, PermissionKind, Option<String>) {
    let title = Some(r.title).filter(|t| !t.trim().is_empty());
    match r.subject {
        Some(RequestPermissionSubject::ToolCall(subject)) => {
            let mut call = subject.tool_call;
            let kind = call.kind.clone().take();
            let input = call.raw_input.value().cloned();
            let content: Vec<v1s::ToolCallContent> = call
                .content
                .value()
                .into_iter()
                .flatten()
                .filter_map(same)
                .collect();
            let (mut fields, _) = tool_fields({
                // What the call shows so far is not the request's.
                if !call.content.is_value() {
                    call.content = MaybeUndefined::Undefined;
                }
                call
            });
            fields.title = fields.title.or(title);
            let has_diff = fields.diffs.as_ref().is_some_and(|d| !d.is_empty());
            let kind = v1::kind_of_permission(kind.as_ref().and_then(same), has_diff);
            let plan = (kind == PermissionKind::Plan)
                .then(|| v1::plan_text(input.as_ref(), content.iter()))
                .flatten();
            (fields, kind, plan)
        }
        Some(RequestPermissionSubject::Command(c)) => {
            let id = c.tool_call_id.map(|t| t.0.to_string());
            let fields = ToolCallFields {
                id: id.unwrap_or_else(|| format!("permission:{}", c.command)),
                kind: Some(crate::ToolKind::Run),
                title,
                command: Some(c.command),
                ..ToolCallFields::default()
            };
            (fields, PermissionKind::Command, None)
        }
        // Something else, or nothing named: only the title says what.
        _ => {
            let title = title.unwrap_or_else(|| "Permission".into());
            let fields = ToolCallFields {
                id: format!("permission:{title}"),
                title: Some(title),
                ..ToolCallFields::default()
            };
            (fields, PermissionKind::Other, None)
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
