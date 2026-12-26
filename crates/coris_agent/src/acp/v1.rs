//! ACP version 1, spoken with every agent that is not built in.

use agent_client_protocol::schema::{MaybeUndefined, ProtocolVersion};
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthAccount, AuthCapabilities, AuthMethod, AuthState, AuthStatusRequest,
    AuthStatusUpdateNotification, AuthenticateRequest, AvailableCommandInput,
    BooleanConfigOptionCapabilities, CancelNotification, ClientCapabilities,
    ClientSessionCapabilities, CloseSessionRequest, CompactionCapabilities,
    CompactionStatus as AcpCompactionStatus, CompleteElicitationNotification, ContentBlock,
    CreateElicitationRequest, CursorAnchor as AcpCursorAnchor, CursorAnchorPosition,
    DeleteSessionRequest, EmbeddedResource, EmbeddedResourceResource, EnvVariable,
    FileSystemCapabilities, ForkSessionRequest, HttpHeader, ImageContent, InitializeRequest,
    ListSessionsRequest, LoadSessionRequest, LogoutRequest, McpError, McpServer, McpServerAcp,
    McpServerHttp, McpServerSse, McpServerStdio, MessageMcpNotification, MessageMcpRequest,
    MessageMcpResponse, NewSessionRequest, PermissionOptionKind as AcpOptionKind, PlanCapabilities,
    PlanEntry, PlanEntryStatus, PlanUpdateContent, PromptRequest, PromptSuggestionsCapabilities,
    PromptSuggestionsUpdate, QuotaStatusRequest, QuotaStatusUpdateNotification,
    ReadTextFileRequest, ReadTextFileResponse, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, ResourceLink, ResumeSessionRequest, RewindSessionRequest,
    SelectedPermissionOutcome, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigOptionsCapabilities, SessionConfigSelectOptions,
    SessionCursorsCapabilities, SessionModeState, SessionNotification, SessionRewindCapabilities,
    SessionUpdate, SetSessionConfigOptionRequest, SetSessionModeRequest, StateUpdate,
    StopReason as AcpStopReason, SubagentCapabilities, TextContent, TextResourceContents,
    ToolCallContent, ToolCallStatus, ToolKind as AcpToolKind, WriteTextFileRequest,
    WriteTextFileResponse,
};
use agent_client_protocol::{Agent, Client, Lines};
use futures::channel::mpsc;
use futures::future::BoxFuture;
use futures::{FutureExt as _, SinkExt as _};

use super::*;
use crate::conversation::{
    CompactionStatus, CursorAnchor, EntityRef, PermissionOptionKind, PlanItem, PlanStatus,
    ProposedDiff, Subagent, SubagentState, ToolKind, ToolStatus,
};
use crate::mcp::{Launch, McpCall, own};
use crate::pictures::{self, ToolPicture};
use crate::{
    Account, ConfigKind, ConfigValue, ModeChoice, QuotaMeter, SWITCH_OFF, SWITCH_ON, short_line,
};

/// Coris's own server, when the session gets it (`089`).
fn own_server(launch: &McpLaunch) -> Option<McpServerAcp> {
    let id = launch.own_id.clone().filter(|_| launch.own)?;
    Some(McpServerAcp::new(crate::between::SERVER, id))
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
        .chain(own_server(launch).map(McpServer::Acp))
        .collect();
    // Claude Code forwards each turn's `system/init`, which lists its MCP
    // servers (`052` R2); other agents ignore the key.
    let code = serde_json::json!({
        "emitRawSDKMessages": [{ "type": "system", "subtype": "init" }],
        "options": claude_options(launch, suggest),
    });
    let mut meta = serde_json::Map::new();
    meta.insert("claudeCode".into(), code);
    (servers, Some(meta))
}

fn fs_error(error: FsError) -> agent_client_protocol::Error {
    match error {
        FsError::InvalidParams(m) => agent_client_protocol::Error::invalid_params().data(m),
        FsError::NotFound(m) => agent_client_protocol::Error::new(-32002, m),
        FsError::Internal(m) => agent_client_protocol::Error::internal_error().data(m),
    }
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
    let (updates, permissions, reads, writes, quotas, accounts, questions, sdk, done, calls) = (
        incoming.clone(),
        incoming.clone(),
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
        .on_receive_notification(
            async move |n: AuthStatusUpdateNotification, _cx| {
                let _ = accounts.unbounded_send(Incoming::Account(account(n.state, n.accounts)));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |r: RequestPermissionRequest, responder, _cx| {
                let cancellation = responder.cancellation();
                let kind = permission_kind(&r);
                let plan = (kind == PermissionKind::Plan)
                    .then(|| {
                        let fields = &r.tool_call.fields;
                        plan_text(fields.raw_input.as_ref(), fields.content.iter().flatten())
                    })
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
    pub async fn initialize(&self, suggest: bool) -> Result<Initialized, AgentError> {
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
                    // Else on/off options come as lists (`085` R5).
                    .config_options(
                        SessionConfigOptionsCapabilities::new()
                            .boolean(BooleanConfigOptionCapabilities::new()),
                    )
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
                let version = unsupported_version(&e.message);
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
        Ok(Initialized::Ready(AgentInfo {
            reports_turns: false,
            prompt: PromptCaps {
                image: caps.prompt_capabilities.image,
                embedded_context: caps.prompt_capabilities.embedded_context,
            },
            fork: caps.session_capabilities.fork.is_some(),
            folders: caps.session_capabilities.additional_directories.is_some(),
            close: caps.session_capabilities.close.is_some(),
            delete: caps.session_capabilities.delete.is_some(),
            steering,
            mcp_stdio: true,
            mcp_http: caps.mcp_capabilities.http,
            mcp_sse: caps.mcp_capabilities.sse,
            mcp_acp: caps.mcp_capabilities.acp,
            load_session: caps.load_session,
            resume_session: caps.session_capabilities.resume.is_some(),
            list_sessions: caps.session_capabilities.list.is_some(),
            quota: caps.quota.is_some(),
            account: caps.auth.status.is_some(),
            logout: caps.auth.logout.is_some(),
            login_methods: response
                .auth_methods
                .into_iter()
                .map(login_method)
                .collect(),
        }))
    }

    pub fn new_session(
        &self,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(
                NewSessionRequest::new(at.cwd)
                    .additional_directories(at.folders)
                    .mcp_servers(servers)
                    .meta(meta),
            )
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

    pub fn clear_session(
        &self,
        old: Option<String>,
        at: Workdirs,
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
                .send_request(
                    NewSessionRequest::new(at.cwd)
                        .additional_directories(at.folders)
                        .mcp_servers(servers)
                        .meta(meta),
                )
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

    pub fn fork_session(
        &self,
        session: String,
        cursor: Option<String>,
        at: Workdirs,
        mode: Option<String>,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let cx = self.cx.clone();
        let (servers, meta) = mcp(launch, suggest);
        let mut request = ForkSessionRequest::new(session, at.cwd)
            .additional_directories(at.folders)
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

    pub fn load_session(
        &self,
        session: String,
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(
                LoadSessionRequest::new(session.clone(), at.cwd)
                    .additional_directories(at.folders)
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
        at: Workdirs,
        launch: &McpLaunch,
        suggest: bool,
    ) -> BoxFuture<'static, Result<Opened, AcpError>> {
        let (servers, meta) = mcp(launch, suggest);
        let sent = self
            .cx
            .send_request(
                ResumeSessionRequest::new(session.clone(), at.cwd)
                    .additional_directories(at.folders)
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
        switch: bool,
    ) -> BoxFuture<'static, Result<Vec<ConfigChoice>, AcpError>> {
        let value = if switch {
            SessionConfigOptionValue::boolean(value == SWITCH_ON)
        } else {
            SessionConfigOptionValue::value_id(value)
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
            Ok(config(r.config_options))
        }
        .boxed()
    }

    pub fn authenticate(&self, method: String) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self
            .cx
            .send_request(AuthenticateRequest::new(method))
            .block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    pub fn auth_status(&self) -> BoxFuture<'static, Result<AccountState, AcpError>> {
        let sent = self.cx.send_request(AuthStatusRequest::new()).block_task();
        async move {
            let r = sent.await.map_err(acp_error)?;
            Ok(account(r.state, r.accounts))
        }
        .boxed()
    }

    pub fn logout(&self) -> BoxFuture<'static, Result<(), AcpError>> {
        let sent = self.cx.send_request(LogoutRequest::new()).block_task();
        async move { sent.await.map(|_| ()).map_err(acp_error) }.boxed()
    }

    pub fn closed(&self) -> BoxFuture<'static, ()> {
        let cx = self.cx.clone();
        async move { cx.incoming_closed().await }.boxed()
    }
}

/// The accounts in use: those marked active, or all when none is.
pub(super) fn account(state: AuthState, accounts: Vec<AuthAccount>) -> AccountState {
    match state {
        AuthState::Unauthenticated => AccountState::LoggedOut,
        AuthState::Authenticated => {
            let any = accounts.iter().any(|a| a.active == Some(true));
            let some = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
            AccountState::LoggedIn(
                accounts
                    .into_iter()
                    .filter(|a| !any || a.active == Some(true))
                    .map(|a| Account {
                        label: a.label,
                        description: some(a.description),
                        name: some(a.name),
                        email: some(a.email),
                        organization: some(a.organization),
                    })
                    .collect(),
            )
        }
        _ => AccountState::NotReported,
    }
}

pub(super) fn quota_pools(
    pools: Vec<agent_client_protocol::v1::schema::QuotaPool>,
) -> Vec<QuotaPool> {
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

/// Characters of an option's or a value's name, and of a description, shown
/// at most (`085` FR-007).
const OPTION_NAME: usize = 60;
const OPTION_DESCRIPTION: usize = 200;

/// The agent's configuration. A boolean is a switch with two values.
pub(super) fn config(options: Vec<SessionConfigOption>) -> Vec<ConfigChoice> {
    options
        .into_iter()
        .filter_map(|o| {
            let id = o.id.0.to_string();
            let kind = match o.category {
                Some(SessionConfigOptionCategory::Model) => ConfigKind::Model,
                Some(SessionConfigOptionCategory::ThoughtLevel) => ConfigKind::Effort,
                Some(SessionConfigOptionCategory::Speed) => ConfigKind::Speed,
                Some(SessionConfigOptionCategory::ModelConfig) => ConfigKind::ModelSetting,
                _ if id == "model" => ConfigKind::Model,
                _ => ConfigKind::Other,
            };
            let name = short_line(&o.name, OPTION_NAME);
            let about = |d: String| short_line(&d, OPTION_DESCRIPTION);
            let description = o.description.map(about);
            let (current, values, switch) = match o.kind {
                SessionConfigKind::Select(select) => {
                    let values = match select.options {
                        SessionConfigSelectOptions::Ungrouped(list) => list,
                        SessionConfigSelectOptions::Grouped(groups) => {
                            groups.into_iter().flat_map(|g| g.options).collect()
                        }
                        #[allow(unreachable_patterns)]
                        _ => Vec::new(),
                    };
                    let values = values
                        .into_iter()
                        .map(|v| ConfigValue {
                            value: v.value.0.to_string(),
                            name: short_line(&v.name, OPTION_NAME),
                            description: v.description.map(about),
                        })
                        .collect();
                    (select.current_value.0.to_string(), values, false)
                }
                SessionConfigKind::Boolean(b) => {
                    let value = |value: &str, name: &str| ConfigValue {
                        value: value.into(),
                        name: name.into(),
                        description: None,
                    };
                    let current = if b.current_value {
                        SWITCH_ON
                    } else {
                        SWITCH_OFF
                    };
                    let values = vec![value(SWITCH_OFF, "Off"), value(SWITCH_ON, "On")];
                    (current.to_owned(), values, true)
                }
                _ => return None,
            };
            Some(ConfigChoice {
                id,
                name,
                kind,
                current,
                values,
                description,
                switch,
            })
        })
        .collect()
}

/// A prompt part as a protocol content block; images are base64-encoded.
pub(super) fn content_block(part: PromptPart) -> ContentBlock {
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

/// What a tool returned, in its order: the text of each block and the
/// pictures (`088` contracts/wire.md).
#[derive(Default)]
pub(super) struct Returned {
    pub output: Vec<String>,
    pub pictures: Vec<ToolPicture>,
}

impl Returned {
    pub fn add(&mut self, block: ContentBlock) {
        match block {
            ContentBlock::Image(image) if !image.data.is_empty() => {
                self.picture(&image.mime_type, &image.data)
            }
            ContentBlock::Image(image) => self.output.push(match image.uri {
                Some(uri) => format!("[image: {uri}]"),
                None => "[image]".into(),
            }),
            block => {
                let fallback = placeholder(&block);
                self.output.push(text_of(block).unwrap_or(fallback));
            }
        }
    }

    fn picture(&mut self, mime: &str, data: &str) {
        let at = crate::now_millis();
        self.pictures
            .push(if self.pictures.len() < pictures::MAX_IN_CALL {
                ToolPicture::read(mime, data, at)
            } else {
                ToolPicture::passed_over(mime, data, at)
            });
    }

    /// From the `rawOutput` of an MCP call of Codex, which sends no content
    /// (`088` R1): `{result: {content}, error}`.
    fn from_raw(raw: &serde_json::Value) -> Option<Self> {
        let mut out = Returned::default();
        if let Some(error) = raw.get("error").and_then(|e| e.get("message")?.as_str()) {
            out.output.push(error.to_owned());
            return Some(out);
        }
        for block in raw.get("result")?.get("content")?.as_array()? {
            let text = |key: &str| block.get(key).and_then(|v| v.as_str()).unwrap_or_default();
            match text("type") {
                "text" => out.output.push(text("text").to_owned()),
                "image" => out.picture(text("mimeType"), text("data")),
                _ => {}
            }
        }
        Some(out)
    }
}

fn text_of(block: ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text(t) => Some(t.text),
        _ => None,
    }
}

/// A content block Coris does not draw becomes a one-line placeholder (R8).
pub(super) fn placeholder(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Image(_) => "[image]".into(),
        ContentBlock::Audio(_) => "[audio]".into(),
        ContentBlock::ResourceLink(link) => format!("[{}]", link.name),
        ContentBlock::Resource(_) => "[resource]".into(),
        _ => "[content]".into(),
    }
}

/// Every v1 update Coris uses, in its own terms; unknown kinds are dropped.
pub(super) fn convert_update(update: SessionUpdate) -> Option<AgentUpdate> {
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
                    .raw_input(t.raw_input)
                    .raw_output(t.raw_output)
                    .name(t.name),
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
        // Only version 2 sends notices without being asked. Coris reads the
        // one about Remote Control.
        SessionUpdate::Notice(n) => AgentUpdate::RemoteControl(crate::remote_control_answer(
            &format!("{}: {}", n.title, n.description.unwrap_or_default()),
        )?),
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

/// Claude Code's tool that hands over the findings of a review (`087`).
const FINDINGS_TOOL: &str = "ReportFindings";

pub(super) fn tool_fields(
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
    let (returned, diffs) = match f.content {
        Some(content) => {
            let mut returned = Returned::default();
            let mut diffs = Vec::new();
            for c in content {
                match c {
                    ToolCallContent::Content(c) => returned.add(c.content),
                    ToolCallContent::Diff(d) => diffs.push(ProposedDiff {
                        path: d.path,
                        old_text: d.old_text,
                        new_text: d.new_text,
                    }),
                    _ => {}
                }
            }
            (Some(returned), Some(diffs))
        }
        None => (f.raw_output.as_ref().and_then(Returned::from_raw), None),
    };
    let (output, pictures) = returned.map(|r| (r.output, r.pictures)).unzip();
    let mcp = [f.name.as_deref(), tool_name.as_deref()]
        .into_iter()
        .flatten()
        .find_map(|name| McpCall::read(Some(name), None))
        .or_else(|| McpCall::read(None, f.raw_input.as_ref()));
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
        // Codex calls a server's tool a command.
        kind: f.kind.map(|k| match k {
            AcpToolKind::Execute if mcp.is_some() => ToolKind::Other,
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
        pictures,
        diffs,
        detail: f.raw_input.as_ref().and_then(McpCall::detail_of),
        mcp,
        subagent,
        parent,
        findings_call: [f.name.as_deref(), tool_name.as_deref()].contains(&Some(FINDINGS_TOOL)),
        report: f.raw_input.as_ref().and_then(crate::findings::read),
    }
}

fn permission_kind(r: &RequestPermissionRequest) -> PermissionKind {
    let has_diff = r
        .tool_call
        .fields
        .content
        .as_ref()
        .is_some_and(|c| c.iter().any(|c| matches!(c, ToolCallContent::Diff(_))));
    kind_of_permission(r.tool_call.fields.kind, has_diff)
}

pub(super) fn kind_of_permission(kind: Option<AcpToolKind>, has_diff: bool) -> PermissionKind {
    match kind {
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
pub(super) fn plan_text<'a>(
    input: Option<&serde_json::Value>,
    content: impl Iterator<Item = &'a ToolCallContent>,
) -> Option<String> {
    let input = input
        .and_then(|input| input.get("plan")?.as_str())
        .map(str::to_owned);
    input
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            let texts: Vec<String> = content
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

    /// `085` R5: categories, groups and long text.
    #[test]
    fn options_are_read_by_their_category() {
        let list = |id: &str, category: &str, options: serde_json::Value| {
            serde_json::json!({ "id": id, "name": id, "category": category, "type": "select",
                "currentValue": "a", "options": options })
        };
        let flat = || serde_json::json!([{ "value": "a", "name": "A" }]);
        let groups = serde_json::json!([
            { "group": "g1", "name": "One", "options": [{ "value": "a", "name": "A" }] },
            { "group": "g2", "name": "Two", "options": [
                { "value": "b", "name": "B\nB", "description": "x".repeat(300) }] },
        ]);
        let options = serde_json::json!([
            list("m", "model", groups),
            list("s", "speed", flat()),
            list("c", "model_config", flat()),
            list("u", "_theirs", flat()),
        ]);
        let read = config(serde_json::from_value(options).unwrap());
        let kinds: Vec<ConfigKind> = read.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ConfigKind::Model,
                ConfigKind::Speed,
                ConfigKind::ModelSetting,
                ConfigKind::Other
            ]
        );
        let grouped = &read[0].values[1];
        assert_eq!(grouped.name, "B B");
        let about = grouped.description.as_ref().unwrap();
        assert_eq!(about.chars().count(), OPTION_DESCRIPTION);
    }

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

    /// The table of steps of `087`'s contracts/wire.md.
    #[test]
    fn a_findings_call_is_known_by_its_tool() {
        let update = |json: serde_json::Value| {
            let mut whole = serde_json::json!({ "sessionUpdate": "tool_call_update",
                "toolCallId": "f", "_meta": { "claudeCode": { "toolName": "ReportFindings" } } });
            whole
                .as_object_mut()
                .unwrap()
                .extend(json.as_object().unwrap().clone());
            tool_update(whole)
        };
        let begins = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call", "toolCallId": "f", "name": "ReportFindings",
            "title": "Report findings: none found", "rawInput": {},
        }));
        assert!(begins.findings_call && begins.report.is_none());
        let grows = update(serde_json::json!({ "rawInput": { "level": "medium" } }));
        assert!(grows.findings_call && grows.report.is_none());
        let input = serde_json::json!({ "level": "medium",
            "findings": [{ "file": "a.py", "summary": "Wrong." }] });
        let whole = update(serde_json::json!({ "rawInput": input }));
        assert_eq!(whole.report.unwrap().findings.len(), 1);
        let ends = update(serde_json::json!({ "status": "completed" }));
        assert!(ends.findings_call && ends.report.is_none());
        let other = tool_update(serde_json::json!({
            "sessionUpdate": "tool_call", "toolCallId": "o", "name": "Other",
            "title": "Other", "rawInput": input,
        }));
        assert!(!other.findings_call);
    }

    /// The rows of `088`'s contracts/wire.md, as each version reads them.
    #[test]
    fn a_servers_call_and_its_pictures_are_read() {
        use super::super::v2::tests::tool_update as tool_update_v2;
        let png = crate::testing::png(3, 2);
        let image = serde_json::json!({ "type": "image", "mimeType": "image/png", "data": png });
        let text = serde_json::json!({ "type": "text", "text": "ok" });
        let update = |json: serde_json::Value| {
            let mut whole =
                serde_json::json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t" });
            let fields = json.as_object().unwrap().clone();
            whole.as_object_mut().unwrap().extend(fields);
            [tool_update(whole.clone()), tool_update_v2(whole)]
        };
        let part =
            |block: &serde_json::Value| serde_json::json!({ "type": "content", "content": block });
        let sizes = |f: &ToolCallFields| -> Vec<_> {
            (f.pictures.iter().flatten())
                .map(|p| p.size.unwrap())
                .collect()
        };

        // Claude Code: the name, then the input, then the content.
        for f in update(
            serde_json::json!({ "name": "mcp__browser__browser_navigate",
            "title": "browser: browser_navigate", "kind": "other", "rawInput": {} }),
        ) {
            let mcp = f.mcp.unwrap();
            assert_eq!((&*mcp.server, &*mcp.tool), ("browser", "browser_navigate"));
            assert_eq!((f.detail, f.kind), (None, Some(ToolKind::Other)));
        }
        for f in update(serde_json::json!({ "rawInput": { "url": "http://localhost:5173/" } })) {
            assert_eq!((f.mcp, f.detail.as_deref()), (None, Some("localhost:5173")));
            assert_eq!((f.output, f.pictures), (None, None));
        }
        for f in update(serde_json::json!({ "content": [part(&text), part(&image)] })) {
            assert_eq!(sizes(&f), [(3, 2)]);
            assert_eq!(f.output.unwrap(), ["ok"]);
        }
        let linked = serde_json::json!({ "type": "image", "mimeType": "image/png", "data": "",
            "uri": "https://a.b/c.png" });
        for f in update(serde_json::json!({ "content": [part(&linked)] })) {
            assert_eq!(f.output.unwrap(), ["[image: https://a.b/c.png]"]);
            assert_eq!(f.pictures.unwrap(), []);
        }

        // Codex: all in the raw input and output.
        for f in update(
            serde_json::json!({ "kind": "execute", "rawInput": { "server": "browser",
            "tool": "browser_click", "arguments": { "element": "Save button", "ref": "e4" } } }),
        ) {
            let mcp = f.mcp.unwrap();
            assert_eq!((&*mcp.server, &*mcp.tool), ("browser", "browser_click"));
            assert_eq!(f.detail.as_deref(), Some("Save button"));
            assert_eq!(f.kind, Some(ToolKind::Other));
        }
        for f in update(
            serde_json::json!({ "rawOutput": { "result": { "content": [text, image] }, "error": null } }),
        ) {
            assert_eq!(sizes(&f), [(3, 2)]);
            assert_eq!(f.output.unwrap(), ["ok"]);
        }
        for f in update(
            serde_json::json!({ "rawOutput": { "result": null, "error": { "message": "no" } } }),
        ) {
            assert_eq!(f.output.unwrap(), ["no"]);
        }
        for f in update(serde_json::json!({ "kind": "execute", "rawOutput": { "exit_code": 0 } })) {
            assert_eq!((f.output, f.mcp), (None, None));
            assert_eq!(f.kind, Some(ToolKind::Run));
        }

        // The ninth picture of a call is not looked at.
        let many = vec![part(&image); 9];
        for f in update(serde_json::json!({ "content": many })) {
            let pictures = f.pictures.unwrap();
            assert_eq!(pictures.iter().filter(|p| p.data.is_some()).count(), 8);
            assert_eq!(
                pictures[8].left_out,
                Some(crate::pictures::LeftOut::TooMany)
            );
        }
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

    /// Off adds `promptSuggestions: false` beside the hidden tools (`059`),
    /// and Claude Code's own messages between sessions are always off
    /// (`089`).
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
        let refuse = options(&McpLaunch::default(), true).unwrap()["settings"].clone();
        assert_eq!(refuse["crossSessionInbound"], "refuse");
        assert_eq!(
            options(&launch, false).unwrap(),
            serde_json::json!({ "disallowedTools": ["mcp__files__write", "ListAgents"],
                                "settings": refuse, "promptSuggestions": false })
        );
        assert_eq!(
            options(&McpLaunch::default(), true).unwrap(),
            serde_json::json!({ "disallowedTools": ["ListAgents"], "settings": refuse })
        );
        // A restricted folder's own settings are not read (`015` FR-017).
        let restricted = McpLaunch {
            restricted: true,
            ..McpLaunch::default()
        };
        assert_eq!(
            options(&restricted, true).unwrap(),
            serde_json::json!({ "disallowedTools": ["ListAgents"],
                                "settings": { "crossSessionInbound": "refuse" },
                                "settingSources": ["user"] })
        );
    }

    /// `091` R5: settings changed while the agent works do not count, and an
    /// edit of them or of a script they name asks.
    #[test]
    fn changed_settings_do_not_count_while_the_agent_works() {
        let launch = McpLaunch {
            guarded: vec!["tools/run.js".into(), "a (b)/[c].sh".into()],
            ..McpLaunch::default()
        };
        let (_, meta) = mcp(&launch, true);
        let options = &meta.unwrap()["claudeCode"]["options"];
        assert_eq!(options.get("settingSources"), None);
        let settings = &options["settings"];
        assert_eq!(
            settings["hooks"],
            serde_json::json!({ "ConfigChange": [{
                "matcher": "project_settings|local_settings|skills",
                "hooks": [{ "type": "command", "command": "exit 2" }],
            }] })
        );
        let ask = settings["permissions"]["ask"].as_array().unwrap();
        for rule in [
            "Edit(**/.claude/settings.json)",
            "Edit(**/.claude/skills/**)",
            "Edit(**/.mcp.json)",
            "Edit(**/tools/run.js)",
            "Edit(**/a ?b?/?c?.sh)",
        ] {
            assert!(ask.iter().any(|r| r == rule), "{rule} in {ask:?}");
        }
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
}
