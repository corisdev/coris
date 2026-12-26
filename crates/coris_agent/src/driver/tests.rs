//! The driver against the scripted fake agent, in process (research R3).
//! Compiled twice: as `tests` over version 1 of the protocol and as
//! `tests_v2` over version 2.

use std::collections::HashMap;
use std::time::Duration;

use super::*;
use crate::testing::{Script, Step};
use crate::{
    Attachment, AttachmentSource, AttachmentState, Command, Notice, OutgoingMessage,
    PermissionOptionKind, PlanStatus, SendState, ToolCall, ToolKind, ToolStatus, TurnRecord,
};

/// The run over version 2.
fn over_v2() -> bool {
    module_path!().ends_with("tests_v2")
}

fn agent() -> AgentDefinition {
    AgentDefinition {
        id: "fake".into(),
        name: "Fake".into(),
        acp: Some(Command::new("coris-fake-agent", &[])),
        cli: None,
        env: Default::default(),
        install: None,
    }
}

fn fast() -> Timeouts {
    Timeouts {
        still_starting: Duration::from_secs(20),
        file_answer: Duration::from_millis(200),
        cancel_end: Duration::from_millis(300),
        remote_quiet: Duration::from_millis(400),
        task_stop: Duration::from_millis(300),
    }
}

/// The events of one process, with a mirror of each session's transcript.
struct Harness {
    process: AgentProcess,
    events: UnboundedReceiver<AgentEvent>,
    seen: Vec<AgentEvent>,
    mirrors: HashMap<SessionId, Conversation>,
    states: HashMap<SessionId, SessionState>,
    tasks: HashMap<SessionId, crate::TaskList>,
}

impl Harness {
    fn new(script: Script) -> Self {
        Self::with(script, fast())
    }

    fn with(mut script: Script, timeouts: Timeouts) -> Self {
        script.v2 = over_v2();
        let (process, events) = AgentProcess::in_process_with(agent(), script, (timeouts, true));
        Harness {
            process,
            events,
            seen: Vec::new(),
            mirrors: HashMap::new(),
            states: HashMap::new(),
            tasks: HashMap::new(),
        }
    }

    /// The next event, within 5 s.
    fn next(&mut self) -> Option<AgentEvent> {
        let event = futures::executor::block_on(async {
            let mut timeout = sleep(Duration::from_secs(5)).fuse();
            futures::select! {
                event = self.events.next() => event,
                _ = timeout => None,
            }
        })?;
        if let AgentEvent::Session { session, event } = &event {
            match event {
                SessionEvent::Conversation(changes) => {
                    let mirror = self.mirrors.entry(session.clone()).or_default();
                    for (change, entry) in changes {
                        mirror.mirror(*change, entry.clone());
                    }
                }
                SessionEvent::State(state) => {
                    self.states.insert(session.clone(), state.clone());
                }
                SessionEvent::Task(change) => {
                    let list = self.tasks.entry(session.clone()).or_default();
                    list.apply(change.clone());
                }
                SessionEvent::Cleared => {
                    self.mirrors
                        .insert(session.clone(), Conversation::default());
                }
                _ => {}
            }
        }
        self.seen.push(event.clone());
        Some(event)
    }

    /// Reads events until one matches; panics after 5 s without it.
    fn until(&mut self, what: &str, pred: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        loop {
            match self.next() {
                Some(event) if pred(&event) => return event,
                Some(_) => {}
                None => panic!("no event `{what}`; saw {:#?}", self.seen),
            }
        }
    }

    fn until_state(&mut self, id: &SessionId, state: SessionState) {
        let want = state.clone();
        self.until(&format!("{state:?}"), |e| {
            matches!(e, AgentEvent::Session { session, event: SessionEvent::State(s) } if session == id && *s == want)
        });
    }

    fn ready(&mut self) {
        self.until("ready", |e| *e == AgentEvent::Process(ProcessEvent::Ready));
    }

    fn open(&mut self, dir: &Path) -> SessionId {
        let id = SessionId::new();
        self.process.open(id.clone(), dir.to_path_buf(), None);
        self.until_state(&id, SessionState::Idle);
        id
    }

    fn turn(&mut self, id: &SessionId, text: &str) {
        self.process.prompt(id, text.into());
        self.until_state(id, SessionState::Running);
        self.until_state(id, SessionState::Idle);
    }

    fn entries(&self, id: &SessionId) -> Vec<Entry> {
        self.mirrors
            .get(id)
            .map(|c| c.entries().to_vec())
            .unwrap_or_default()
    }

    fn agent_text(&self, id: &SessionId) -> Vec<String> {
        self.entries(id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Agent { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    fn pending_request(&mut self, id: &SessionId) -> PermissionRequest {
        self.until_state(id, SessionState::NeedsApproval);
        self.mirrors[id]
            .oldest_pending()
            .cloned()
            .expect("a pending request")
    }
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn start_emits_starting_then_ready() {
    let mut h = Harness::new(Script::new());
    assert_eq!(h.next(), Some(AgentEvent::Process(ProcessEvent::Starting)));
    assert_eq!(h.next(), Some(AgentEvent::Process(ProcessEvent::Ready)));
}

#[test]
fn a_prompt_streams_text_thought_and_plan_in_order_then_idles() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::say("m1", &["Hel", "lo"]),
            Step::think(&["thinking"]),
            Step::plan(&[("step", PlanStatus::InProgress)]),
            Step::say("m2", &["Bye"]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "hi");
    let kinds: Vec<&str> = h
        .entries(&id)
        .iter()
        .map(|e| match e {
            Entry::User { .. } => "user",
            Entry::Agent { .. } => "agent",
            Entry::Thought { .. } => "thought",
            Entry::Plan { .. } => "plan",
            Entry::TurnEnd { .. } => "end",
            _ => "other",
        })
        .collect();
    // The turn ends with when it ended.
    assert_eq!(kinds, ["user", "agent", "thought", "plan", "agent", "end"]);
    assert_eq!(h.agent_text(&id), ["Hello", "Bye"]);
    // A second prompt works.
    h.turn(&id, "again");
    assert_eq!(h.agent_text(&id).len(), 4);
}

#[test]
fn two_sessions_on_one_process_get_their_own_events() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt("one", vec![Step::say("", &["first"])])
        .on_prompt("two", vec![Step::say("", &["second"])]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let a = h.open(tmp.path());
    let b = h.open(tmp.path());
    h.turn(&a, "one");
    h.turn(&b, "two");
    assert_eq!(h.agent_text(&a), ["first"]);
    assert_eq!(h.agent_text(&b), ["second"]);
    // One initialize for both (SC-010 shape).
    assert_eq!(
        script.calls().iter().filter(|c| *c == "initialize").count(),
        1
    );
}

#[test]
fn updates_before_the_session_id_are_buffered() {
    let tmp = dir();
    let mut script = Script::new();
    script.before_new = vec![Step::say("", &["early"])];
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    assert_eq!(h.agent_text(&id), ["early"]);
}

/// FR-014: an agent that answers version 1 starts once more with it, and
/// what was asked meanwhile is not lost.
#[test]
fn an_agent_of_version_1_is_started_again_with_it() {
    let tmp = dir();
    let mut script = Script::new().on_prompt("go", vec![Step::say("a1", &["ok"])]);
    script.only_v1 = true;
    let mut h = Harness::new(script.clone());
    // Before the agent is ready.
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert_eq!(h.agent_text(&id), ["ok"]);
    let versions: Vec<String> = h
        .process
        .traffic()
        .iter()
        .filter(|l| l.contains("\"initialize\""))
        .map(|l| l[l.find("protocolVersion").unwrap()..][..18].to_owned())
        .collect();
    let want: &[&str] = if over_v2() {
        &["protocolVersion\":2", "protocolVersion\":1"]
    } else {
        &["protocolVersion\":1"]
    };
    assert_eq!(versions, want);
    let ready = |e: &&AgentEvent| **e == AgentEvent::Process(ProcessEvent::Ready);
    assert_eq!(h.seen.iter().filter(ready).count(), 1);
}

#[test]
fn another_protocol_version_is_refused() {
    let mut script = Script::new();
    let other = if over_v2() { 3 } else { 2 };
    script.protocol_version = Some(other);
    let mut h = Harness::new(script);
    let event = h.until("crash", |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    let AgentEvent::Process(ProcessEvent::Crashed { reason, .. }) = event else {
        unreachable!()
    };
    assert!(reason.contains(&format!("version {other}")), "{reason}");
}

#[test]
fn a_session_opened_while_starting_fails_with_the_process() {
    let mut script = Script::new();
    let other = if over_v2() { 3 } else { 2 };
    script.protocol_version = Some(other);
    let mut h = Harness::new(script);
    let id = SessionId::new();
    h.process.open(id.clone(), "/".into(), None);
    h.until("failed", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::State(SessionState::Failed { .. }),
                ..
            }
        )
    });
    assert!(matches!(
        h.entries(&id).last(),
        Some(Entry::Notice(Notice::Failed { .. }))
    ));
}

/// `088` US3: the picture of a server's tool, over each version, and in the
/// session when it is saved and read again.
#[test]
fn a_tools_picture_comes_with_its_call() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "look",
        Step::mcp_call(
            "t",
            "mcp__browser__browser_take_screenshot",
            serde_json::json!({ "element": "page" }),
            ToolStatus::Completed,
            "Took it",
            Some(crate::testing::png(3, 2)),
        ),
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "look");
    let entries = h.entries(&id);
    let call = entries
        .iter()
        .find_map(|e| match e {
            Entry::Tool(call) => Some(call),
            _ => None,
        })
        .unwrap();
    let mcp = call.mcp.as_ref().unwrap();
    assert_eq!(
        (&*mcp.server, &*mcp.detail, &call.output[..]),
        ("browser", "", &["Took it".to_owned()][..])
    );
    assert_eq!(call.pictures.len(), 1);
    assert_eq!(call.pictures[0].size, Some((3, 2)));
    assert!(call.pictures[0].at > 0);
    let json = serde_json::to_string(call).unwrap();
    assert_eq!(&serde_json::from_str::<ToolCall>(&json).unwrap(), call);
}

#[test]
fn tool_calls_change_in_place() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::tool("t1", ToolKind::Run, "ls", ToolStatus::Running).command("ls"),
            Step::update("t1", None, Some(&["a.rs"])),
            // Re-sent without content: the output is kept.
            Step::tool("t1", ToolKind::Run, "ls", ToolStatus::Running),
            Step::update("t1", Some(ToolStatus::Completed), None),
            Step::update("late", Some(ToolStatus::Failed), None),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let tools: Vec<ToolCall> = h
        .entries(&id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::Tool(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].status, ToolStatus::Completed);
    assert_eq!(tools[0].output, ["a.rs"]);
    assert_eq!(tools[0].command.as_deref(), Some("ls"));
    assert_eq!(
        (tools[1].id.as_str(), tools[1].status),
        ("late", ToolStatus::Failed)
    );
    // The row's statuses arrived in order.
    let statuses: Vec<ToolStatus> = h
        .seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::Conversation(c),
                ..
            } => c.iter().find_map(|(_, e)| match e {
                Entry::Tool(t) if t.id == "t1" => Some(t.status),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(statuses.first(), Some(&ToolStatus::Running));
    assert_eq!(statuses.last(), Some(&ToolStatus::Completed));
}

fn permission_script() -> Script {
    let branch =
        |kind: PermissionOptionKind| (Some(kind), vec![Step::say("", &[&format!("got {kind:?}")])]);
    let ask = match Step::ask_command("t1", "cargo test") {
        Step::AskPermission {
            tool_call,
            title,
            kind,
            command,
            diff,
            mut options,
            ..
        } => {
            options.push((
                "never".into(),
                "Never".into(),
                PermissionOptionKind::RejectAlways,
            ));
            Step::AskPermission {
                tool_call,
                title,
                kind,
                command,
                diff,
                options,
                plan: None,
                branches: vec![
                    branch(PermissionOptionKind::AllowOnce),
                    branch(PermissionOptionKind::AllowAlways),
                    branch(PermissionOptionKind::RejectOnce),
                    branch(PermissionOptionKind::RejectAlways),
                ],
            }
        }
        _ => unreachable!(),
    };
    Script::new().on_prompt("*", vec![ask, Step::say("", &["after"])])
}

#[test]
fn each_option_kind_reaches_the_agent() {
    let tmp = dir();
    for (option, kind) in [
        ("allow", PermissionOptionKind::AllowOnce),
        ("always", PermissionOptionKind::AllowAlways),
        ("deny", PermissionOptionKind::RejectOnce),
        ("never", PermissionOptionKind::RejectAlways),
    ] {
        let script = permission_script();
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.process.prompt(&id, "go".into());
        let request = h.pending_request(&id);
        assert_eq!(request.command.as_deref(), Some("cargo test"));
        assert_eq!(request.options.len(), 4);
        h.process.decide(&id, request.id, Some(option.into()));
        h.until_state(&id, SessionState::Idle);
        assert!(script.calls().contains(&format!("permission:{kind:?}")));
        assert_eq!(h.agent_text(&id).concat(), format!("got {kind:?}after"));
        assert_eq!(
            h.mirrors[&id].permission(request.id).unwrap().state,
            PermissionState::Decided {
                option: option.into(),
                kind
            }
        );
    }
}

#[test]
fn a_foreign_or_stale_option_is_ignored_and_nothing_answers_alone() {
    let tmp = dir();
    let script = permission_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    let other = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let request = h.pending_request(&id);
    h.process
        .decide(&id, request.id, Some("not-an-option".into()));
    h.process.decide(&other, request.id, Some("allow".into()));
    h.process.decide(&id, RequestId(999), Some("allow".into()));
    // No timer answers it (US3.7).
    std::thread::sleep(Duration::from_millis(400));
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    assert!(!script.calls().iter().any(|c| c.starts_with("permission:")));
    assert_eq!(h.states[&id], SessionState::NeedsApproval);
    h.process.decide(&id, request.id, Some("allow".into()));
    h.until_state(&id, SessionState::Idle);
    // A decided request is not decided again.
    h.process.decide(&id, request.id, Some("deny".into()));
    assert_eq!(
        script
            .calls()
            .iter()
            .filter(|c| c.starts_with("permission:"))
            .count(),
        1
    );
}

#[test]
fn a_replaced_request_becomes_cancelled() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![Step::AskPermission {
            tool_call: "t1".into(),
            title: "first".into(),
            kind: ToolKind::Run,
            command: None,
            diff: None,
            options: vec![("ok".into(), "OK".into(), PermissionOptionKind::AllowOnce)],
            plan: None,
            branches: vec![],
        }],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let first = h.pending_request(&id);
    // A second request on the same tool call, as the driver sees it.
    let (reply, _) = futures::channel::oneshot::channel::<()>();
    drop(reply);
    let mut conversation = h.mirrors[&id].clone();
    let changes = conversation.apply(Update::Permission(PermissionRequest {
        id: RequestId(first.id.0 + 100),
        ..first.clone()
    }));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        conversation.permission(first.id).unwrap().state,
        PermissionState::Cancelled
    );
    h.process.decide(&id, first.id, Some("ok".into()));
    h.until_state(&id, SessionState::Idle);
}

#[test]
fn needs_approval_enters_and_leaves_and_cancel_answers_cancelled() {
    let tmp = dir();
    let script = permission_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let request = h.pending_request(&id);
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    assert!(script.calls().contains(&"permission:cancelled".to_owned()));
    assert_eq!(
        h.mirrors[&id].permission(request.id).unwrap().state,
        PermissionState::Cancelled
    );
    assert!(h.entries(&id).contains(&Entry::Notice(Notice::Stopped)));
}

fn policy_with(dir: &Path, permissions: serde_json::Value) -> Policy {
    use crate::permissions::{LayerSource, PermissionLayer, PermissionValues};
    let (layer, _) = PermissionLayer::parse(&permissions);
    Policy {
        values: PermissionValues::combine(&[(LayerSource::User, layer)], None),
        roots: vec![(dir.canonicalize().unwrap(), true)],
        workdir: dir.canonicalize().unwrap(),
        workdir_trusted: true,
        guarded: Vec::new(),
    }
}

/// A turn the policy answers: no NeedsApproval, the request recorded
/// decided with its reason.
fn decided_turn(h: &mut Harness, id: &SessionId) -> PermissionRequest {
    h.seen.clear();
    h.turn(id, "go");
    assert!(
        !h.seen.iter().any(|e| matches!(e,
            AgentEvent::Session { session, event: SessionEvent::State(SessionState::NeedsApproval) }
            if session == id)),
        "the policy should answer without asking"
    );
    h.entries(id)
        .into_iter()
        .rev()
        .find_map(|e| match e {
            Entry::Permission(p) => Some(p),
            _ => None,
        })
        .expect("a recorded request")
}

#[test]
fn the_policy_answers_deny_and_allow_rules_before_any_card() {
    let tmp = dir();
    for (rule, kind) in [
        ("deny", PermissionOptionKind::RejectOnce),
        ("allow", PermissionOptionKind::AllowOnce),
    ] {
        let script = permission_script();
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.process.set_policy(
            &id,
            policy_with(
                tmp.path(),
                serde_json::json!({ "rules": [{ "kind": rule, "pattern": "cargo *" }] }),
            ),
        );
        let request = decided_turn(&mut h, &id);
        assert!(script.calls().contains(&format!("permission:{kind:?}")));
        assert!(matches!(request.state, PermissionState::Decided { kind: k, .. } if k == kind));
        let reason = request.reason.expect("a reason");
        assert!(reason.contains("`cargo *`"), "{reason}");
        assert_eq!(h.mirrors[&id].pending_permissions(), 0);
    }
}

#[test]
fn a_new_policy_applies_to_the_next_request() {
    let tmp = dir();
    let script = permission_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process
        .set_policy(&id, policy_with(tmp.path(), serde_json::json!({})));
    h.process.prompt(&id, "go".into());
    let request = h.pending_request(&id);
    assert_eq!(request.reason, None);
    h.process.decide(&id, request.id, Some("allow".into()));
    h.until_state(&id, SessionState::Idle);
    h.process.set_policy(
        &id,
        policy_with(tmp.path(), serde_json::json!({ "run_command": "deny" })),
    );
    let request = decided_turn(&mut h, &id);
    assert_eq!(
        request.reason.as_deref(),
        Some("Refused: Run terminal commands is set to Deny")
    );
}

#[test]
fn an_allow_without_an_allow_once_option_still_asks() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![Step::AskPermission {
            tool_call: "t1".into(),
            title: "Run ls".into(),
            kind: ToolKind::Run,
            command: Some("ls".into()),
            diff: None,
            options: vec![(
                "always".into(),
                "Always".into(),
                PermissionOptionKind::AllowAlways,
            )],
            plan: None,
            branches: vec![],
        }],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_policy(
        &id,
        policy_with(tmp.path(), serde_json::json!({ "mode": "auto" })),
    );
    h.process.prompt(&id, "go".into());
    let request = h.pending_request(&id);
    assert_eq!(request.state, PermissionState::Pending);
}

/// Answers each file request as the UI would, with an optional buffer.
fn answer_files(h: &mut Harness, buffer: Option<&str>, written: bool) {
    loop {
        match h.next() {
            Some(AgentEvent::Session {
                event: SessionEvent::FileReadRequested { request, .. },
                ..
            }) => h.process.answer_read(request, buffer.map(str::to_owned)),
            Some(AgentEvent::Session {
                event: SessionEvent::FileWriteRequested { request, .. },
                ..
            }) => h.process.answer_write(request, written),
            Some(AgentEvent::Session {
                event: SessionEvent::State(SessionState::Idle),
                ..
            }) => return,
            Some(_) => {}
            None => panic!("the turn did not end: {:#?}", h.seen),
        }
    }
}

#[test]
fn reads_outside_the_folder_are_refused() {
    let tmp = dir();
    let outside = dir();
    std::fs::write(outside.path().join("secret"), "no").unwrap();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::Read {
                path: outside.path().join("secret"),
                line: None,
                limit: None,
            },
            Step::Read {
                path: tmp
                    .path()
                    .join("../")
                    .join(outside.path().file_name().unwrap())
                    .join("secret"),
                line: None,
                limit: None,
            },
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    answer_files(&mut h, None, false);
    let texts = h.agent_text(&id).concat();
    assert!(texts.starts_with("read error"), "{texts}");
    assert!(!texts.contains("read: no"));
}

#[test]
fn a_read_gets_the_unsaved_buffer_or_the_disk_after_the_wait() {
    // Version 2 has no files of the client.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "1\n2\n3\n").unwrap();
    let script = Script::new().on_prompt(
        "*",
        vec![Step::Read {
            path: file.clone(),
            line: Some(2),
            limit: Some(1),
        }],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    answer_files(&mut h, Some("one\ntwo (unsaved)\nthree\n"), false);
    assert_eq!(h.agent_text(&id), ["read: two (unsaved)\n"]);

    // Unanswered, the disk text after the wait.
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Idle);
    assert_eq!(h.agent_text(&id), ["read: 2\n"]);
}

#[test]
fn writes_land_and_are_reported_and_outside_writes_are_refused() {
    // Version 2 has no files of the client.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let outside = dir();
    let inside = tmp.path().join("src/new.txt");
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::Write {
                path: outside.path().join("x"),
                text: "bad".into(),
            },
            Step::Write {
                path: inside.clone(),
                text: "hello\n".into(),
            },
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    answer_files(&mut h, None, false);
    assert!(!outside.path().join("x").exists());
    assert_eq!(std::fs::read_to_string(&inside).unwrap(), "hello\n");
    let texts = h.agent_text(&id).concat();
    assert!(
        texts.starts_with("write error") && texts.ends_with("write ok"),
        "{texts}"
    );
    assert!(h.seen.iter().any(|e| matches!(e,
        AgentEvent::Session { event: SessionEvent::FileChanged { before: None, after: Some(a), source: ChangeSource::FsWrite, turn: 1, .. }, .. } if a == "hello\n")));
    assert!(matches!(
        h.entries(&id).as_slice(),
        [.., Entry::TurnSummary { turn: 1 }, Entry::TurnEnd { .. }]
    ));
}

#[test]
fn an_edit_behind_corises_back_is_captured() {
    let tmp = dir();
    let file = tmp.path().join("notes.md");
    std::fs::write(&file, "old\n").unwrap();
    let script = Script::new().on_prompt(
        "*",
        vec![Step::EditBehindBack {
            tool_call: "e1".into(),
            path: file.clone(),
            text: "new\n".into(),
        }],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let canonical = std::fs::canonicalize(&file).unwrap();
    assert!(h.seen.iter().any(|e| *e
        == AgentEvent::Session {
            session: id.clone(),
            event: SessionEvent::FileChanged {
                turn: 1,
                path: canonical.clone(),
                before: Some("old\n".into()),
                after: Some("new\n".into()),
                source: ChangeSource::Snapshot,
            }
        }));
}

#[test]
fn stop_ends_the_turn_and_the_abort_error_counts_as_stopped() {
    let tmp = dir();
    for step in [Step::WaitCancel, Step::AbortError] {
        let script = Script::new().on_prompt("*", vec![Step::say("", &["working"]), step]);
        let mut h = Harness::new(script);
        h.ready();
        let id = h.open(tmp.path());
        h.process.prompt(&id, "go".into());
        h.until("text", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Conversation(c), .. } if c.iter().any(|(_, e)| matches!(e, Entry::Agent { .. }))));
        h.process.cancel(&id);
        h.until_state(&id, SessionState::Idle);
        assert!(matches!(
            h.entries(&id).as_slice(),
            [.., Entry::Notice(Notice::Stopped), Entry::TurnEnd { .. }]
        ));
    }
}

#[test]
fn a_turn_the_agent_does_not_stop_ends_locally() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::Sleep(3_000), Step::say("", &["late"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    assert!(matches!(
        h.entries(&id).as_slice(),
        [.., Entry::Notice(Notice::Stopped), Entry::TurnEnd { .. }]
    ));
}

fn resume(script: Script) -> (Harness, SessionId) {
    let tmp = dir();
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process.open(
        id.clone(),
        tmp.path().to_path_buf(),
        Some("fake-old".into()),
    );
    h.until_state(&id, SessionState::Idle);
    (h, id)
}

#[test]
fn load_drops_the_replayed_history() {
    let script = Script::new().supports_load(true, vec![Step::say("", &["old history"])]);
    let (h, id) = resume(script.clone());
    assert!(h.entries(&id).is_empty(), "{:?}", h.entries(&id));
    assert!(script.calls().contains(&"session/load:fake-old".to_owned()));
    assert!(h.seen.contains(&AgentEvent::Session {
        session: id,
        event: SessionEvent::AgentSessionId("fake-old".into())
    }));
}

#[test]
fn resume_is_used_without_load() {
    // Every agent of version 2 replays.
    if over_v2() {
        return;
    }
    let mut script = Script::new();
    script.resume = true;
    let (h, id) = resume(script.clone());
    assert!(
        script
            .calls()
            .contains(&"session/resume:fake-old".to_owned())
    );
    assert!(h.entries(&id).is_empty());
}

#[test]
fn an_agent_that_cannot_resume_starts_a_new_conversation() {
    // Every agent of version 2 resumes.
    if over_v2() {
        return;
    }
    let (h, id) = resume(Script::new());
    assert_eq!(
        h.entries(&id),
        [
            Entry::Notice(Notice::CannotResume),
            Entry::Notice(Notice::NewConversation)
        ]
    );
}

#[test]
fn a_failed_load_loses_the_context_and_starts_anew() {
    let mut script = Script::new().supports_load(true, vec![]);
    script.load_fails = true;
    let (h, id) = resume(script);
    assert_eq!(h.entries(&id)[0], Entry::Notice(Notice::ContextLost));
    assert!(h.seen.iter().any(|e| matches!(e, AgentEvent::Session { event: SessionEvent::AgentSessionId(a), .. } if a == "fake-1")));
}

#[test]
fn a_session_without_a_copy_shows_the_replay_but_records_no_change() {
    let tmp = dir();
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "new\n").unwrap();
    let replay = vec![
        Step::say("", &["old history"]),
        Step::tool("t1", ToolKind::Edit, "Edit a.txt", ToolStatus::Completed)
            .locations(vec![file.clone()])
            .diff(file.clone(), Some("old\n"), "new\n"),
    ];
    let mut h = Harness::new(Script::new().supports_load(true, replay));
    h.ready();
    let id = SessionId::new();
    h.process.open_after(
        id.clone(),
        tmp.path().to_path_buf(),
        Some("fake-old".into()),
        0,
        true,
        Vec::new(),
    );
    h.until_state(&id, SessionState::Idle);
    assert_eq!(h.agent_text(&id), ["old history"]);
    assert!(
        !h.seen.iter().any(|e| matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::FileChanged { .. },
                ..
            }
        )),
        "a replayed edit is not a change to review"
    );
}

#[test]
fn sessions_are_listed_per_folder_and_an_agent_that_cannot_list_lists_none() {
    let (a, b) = (dir(), dir());
    let mut script = Script::new();
    script.listed = vec![
        (
            "cli-1".into(),
            a.path().to_path_buf(),
            "Fix tax rounding".into(),
            "2026-12-12T16:22:28Z".into(),
        ),
        (
            "cli-2".into(),
            b.path().to_path_buf(),
            "Elsewhere".into(),
            "".into(),
        ),
    ];
    let mut h = Harness::new(script.clone());
    h.ready();
    h.process.list_sessions(a.path().to_path_buf());
    let listed = h.until("listed", |e| matches!(e, AgentEvent::Listed { .. }));
    assert_eq!(
        listed,
        AgentEvent::Listed {
            cwd: a.path().to_path_buf(),
            sessions: vec![crate::ListedSession {
                agent_session_id: "cli-1".into(),
                cwd: a.path().to_path_buf(),
                title: Some("Fix tax rounding".into()),
                updated_at: Some(1_797_092_548_000),
            }],
        }
    );

    let mut h = Harness::new(Script::new());
    h.ready();
    h.process.list_sessions(a.path().to_path_buf());
    let listed = h.until("listed", |e| matches!(e, AgentEvent::Listed { .. }));
    assert!(matches!(listed, AgentEvent::Listed { sessions, .. } if sessions.is_empty()));
}

#[test]
fn quota_comes_at_start_on_refresh_and_when_the_agent_pushes_it() {
    let tmp = dir();
    let mut script = Script::new().on_prompt(
        "go",
        vec![Step::Quota(vec![(
            "Plan usage".into(),
            vec![("5-hour limit".into(), 91, None)],
        )])],
    );
    script.quota = Some(vec![(
        "Plan usage".into(),
        vec![
            ("5-hour limit".into(), 38, Some(60)),
            ("Weekly limit".into(), 61, None),
        ],
    )]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let is_quota = |e: &AgentEvent| matches!(e, AgentEvent::Quota(_));
    let first = match h.seen.iter().find(|e| is_quota(e)).cloned() {
        Some(e) => e,
        None => h.until("the snapshot", is_quota),
    };
    let AgentEvent::Quota(pools) = first else {
        unreachable!()
    };
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].label.as_deref(), Some("Plan usage"));
    let meters = &pools[0].meters;
    assert_eq!(meters[0].label.as_deref(), Some("5-hour limit"));
    assert_eq!(meters[0].used_percent, Some(38));
    let reset = meters[0].resets_at.expect("a reset time");
    let now = crate::now_millis();
    assert!(reset > now && reset <= now + 61_000, "{reset} vs {now}");
    assert_eq!(meters[1].resets_at, None);
    assert_eq!(crate::tightest_limit(&pools), Some(61));

    h.seen.clear();
    h.process.refresh_quota();
    h.until("the refresh", |e| matches!(e, AgentEvent::Quota(_)));
    assert_eq!(
        log.calls().iter().filter(|c| *c == "quota/status").count(),
        2
    );

    let id = h.open(tmp.path());
    h.seen.clear();
    h.turn(&id, "go");
    assert!(h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Quota(p) if crate::tightest_limit(p) == Some(91)
    )));

    // An agent without the capability is never asked.
    let plain = Script::new();
    let log = plain.clone();
    let mut h = Harness::new(plain);
    h.ready();
    h.process.refresh_quota();
    let id = h.open(tmp.path());
    h.turn(&id, "hi");
    assert!(!h.seen.iter().any(|e| matches!(e, AgentEvent::Quota(_))));
    assert!(!log.calls().iter().any(|c| c == "quota/status"));
}

#[test]
fn usage_comes_from_usage_updates_and_the_prompt_response() {
    let tmp = dir();
    let mut script = Script::new().on_prompt(
        "go",
        vec![Step::Usage {
            used: 29_000,
            size: 200_000,
            cost_cents: Some(84),
        }],
    );
    script.turn_usage = Some((184_000, 12_000));
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let usages: Vec<SessionUsage> = h
        .seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::Usage(u),
                ..
            } => Some(u.clone()),
            _ => None,
        })
        .collect();
    let turn = crate::TurnTokens {
        input: 184_000,
        output: 12_000,
        ..Default::default()
    };
    assert_eq!(
        usages,
        [
            SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: None,
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
                ..Default::default()
            },
            SessionUsage {
                context: None,
                tokens: Some((184_000, 12_000)),
                cost: None,
                spent: None,
                last_turn: Some(turn),
                session_tokens: Some(turn),
            },
        ]
    );
}

#[test]
fn the_agent_titles_the_session_and_lists_its_commands() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "go",
        vec![
            Step::Title("  ".into()),
            Step::Title(" Fix tax rounding ".into()),
            Step::Commands(vec![
                ("/review".into(), "Review the changes".into(), None),
                (
                    "speckit-plan".into(),
                    "Plan a feature".into(),
                    Some("feature".into()),
                ),
            ]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let titles: Vec<&str> = h
        .seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::Title(t),
                ..
            } => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["Fix tax rounding"]);
    let commands = h.seen.iter().find_map(|e| match e {
        AgentEvent::Session {
            event: SessionEvent::Commands(c),
            ..
        } => Some(c.clone()),
        _ => None,
    });
    assert_eq!(
        commands.unwrap(),
        [
            SlashCommand {
                name: "review".into(),
                description: "Review the changes".into(),
                hint: None,
            },
            SlashCommand {
                name: "speckit-plan".into(),
                description: "Plan a feature".into(),
                hint: Some("feature".into()),
            },
        ]
    );
}

#[test]
fn a_garbage_line_is_skipped() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::Garbage("this is not json".into()),
            Step::say("", &["fine"]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert_eq!(h.agent_text(&id), ["fine"]);
}

#[test]
fn an_exit_mid_turn_disconnects_the_session() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["bye"]), Step::Exit(1)]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until("crash", |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    assert!(h.seen.contains(&AgentEvent::Session {
        session: id.clone(),
        event: SessionEvent::Connected(false)
    }));
    assert_eq!(h.states[&id], SessionState::Idle);
    assert!(matches!(
        h.entries(&id).last(),
        Some(Entry::Notice(Notice::Disconnected { .. }))
    ));
}

#[test]
fn login_needed_then_authenticate() {
    let tmp = dir();
    let mut script = Script::new();
    script.login = true;
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until("failed", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::State(SessionState::Failed { .. }),
                ..
            }
        )
    });
    let Some(Entry::Notice(Notice::LoginNeeded { methods, .. })) = h.entries(&id).last().cloned()
    else {
        panic!("{:?}", h.entries(&id));
    };
    assert_eq!(methods[0].id, "fake-login");
    h.process.authenticate("fake-login".into());
    let again = h.open(tmp.path());
    assert!(script.calls().contains(&"authenticate".to_owned()));
    assert!(h.states[&again] == SessionState::Idle);
}

#[test]
fn modes_and_the_model_reach_the_agent() {
    let tmp = dir();
    let mut script = Script::new();
    script.modes = vec![
        ("bypassPermissions".into(), "Bypass".into()),
        ("default".into(), "Ask".into()),
    ];
    script.models = vec![
        ("small".into(), "Small".into()),
        ("big".into(), "Big".into()),
    ];
    script.efforts = vec![("low".into(), "Low".into()), ("high".into(), "High".into())];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    let modes = h
        .seen
        .iter()
        .find_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::Modes(m),
                ..
            } => Some(m.clone()),
            _ => None,
        })
        .unwrap();
    // The mode that skips permissions is listed last.
    assert_eq!(modes.available.last().unwrap().id, "bypassPermissions");
    assert!(modes.available.last().unwrap().skips_permissions);
    h.process.set_mode(&id, "default".into());
    h.until("mode", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Modes(m), .. } if m.current.as_deref() == Some("default")));
    h.process.set_config(&id, "model".into(), "big".into());
    h.until("config", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Config(c), .. } if c[0].current == "big"));
    // The categories tell the model from the effort; each keeps its value.
    h.process.set_config(&id, "effort".into(), "high".into());
    h.until("effort", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::Config(c), .. }
            if c.len() == 2
                && c[0].kind == crate::ConfigKind::Model
                && c[0].current == "big"
                && c[1].kind == crate::ConfigKind::Effort
                && c[1].current_name() == "High")
    });
    assert!(
        script
            .calls()
            .contains(&"session/set_mode:default".to_owned())
    );
    assert!(
        script
            .calls()
            .contains(&"session/set_config_option:model=big".to_owned())
    );
}

#[test]
fn a_mode_and_a_model_chosen_while_opening_are_sent_once_open() {
    let tmp = dir();
    let mut script = Script::new();
    script.modes = vec![
        ("default".into(), "Ask".into()),
        ("plan".into(), "Plan".into()),
    ];
    script.models = vec![
        ("small".into(), "Small".into()),
        ("big".into(), "Big".into()),
    ];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.process.set_mode(&id, "plan".into());
    h.process.set_config(&id, "model".into(), "small".into());
    h.process.set_config(&id, "model".into(), "big".into());
    h.until("plan", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Modes(m), .. } if m.current.as_deref() == Some("plan")));
    h.until("big", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Config(c), .. } if c[0].current == "big"));
    let calls = script.calls();
    assert!(calls.contains(&"session/set_mode:plan".to_owned()));
    // Only the last value of an option goes out.
    assert!(!calls.contains(&"session/set_config_option:model=small".to_owned()));
}

#[test]
fn the_agent_gets_prompts_only_from_the_user() {
    let tmp = dir();
    let script = Script::new()
        .supports_load(true, vec![Step::say("", &["replayed"])])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let a = h.open(tmp.path());
    h.turn(&a, "first");
    // Restore and reconnect a session, and open a second one.
    let restored = SessionId::new();
    h.process.open(
        restored.clone(),
        tmp.path().to_path_buf(),
        Some("fake-1".into()),
    );
    h.until_state(&restored, SessionState::Idle);
    let b = h.open(tmp.path());
    h.turn(&b, "second");
    let prompts: Vec<String> = script
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("session/prompt"))
        .collect();
    assert_eq!(prompts, ["session/prompt:first", "session/prompt:second"]);
}

#[test]
fn shutdown_stops_and_reports_idle() {
    let h = Harness::new(Script::new());
    let Harness {
        process,
        mut events,
        ..
    } = h;
    process.stop_idle();
    let all: Vec<AgentEvent> = futures::executor::block_on(events.by_ref().collect());
    assert!(all.contains(&AgentEvent::Process(ProcessEvent::Stopped { idle: true })));
}

#[test]
fn the_path_rule_resolves_missing_files_through_their_parent() {
    let tmp = dir();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    assert!(contained(std::slice::from_ref(&root), &root.join("new/dir/file.rs")).is_ok());
    assert!(contained(std::slice::from_ref(&root), Path::new("relative.rs")).is_err());
    assert!(contained(std::slice::from_ref(&root), &root.join("../escape")).is_err());
}

#[test]
fn line_and_limit_are_one_based() {
    assert_eq!(slice_lines("a\nb\nc\n", Some(2), None).unwrap(), "b\nc\n");
    assert_eq!(
        slice_lines("a\nb\nc\n", Some(1), Some(2)).unwrap(),
        "a\nb\n"
    );
    assert!(slice_lines("a\n", Some(5), None).is_err());
    assert_eq!(slice_lines("", Some(1), None).unwrap(), "");
}

fn user_state(h: &Harness, id: &SessionId) -> Option<SendState> {
    h.entries(id).iter().rev().find_map(|e| match e {
        Entry::User { state, .. } => Some(state.clone()),
        _ => None,
    })
}

fn saw(h: &Harness, id: &SessionId, wanted: impl Fn(&SessionEvent) -> bool) -> bool {
    h.seen.iter().any(
        |e| matches!(e, AgentEvent::Session { session, event } if session == id && wanted(event)),
    )
}

#[test]
fn a_late_first_update_leaves_the_prompt_sending_until_it_is_accepted() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::AcceptLate(300), Step::say("", &["ok"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    assert!(!saw(&h, &id, |e| matches!(e, SessionEvent::Accepted)));
    h.until("accepted", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Accepted,
                ..
            }
        )
    });
    h.until_state(&id, SessionState::Idle);
    assert_eq!(user_state(&h, &id), Some(SendState::Sent));
}

fn send_failures(h: &Harness, id: &SessionId) -> usize {
    h.seen
        .iter()
        .filter(|e| {
            matches!(e, AgentEvent::Session { session, event: SessionEvent::SendFailed { .. } } if session == id)
        })
        .count()
}

#[test]
fn a_refused_prompt_fails_the_message_and_a_retry_sends_the_same_text_again() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::RefusePrompt("nope".into())]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(send_failures(&h, &id), 1);
    assert!(matches!(
        user_state(&h, &id),
        Some(SendState::Failed { .. })
    ));
    // The failed turn leaves no end row.
    assert!(
        !h.entries(&id)
            .iter()
            .any(|e| matches!(e, Entry::TurnEnd { .. }))
    );
    // A retry is the same text: one user row, sending again, and a second line.
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(send_failures(&h, &id), 2);
    let users = h
        .entries(&id)
        .iter()
        .filter(|e| matches!(e, Entry::User { .. }))
        .count();
    assert_eq!(users, 1);
    let lines: Vec<String> = log
        .calls()
        .into_iter()
        .filter(|c| c == "session/prompt:go")
        .collect();
    assert_eq!(lines.len(), 2);
}

#[test]
fn a_prompt_sent_while_starting_is_applied_and_sent_once_ready() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["hi"])]);
    let mut h = Harness::new(script);
    let id = SessionId::new();
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.process.prompt(&id, "early".into());
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(h.agent_text(&id), ["hi"]);
    assert_eq!(user_state(&h, &id), Some(SendState::Sent));
}

#[test]
fn an_exit_before_acceptance_fails_the_send() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::AcceptLate(200), Step::Exit(1)]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until("send failed", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::SendFailed { .. },
                ..
            }
        )
    });
    assert!(matches!(
        user_state(&h, &id),
        Some(SendState::Failed { .. }) | None
    ));
}

#[test]
fn a_turn_records_its_model_and_the_cost_it_added() {
    let tmp = dir();
    let usage = |cost| Step::Usage {
        used: 10,
        size: 100,
        cost_cents: Some(cost),
    };
    let mut script = Script::new()
        .on_prompt("one", vec![Step::say("", &["a"]), usage(100)])
        .on_prompt(
            "two",
            vec![
                Step::tool("t1", ToolKind::Read, "Read", ToolStatus::Completed),
                usage(250),
            ],
        );
    script.models = vec![("m1".into(), "Model One".into())];
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.turn(&id, "two");
    let records: Vec<TurnRecord> = h
        .entries(&id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::TurnEnd { record, .. } => Some(record),
            _ => None,
        })
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].model.as_deref(), Some("Model One"));
    // The first turn has no cost before it, so none is claimed.
    assert_eq!(records[0].cost, None);
    assert_eq!(records[1].cost, Some((150, "USD".to_owned())));
    assert_eq!(records[1].steps, 1);
}

#[test]
fn a_prompt_goes_out_as_the_parts_the_agent_accepts() {
    let tmp = dir();
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "hello").unwrap();
    for (embedded, expected) in [(true, "embedded"), (false, "link")] {
        let script = Script::new()
            .on_prompt("*", vec![])
            .caps(true, embedded, false, false, false);
        let log = script.clone();
        let mut h = Harness::new(script);
        h.ready();
        let id = h.open(tmp.path());
        let message = OutgoingMessage {
            text: "look".into(),
            attachments: vec![
                Attachment {
                    id: 1,
                    name: "a.txt".into(),
                    size: 5,
                    source: AttachmentSource::File {
                        path: file.clone(),
                        text: true,
                        content: Some("hello".into()),
                    },
                    state: AttachmentState::Ok,
                },
                Attachment {
                    id: 2,
                    name: "p.png".into(),
                    size: 3,
                    source: AttachmentSource::Image {
                        mime: "image/png".into(),
                        bytes: Some(vec![1, 2, 3].into()),
                    },
                    state: AttachmentState::Ok,
                },
            ],
            ..Default::default()
        };
        h.process.prompt(&id, message);
        h.until_state(&id, SessionState::Running);
        h.until_state(&id, SessionState::Idle);
        let calls = log.calls();
        assert!(
            calls.iter().any(|c| c.starts_with("session/prompt:look")),
            "{calls:?}"
        );
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with(&format!("prompt/part:[{expected} file://"))),
            "{calls:?}"
        );
        assert!(
            calls.contains(&"prompt/part:[image image/png]".to_owned()),
            "{calls:?}"
        );
    }
}

fn steer_script(steering: bool) -> Script {
    Script::new()
        .on_prompt("*", vec![Step::say("", &["working"]), Step::WaitCancel])
        .caps(false, false, false, false, steering)
}

fn running_turn(h: &mut Harness, id: &SessionId) {
    h.process.prompt(id, "go".into());
    h.until("text", |e| matches!(e, AgentEvent::Session { event: SessionEvent::Conversation(c), .. } if c.iter().any(|(_, e)| matches!(e, Entry::Agent { .. }))));
}

#[test]
fn a_steer_joins_the_running_turn_without_stopping_it() {
    let tmp = dir();
    let script = steer_script(true);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    running_turn(&mut h, &id);
    h.process.steer(&id, "also this".into());
    h.until("accepted", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Accepted,
                ..
            }
        )
    });
    assert!(
        log.calls()
            .contains(&"session/steering:also this".to_owned())
    );
    assert!(!log.calls().iter().any(|c| c.starts_with("session/cancel")));
    // The steered message sits after the agent's text, sent, and the turn runs.
    let entries = h.entries(&id);
    assert!(matches!(
        entries.as_slice(),
        [
            Entry::User { .. },
            Entry::Agent { .. },
            Entry::User {
                steered: true,
                state: SendState::Sent,
                ..
            }
        ]
    ));
    assert_eq!(h.states[&id], SessionState::Running);
}

#[test]
fn a_steer_on_an_agent_that_does_not_steer_is_not_sent() {
    // A prompt steers every agent of version 2.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let script = steer_script(false);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    running_turn(&mut h, &id);
    h.process.steer(&id, "also this".into());
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    assert!(
        !log.calls()
            .iter()
            .any(|c| c.starts_with("session/steering"))
    );
    assert_eq!(
        h.entries(&id)
            .iter()
            .filter(|e| matches!(e, Entry::User { .. }))
            .count(),
        1
    );
}

#[test]
fn a_steer_with_no_turn_running_goes_as_a_prompt() {
    let tmp = dir();
    let script = steer_script(true).on_prompt("late", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.steer(&id, "late".into());
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    assert!(log.calls().contains(&"session/prompt:late".to_owned()));
    assert!(
        !log.calls()
            .iter()
            .any(|c| c.starts_with("session/steering"))
    );
}

fn forking() -> Script {
    Script::new()
        .on_prompt("*", vec![Step::say("", &["ok"])])
        .caps(false, false, true, true, false)
        .echo_ids(true)
}

fn fork_cursors(h: &Harness, id: &SessionId) -> Vec<Option<String>> {
    h.entries(id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::User { fork_cursor, .. } => Some(fork_cursor),
            _ => None,
        })
        .collect()
}

#[test]
fn every_echoed_prompt_gets_a_fork_cursor() {
    let tmp = dir();
    let mut h = Harness::new(forking());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.turn(&id, "two");
    assert_eq!(
        fork_cursors(&h, &id),
        [Some("before:u1".to_owned()), Some("before:u2".to_owned())]
    );
}

#[test]
fn a_fork_records_its_cursor_and_leaves_the_source_alone() {
    let tmp = dir();
    let script = forking();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    h.turn(&source, "one");
    let before = h.entries(&source);
    let fork = SessionId::new();
    h.process.fork(
        &source,
        fork.clone(),
        "before:u1".into(),
        tmp.path().to_path_buf(),
    );
    h.until_state(&fork, SessionState::Idle);
    assert!(saw(
        &h,
        &fork,
        |e| matches!(e, SessionEvent::Forked { from } if *from == source)
    ));
    assert!(
        log.calls()
            .iter()
            .any(|c| c.ends_with(":before:u1") && c.starts_with("session/fork:"))
    );
    assert_eq!(h.entries(&source), before);
}

#[test]
fn a_fork_is_refused_when_the_agent_cannot_fork() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    h.turn(&source, "one");
    let fork = SessionId::new();
    h.process.fork(
        &source,
        fork.clone(),
        "before:u1".into(),
        tmp.path().to_path_buf(),
    );
    h.until("failed", |e| {
        matches!(e, AgentEvent::Session { session, event: SessionEvent::State(SessionState::Failed { .. }) } if *session == fork)
    });
    assert!(!log.calls().iter().any(|c| c.starts_with("session/fork")));
}

#[test]
fn clear_closes_the_old_session_and_opens_a_new_one_for_the_same_id() {
    let tmp = dir();
    let script = forking();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    assert!(!h.entries(&id).is_empty());
    h.process.clear(&id);
    h.until("cleared", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Cleared,
                ..
            }
        )
    });
    h.until_state(&id, SessionState::Idle);
    assert!(h.entries(&id).is_empty());
    let calls = log.calls();
    let close = calls.iter().position(|c| c.starts_with("session/close:"));
    assert!(close.is_some(), "{calls:?}");
    // The next turn runs in the new agent session.
    h.turn(&id, "two");
    assert_eq!(h.agent_text(&id), vec!["ok".to_string()]);
}

#[test]
fn clear_sends_no_close_when_the_agent_does_not_offer_it() {
    // Every agent of version 2 closes sessions.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.process.clear(&id);
    h.until("cleared", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Cleared,
                ..
            }
        )
    });
    h.until_state(&id, SessionState::Idle);
    assert!(!log.calls().iter().any(|c| c.starts_with("session/close:")));
    assert!(h.entries(&id).is_empty());
}

fn compaction_of(h: &Harness, id: &SessionId) -> (Option<u64>, Option<u64>) {
    h.entries(id)
        .into_iter()
        .find_map(|e| match e {
            Entry::Compaction { before, after, .. } => Some((before, after)),
            _ => None,
        })
        .expect("a compaction entry")
}

fn compact(id: &str, status: crate::CompactionStatus) -> Step {
    Step::Compact {
        id: id.into(),
        summary: String::new(),
        status,
    }
}

#[test]
fn a_compaction_records_the_context_before_and_after() {
    use crate::CompactionStatus::{Completed, InProgress};
    let tmp = dir();
    let usage = |used| Step::Usage {
        used,
        size: 200_000,
        cost_cents: None,
    };
    let script = Script::new().on_prompt(
        "go",
        vec![
            usage(180_000),
            compact("c1", InProgress),
            compact("c1", Completed),
            usage(21_000),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert_eq!(compaction_of(&h, &id), (Some(180_000), Some(21_000)));
}

#[test]
fn a_compaction_without_usage_reports_has_no_counts() {
    use crate::CompactionStatus::{Completed, InProgress};
    let tmp = dir();
    let script = Script::new().on_prompt(
        "go",
        vec![compact("c1", InProgress), compact("c1", Completed)],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert_eq!(compaction_of(&h, &id), (None, None));
}

/// A permission step of `kind` with allow and deny options.
fn ask(tool_call: &str, kind: ToolKind) -> Step {
    match Step::ask_command(tool_call, "x") {
        Step::AskPermission {
            tool_call,
            title,
            options,
            branches,
            ..
        } => Step::AskPermission {
            tool_call,
            title,
            kind,
            command: None,
            diff: None,
            options,
            plan: None,
            branches,
        },
        _ => unreachable!(),
    }
}

fn side_script() -> Script {
    let mut script = forking()
        .on_prompt(
            "edit",
            vec![
                ask("e1", ToolKind::Edit).then_on(
                    Some(PermissionOptionKind::RejectOnce),
                    vec![Step::say("", &["edit refused"])],
                ),
                ask("c1", ToolKind::Run).then_on(
                    Some(PermissionOptionKind::RejectOnce),
                    vec![Step::say("", &["command refused"])],
                ),
            ],
        )
        .on_prompt("read", vec![ask("r1", ToolKind::Read)]);
    script.modes = vec![
        ("default".into(), "Default".into()),
        ("plan".into(), "Plan Mode".into()),
    ];
    script.delete = true;
    script
}

/// A side chat of `source`, open and idle.
fn side(h: &mut Harness, source: &SessionId, dir: &Path, mode: Option<&str>) -> SessionId {
    let fork = SessionId::new();
    h.process.fork_side(
        source,
        fork.clone(),
        dir.to_path_buf(),
        mode.map(Into::into),
    );
    h.until_state(&fork, SessionState::Idle);
    fork
}

#[test]
fn a_side_chat_forks_at_the_latest_position_in_its_mode_before_any_question() {
    let tmp = dir();
    let script = side_script();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    h.turn(&source, "one");
    let fork = side(&mut h, &source, tmp.path(), Some("plan"));
    assert!(saw(
        &h,
        &fork,
        |e| matches!(e, SessionEvent::Forked { from } if *from == source)
    ));
    h.turn(&fork, "why");
    let calls = log.calls();
    let at = |prefix: &str| calls.iter().position(|c| c.starts_with(prefix));
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("session/fork:") && c.ends_with(':'))
    );
    let (Some(mode), Some(prompt)) = (at("session/set_mode:plan"), at("session/prompt:why")) else {
        panic!("{calls:#?}");
    };
    assert!(mode < prompt, "the mode is set before the question");
}

#[test]
fn a_side_chat_refuses_edits_and_commands_and_asks_for_reads() {
    let tmp = dir();
    let mut h = Harness::new(side_script());
    h.ready();
    let source = h.open(tmp.path());
    let fork = side(&mut h, &source, tmp.path(), None);
    h.turn(&fork, "edit");
    let refused: Vec<_> = h
        .entries(&fork)
        .into_iter()
        .filter_map(|e| match e {
            Entry::Permission(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 2);
    assert!(refused.iter().all(|p| {
        p.reason.as_deref() == Some(crate::READ_ONLY_REASON)
            && matches!(
                p.state,
                PermissionState::Decided {
                    kind: PermissionOptionKind::RejectOnce,
                    ..
                }
            )
    }));
    assert_eq!(h.agent_text(&fork).concat(), "edit refusedcommand refused");

    h.process.prompt(&fork, "read".into());
    let read = h.pending_request(&fork);
    assert_eq!(read.state, PermissionState::Pending);
    h.process.cancel(&fork);
    h.until_state(&fork, SessionState::Idle);

    // Keep as a session lifts the rule: an edit asks again.
    h.process.set_read_only(&fork, false);
    h.process.prompt(&fork, "edit".into());
    assert_eq!(h.pending_request(&fork).state, PermissionState::Pending);
}

#[test]
fn a_side_chat_cannot_write_files() {
    let tmp = dir();
    let path = tmp.path().join("new.txt");
    let mut script = forking().on_prompt(
        "write",
        vec![Step::Write {
            path: path.clone(),
            text: "x".into(),
        }],
    );
    script.delete = true;
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    let fork = side(&mut h, &source, tmp.path(), None);
    h.turn(&fork, "write");
    assert!(!path.exists());
    assert!(h.agent_text(&fork).concat().starts_with("write error"));
}

#[test]
fn closing_a_side_chat_cancels_closes_and_deletes_its_fork() {
    let tmp = dir();
    let mut script = side_script().on_prompt("hold", vec![Step::say("", &["…"]), Step::WaitCancel]);
    script.delete = true;
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    let fork = side(&mut h, &source, tmp.path(), None);
    h.process.prompt(&fork, "hold".into());
    h.until_state(&fork, SessionState::Running);
    h.process.close_side(&fork);
    h.until("ended", |e| {
        matches!(e, AgentEvent::Session { session, event: SessionEvent::Ended { .. } } if *session == fork)
    });
    // The source still works.
    h.turn(&source, "one");
    // `session/delete` follows the close reply and may land after the turn.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !log.calls().iter().any(|c| c.starts_with("session/delete:"))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let calls = log.calls();
    for call in ["session/cancel:", "session/close:", "session/delete:"] {
        assert!(
            calls.iter().any(|c| c.starts_with(call)),
            "{call} in {calls:#?}"
        );
    }
}

#[test]
fn the_main_session_streams_while_its_side_chat_answers() {
    let tmp = dir();
    let script = side_script().on_prompt("long", vec![Step::say("m", &["main"]), Step::WaitCancel]);
    let mut h = Harness::new(script);
    h.ready();
    let source = h.open(tmp.path());
    h.process.prompt(&source, "long".into());
    h.until_state(&source, SessionState::Running);
    let fork = side(&mut h, &source, tmp.path(), None);
    h.turn(&fork, "why");
    assert_eq!(h.agent_text(&fork), ["ok"]);
    assert_eq!(h.states[&source], SessionState::Running);
    assert!(
        !h.entries(&source)
            .iter()
            .any(|e| matches!(e, Entry::User { message, .. } if message.text == "why"))
    );
}

/// 040 R3: a turn another client started (Remote Control) runs the session
/// and ends when the agent reports its usage.
#[test]
fn a_turn_the_client_did_not_start_runs_and_ends() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![
            Step::Sleep(100),
            Step::user_say("r1", &["Fix ", "the tests"]),
            Step::say("a2", &["on it"]),
            Step::tool("t1", ToolKind::Read, "Read a.rs", ToolStatus::Completed),
            Step::Usage {
                used: 1000,
                size: 200_000,
                cost_cents: None,
            },
        ]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    let texts: Vec<String> = h
        .entries(&id)
        .iter()
        .filter_map(|e| match e {
            Entry::User {
                message, remote, ..
            } => Some(format!(
                "{}:{}",
                if *remote { "remote" } else { "me" },
                message.text
            )),
            Entry::Agent { text, .. } => Some(format!("agent:{text}")),
            Entry::TurnEnd { .. } => Some("end".into()),
            _ => None,
        })
        .collect();
    assert_eq!(
        texts,
        [
            "me:go",
            "agent:ok",
            "end",
            "remote:Fix the tests",
            "agent:on it",
            "end"
        ]
    );
    assert!(h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::TurnStarted(2),
            ..
        }
    )));
    assert!(h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::TurnEnded(TurnOutcome::Ended),
            ..
        }
    )));
}

#[test]
fn a_quiet_remote_turn_ends_after_the_quiet_time() {
    // Version 2 says when a turn ends.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let script = Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![
            Step::Sleep(100),
            Step::user_say("r1", &["from the phone"]),
        ]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    let started = std::time::Instant::now();
    h.until_state(&id, SessionState::Idle);
    assert!(started.elapsed() >= Duration::from_millis(300));
}

#[test]
fn the_tail_of_a_local_turn_does_not_open_a_remote_one() {
    // Version 2 says when a turn runs.
    if over_v2() {
        return;
    }
    let tmp = dir();
    // A late tool update right after the turn ended.
    let script = Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![Step::say("a1", &[" late"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    std::thread::sleep(Duration::from_millis(200));
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    assert!(
        !h.seen.iter().any(|e| matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnStarted(2),
                ..
            }
        )),
        "no second turn"
    );
}

#[test]
fn agent_updates_reset_the_idle_clock() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![
            Step::Sleep(500),
            Step::Usage {
                used: 10,
                size: 100,
                cost_cents: None,
            },
        ]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    std::thread::sleep(Duration::from_millis(350));
    assert!(h.process.idle_for() >= Duration::from_millis(300));
    h.until("usage", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Usage(_),
                ..
            }
        )
    });
    assert!(h.process.idle_for() < Duration::from_millis(300));
}

#[test]
fn remote_control_keeps_the_agent_from_the_idle_stop() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "/remote-control");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(h.process.idle_for(), Duration::ZERO);
    // Off: the clock starts again from then.
    h.turn(&id, "/remote-control off");
    std::thread::sleep(Duration::from_millis(300));
    assert!(h.process.idle_for() >= Duration::from_millis(200));
}

fn remote_controls(h: &Harness) -> Vec<Option<crate::RemoteControl>> {
    h.seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::RemoteControl(remote),
                ..
            } => Some(remote.clone()),
            _ => None,
        })
        .collect()
}

/// The adapter's answer tells whether Remote Control is on; the same words
/// from the model do not.
#[test]
fn remote_control_is_told_by_the_answer_to_its_command() {
    let active = "Remote Control is active. Continue this session from claude.ai/code or the Claude mobile app:\n\nhttps://claude.ai/code/session_1\n\nRun /remote-control off to disconnect.";
    let tmp = dir();
    let script = Script::new()
        .on_prompt("say it", vec![Step::say("a", &[active])])
        .on_prompt("/remote-control", vec![Step::say("b", &[active])])
        .on_prompt(
            "/remote-control off",
            vec![Step::say(
                "c",
                &["Remote Control is off. Run /remote-control to reconnect."],
            )],
        )
        .on_prompt(
            "/remote-control again",
            vec![Step::say(
                "d",
                &["Could not start Remote Control: disabled by policy"],
            )],
        );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "say it");
    assert_eq!(remote_controls(&h), []);
    h.turn(&id, "/remote-control");
    let on = Some(crate::RemoteControl {
        url: Some("https://claude.ai/code/session_1".into()),
    });
    assert_eq!(remote_controls(&h), std::slice::from_ref(&on));
    h.turn(&id, "/remote-control off");
    h.turn(&id, "/remote-control again");
    assert_eq!(remote_controls(&h), [on, None, None]);
    // Refused, it does not keep the agent from the idle stop.
    std::thread::sleep(Duration::from_millis(300));
    assert!(h.process.idle_for() >= Duration::from_millis(200));
}

/// Claude Code can start Remote Control with the session: the adapter then
/// says so on its own, as text over version 1 and as a notice over version 2.
#[test]
fn remote_control_that_starts_with_the_session_is_told() {
    let link = "Continue this session from claude.ai/code or the Claude mobile app: https://claude.ai/code/session_2";
    let notice = if over_v2() {
        Step::Notify(serde_json::json!({
            "sessionUpdate": "notice", "severity": "info",
            "title": "Remote Control connected",
            "description": format!("{link}\nRun /remote-control off to disconnect."),
        }))
    } else {
        Step::say(
            "n",
            &[&format!(
                "\n\n> **Remote Control connected:** {link}\n> Run /remote-control off to disconnect.\n\n"
            )],
        )
    };
    let tmp = dir();
    let script = Script::new()
        .on_prompt("go", vec![Step::say("a", &["ok"])])
        .after_prompt(vec![Step::Sleep(100), notice]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until("remote control", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::RemoteControl(Some(remote)),
                ..
            } if remote.url.as_deref() == Some("https://claude.ai/code/session_2")
        )
    });
    // On, so the agent is not stopped for being idle.
    assert_eq!(h.process.idle_for(), Duration::ZERO);
}

fn question_script() -> Script {
    Script::new().on_prompt(
        "*",
        vec![
            Step::ask("t1", &[("Scope", &["Narrow (Recommended)", "Wide"])]),
            Step::say("", &["thanks"]),
        ],
    )
}

fn pending_question(h: &mut Harness, id: &SessionId) -> crate::QuestionRequest {
    h.until_state(id, SessionState::NeedsApproval);
    h.mirrors[id]
        .oldest_question()
        .map(|(_, q)| q.clone())
        .expect("a pending question")
}

fn pick(q: &crate::QuestionRequest, label: &str) -> crate::QuestionReply {
    let crate::QuestionBody::Questions(qs) = &q.body else {
        panic!("questions")
    };
    crate::QuestionReply::Submit(vec![crate::Answer {
        key: qs[0].key.clone(),
        picks: vec![label.into()],
        other: None,
    }])
}

#[test]
fn a_question_is_answered() {
    let tmp = dir();
    let script = question_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    assert!(
        script.calls().iter().all(|c| !c.starts_with("question:")),
        "nothing answers alone"
    );
    h.process.answer(&id, q.id, pick(&q, "Wide"));
    h.until_state(&id, SessionState::Idle);
    let calls = script.calls();
    let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
    assert!(
        reply.contains("accept") && reply.contains("Wide"),
        "{reply}"
    );
    let settled = h.mirrors[&id].question(q.id).unwrap();
    assert!(matches!(
        settled.state,
        crate::QuestionState::Answered { .. }
    ));
}

#[test]
fn a_question_is_dismissed() {
    let tmp = dir();
    let script = question_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    h.process.answer(&id, q.id, crate::QuestionReply::Dismiss);
    h.until_state(&id, SessionState::Idle);
    let calls = script.calls();
    let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
    assert!(reply.contains("decline"), "{reply}");
    assert!(matches!(
        h.mirrors[&id].question(q.id).unwrap().state,
        crate::QuestionState::Dismissed { .. }
    ));
}

#[test]
fn a_question_is_withdrawn_when_the_turn_is_cancelled() {
    let tmp = dir();
    let mut h = Harness::new(question_script());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(
        h.mirrors[&id].question(q.id).unwrap().state,
        crate::QuestionState::Withdrawn
    );
    // A late answer changes nothing.
    h.process.answer(&id, q.id, pick(&q, "Wide"));
    assert_eq!(h.mirrors[&id].pending_questions(), 0);
}

#[test]
fn a_side_chat_declines_questions() {
    let tmp = dir();
    let script = side_script().on_prompt("ask", vec![Step::ask("q1", &[("Scope", &["A", "B"])])]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let source = h.open(tmp.path());
    h.turn(&source, "one");
    let fork = side(&mut h, &source, tmp.path(), None);
    h.turn(&fork, "ask");
    let calls = script.calls();
    let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
    assert!(reply.contains("decline"), "{reply}");
    assert_eq!(h.mirrors[&fork].pending_questions(), 0);
}

#[test]
fn a_link_completes() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::link("https://example.com/auth", "e1"),
            Step::Sleep(100),
            Step::complete_link("e1"),
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    h.process.answer(&id, q.id, crate::QuestionReply::Open);
    h.until_state(&id, SessionState::Idle);
    assert!(
        script
            .calls()
            .iter()
            .any(|c| c.starts_with("question:") && c.contains("accept"))
    );
    // The notification came while the turn still ran, or just after.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while h.mirrors[&id].question(q.id).map(|q| q.state.clone())
        != Some(crate::QuestionState::Completed)
        && std::time::Instant::now() < deadline
    {
        if let Some(e) = h.next() {
            h.seen.push(e);
        }
    }
    assert_eq!(
        h.mirrors[&id].question(q.id).unwrap().state,
        crate::QuestionState::Completed
    );
}

#[test]
fn a_link_is_declined() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::link("https://example.com/auth", "e1")]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    h.process.answer(&id, q.id, crate::QuestionReply::Decline);
    h.until_state(&id, SessionState::Idle);
    assert!(
        script
            .calls()
            .iter()
            .any(|c| c.starts_with("question:") && c.contains("decline"))
    );
    assert!(matches!(
        h.mirrors[&id].question(q.id).unwrap().state,
        crate::QuestionState::Declined { .. }
    ));
}

#[test]
fn a_form_is_sent_with_its_values() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![Step::form(
            serde_json::json!({ "name": { "type": "string", "title": "Name" } }),
            &["name"],
        )],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let q = pending_question(&mut h, &id);
    let mut values = std::collections::BTreeMap::new();
    values.insert("name".to_owned(), crate::FieldValue::Text("Ada".into()));
    h.process
        .answer(&id, q.id, crate::QuestionReply::Form(values));
    h.until_state(&id, SessionState::Idle);
    let calls = script.calls();
    let reply = calls.iter().find(|c| c.starts_with("question:")).unwrap();
    assert!(reply.contains("accept") && reply.contains("Ada"), "{reply}");
}

fn with_context() -> Script {
    Script::new()
        .on_prompt(
            "go",
            vec![
                Step::Commands(vec![("context".into(), "Show context".into(), None)]),
                Step::say("a1", &["ok"]),
            ],
        )
        .local_command("context", "## Context Usage\nTokens: 26k")
}

fn answer_of(
    rx: futures::channel::oneshot::Receiver<Result<String, crate::HiddenError>>,
) -> Result<String, crate::HiddenError> {
    futures::executor::block_on(async {
        let _ = crate::sleep(Duration::from_millis(1)).await;
        rx.await.expect("an answer")
    })
}

#[test]
fn hidden_command_returns_text_and_leaves_the_conversation() {
    let tmp = dir();
    let mut h = Harness::new(with_context());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    let before = h.entries(&id).len();
    let seen = h.seen.len();
    let text = answer_of(h.process.hidden(&id, "/context")).unwrap();
    assert!(text.contains("Tokens: 26k"), "{text}");
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    assert_eq!(h.entries(&id).len(), before, "nothing joins the transcript");
    let started = h.seen[seen..].iter().any(|e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnStarted(_) | SessionEvent::TurnEnded(_),
                ..
            }
        )
    });
    assert!(!started, "no turn is shown");
    assert_eq!(h.states[&id], SessionState::Idle);
}

#[test]
fn hidden_command_is_refused_during_a_turn_and_when_not_offered() {
    let tmp = dir();
    let script = with_context().on_prompt("slow", vec![Step::Sleep(500), Step::say("s", &["x"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert_eq!(
        answer_of(h.process.hidden(&id, "/nothing")),
        Err(crate::HiddenError::Unsupported)
    );
    h.process.prompt(&id, "slow".into());
    h.until_state(&id, SessionState::Running);
    assert_eq!(
        answer_of(h.process.hidden(&id, "/context")),
        Err(crate::HiddenError::Busy)
    );
}

#[test]
fn a_remote_user_chunk_ends_the_hidden_capture() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt(
            "go",
            vec![
                Step::Commands(vec![("context".into(), String::new(), None)]),
                Step::say("a1", &["ok"]),
            ],
        )
        .on_prompt(
            "/context",
            vec![
                Step::say("local", &["half"]),
                Step::user_say("r1", &["from the phone"]),
                Step::Sleep(100),
                Step::say("local2", &["more"]),
            ],
        );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let text = answer_of(h.process.hidden(&id, "/context")).unwrap();
    assert_eq!(text, "half", "what came before the remote message");
    h.until("the remote message", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Conversation(_),
                ..
            }
        )
    });
}

#[test]
fn an_answer_said_twice_is_one_answer() {
    assert_eq!(super::once("## A\nx\n## A\nx\n".into()), "## A\nx");
    assert_eq!(super::once("one two".into()), "one two");
    assert_eq!(super::once("abab".into()), "ab");
}

// Sub-agents reported as child sessions (`049`).

fn running() -> serde_json::Value {
    serde_json::json!({ "state": "running" })
}

fn subagent(h: &Harness, id: &SessionId, child: &str) -> Option<ToolCall> {
    h.mirrors.get(id)?.tool_call(child).cloned()
}

fn until_subagent(h: &mut Harness, id: &SessionId, child: &str) {
    while subagent(h, id, child).is_none() {
        h.next().expect("the sub-agent");
    }
}

fn cancels(script: &Script) -> Vec<String> {
    script
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("session/cancel:"))
        .collect()
}

#[test]
fn a_childs_calls_and_messages_join_its_root_marked_with_it() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Find callers", "Explore", running()),
            Step::message("main", "c1", "List every caller"),
            // As Claude Code's adapter: marked with the call that started c1.
            Step::tool("r1", ToolKind::Read, "Read a.rs", ToolStatus::Completed)
                .parent("toolu_1")
                .on("c1"),
            Step::say("m1", &["found ", "7"]).on("c1"),
            Step::Title("Child title".into()).on("c1"),
            Step::message("c1", "main", "7 callers"),
            Step::child(
                "c1",
                "Find callers",
                "Explore",
                serde_json::json!({ "state": "idle", "stopReason": "end_turn" }),
            ),
            Step::say("", &["done"]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let call = subagent(&h, &id, "c1").expect("the sub-agent's call");
    let agent = call.subagent.as_ref().unwrap();
    assert_eq!(call.title, "Find callers");
    assert_eq!(
        (agent.kind.as_str(), agent.prompt.as_str(), agent.cancel),
        ("Explore", "List every caller", true)
    );
    assert_eq!(agent.returned.as_deref(), Some("7 callers"));
    assert_eq!(agent.messages.len(), 1);
    assert_eq!(agent.messages[0].text, "found 7");
    assert_eq!(
        h.mirrors[&id].subagent_state(&call),
        Some(crate::SubagentState::Done)
    );
    assert_eq!(
        subagent(&h, &id, "r1").and_then(|c| c.parent).as_deref(),
        Some("c1")
    );
    // Nothing of the child is the main agent's.
    assert_eq!(h.agent_text(&id), ["done"]);
    assert!(!h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::Title(_),
            ..
        }
    )));
}

#[test]
fn a_childs_permission_is_asked_in_its_root_on_its_call() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Check the provider", "general-purpose", running()),
            Step::ask_command("t1", "cargo tree").on("c1"),
            Step::say("", &["after"]),
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    let request = h.pending_request(&id);
    assert_eq!(request.tool_call, "t1");
    let mirror = &h.mirrors[&id];
    assert_eq!(
        mirror
            .tool_call("t1")
            .and_then(|c| c.parent.clone())
            .as_deref(),
        Some("c1")
    );
    assert_eq!(
        mirror.subagent_state(mirror.tool_call("c1").unwrap()),
        Some(crate::SubagentState::Waiting)
    );
    h.process.decide(&id, request.id, Some("allow".into()));
    h.until_state(&id, SessionState::Idle);
    assert!(script.calls().contains(&"permission:AllowOnce".to_owned()));
}

#[test]
fn stop_cancels_the_child_alone_and_the_turn_goes_on() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Find callers", "Explore", running()),
            Step::Sleep(600),
            Step::say("", &["main goes on"]),
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    until_subagent(&mut h, &id, "c1");
    h.process.stop_subagent(&id, "c1");
    h.until_state(&id, SessionState::Idle);
    assert_eq!(cancels(&script), ["session/cancel:c1"]);
    assert_eq!(h.agent_text(&id), ["main goes on"]);
    assert!(
        !h.entries(&id)
            .iter()
            .any(|e| matches!(e, Entry::Notice(Notice::Stopped)))
    );
}

#[test]
fn a_child_that_cannot_be_stopped_alone_stops_the_turn() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::Notify(serde_json::json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "c1",
                "title": "Find callers",
                "state": { "state": "running" },
            })),
            Step::WaitCancel,
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    until_subagent(&mut h, &id, "c1");
    h.process.stop_subagents(&id);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(cancels(&script).len(), 1);
    assert_ne!(cancels(&script), ["session/cancel:c1"]);
    assert!(matches!(
        h.entries(&id).as_slice(),
        [.., Entry::Notice(Notice::Stopped), Entry::TurnEnd { .. }]
    ));
}

#[test]
fn a_child_working_after_the_turn_starts_no_turn() {
    let tmp = dir();
    let mut script = Script::new().on_prompt(
        "*",
        vec![Step::child("c1", "In the background", "Explore", running())],
    );
    script.after_prompt = vec![
        Step::tool("r1", ToolKind::Read, "Read a.rs", ToolStatus::Completed).on("c1"),
        Step::child(
            "c1",
            "In the background",
            "Explore",
            serde_json::json!({ "state": "idle", "stopReason": "end_turn" }),
        ),
    ];
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    while subagent(&h, &id, "c1").is_none_or(|c| !c.status.is_finished()) {
        h.next().expect("the sub-agent's end");
    }
    assert_eq!(
        subagent(&h, &id, "r1").and_then(|c| c.parent).as_deref(),
        Some("c1")
    );
    let turns = h
        .seen
        .iter()
        .filter(|e| {
            matches!(
                e,
                AgentEvent::Session {
                    event: SessionEvent::TurnStarted(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(turns, 1);
    assert_eq!(h.states[&id], SessionState::Idle);
}

#[test]
fn children_replayed_unseen_still_find_their_root() {
    let script = Script::new()
        .supports_load(
            true,
            vec![Step::child("c1", "Find callers", "Explore", running())],
        )
        .on_prompt(
            "*",
            vec![Step::tool("r2", ToolKind::Read, "Read b.rs", ToolStatus::Completed).on("c1")],
        );
    let (mut h, id) = resume(script);
    h.turn(&id, "go");
    assert_eq!(
        subagent(&h, &id, "r2").and_then(|c| c.parent).as_deref(),
        Some("c1")
    );
}

#[test]
fn a_resumed_session_does_not_add_its_old_children_again() {
    // After a load the agent reports the children it knows, ended ones
    // too, with no title: their calls are in the saved transcript already.
    let ended = |id: &str| {
        Step::Notify(serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": id,
            "title": null,
            "description": null,
            "capabilities": null,
            "state": { "state": "idle", "stopReason": "end_turn" },
        }))
    };
    let script = Script::new()
        .supports_load(true, vec![])
        .on_prompt("*", vec![ended("old"), Step::say("", &["ok"])]);
    let (mut h, id) = resume(script);
    h.turn(&id, "go");
    assert!(subagent(&h, &id, "old").is_none());
    // A child with news is still added.
    let running = Script::new().supports_load(true, vec![]).on_prompt(
        "*",
        vec![Step::child("new", "Find callers", "Explore", running())],
    );
    let (mut h, id) = resume(running);
    h.turn(&id, "go");
    assert!(subagent(&h, &id, "new").is_some());
}

/// Three servers, one over each transport, with a turned-off tool (`051`).
fn mcp_launch() -> crate::mcp::McpLaunch {
    use crate::mcp::{Launch, LaunchServer, McpLaunch};
    McpLaunch {
        servers: vec![
            LaunchServer {
                name: "github".into(),
                launch: Launch::Stdio {
                    command: "/usr/bin/gh-mcp".into(),
                    args: vec!["serve".into()],
                    env: vec![("GH_HOST".into(), "github.com".into())],
                },
            },
            LaunchServer {
                name: "docs".into(),
                launch: Launch::Http {
                    url: "https://docs.example/mcp".into(),
                    headers: vec![],
                },
            },
            LaunchServer {
                name: "old".into(),
                launch: Launch::Sse {
                    url: "https://old.example/sse".into(),
                    headers: vec![],
                },
            },
        ],
        tools_off: vec![("github".into(), "delete_repo".into())],
        ..McpLaunch::default()
    }
}

/// The servers and `_meta` the fake recorded for `method`.
fn mcp_sent(script: &Script, method: &str) -> serde_json::Value {
    let prefix = format!("mcp:{method}:");
    let calls = script.calls();
    let call = calls
        .iter()
        .rfind(|c| c.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no {prefix}; {calls:#?}"));
    serde_json::from_str(&call[prefix.len()..]).unwrap()
}

fn server_names(sent: &serde_json::Value) -> Vec<String> {
    sent["servers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mcp_servers_go_with_new_fork_and_clear_without_what_the_agent_lacks() {
    let tmp = dir();
    let mut script = forking();
    script.mcp_http = true;
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process.set_mcp(&id, mcp_launch());
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    assert!(h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session { event: SessionEvent::Caps(c), .. } if c.mcp_http && !c.mcp_sse
    )));

    let new = mcp_sent(&log, "new");
    // No SSE: the agent does not announce it.
    assert_eq!(server_names(&new), ["github", "docs"]);
    assert_eq!(new["servers"][0]["command"], "/usr/bin/gh-mcp");
    assert_eq!(new["servers"][0]["env"][0]["name"], "GH_HOST");
    assert_eq!(new["servers"][1]["type"], "http");
    assert_eq!(
        new["meta"]["claudeCode"]["options"]["disallowedTools"],
        serde_json::json!(["mcp__github__delete_repo", "ListAgents"])
    );

    // A fork without its own passes its source's.
    let fork = side(&mut h, &id, tmp.path(), None);
    assert_eq!(server_names(&mcp_sent(&log, "fork")), ["github", "docs"]);
    h.process.close(&fork);

    h.process.clear(&id);
    h.until_state(&id, SessionState::Idle);
    let news = log
        .calls()
        .iter()
        .filter(|c| c.starts_with("mcp:new:"))
        .count();
    assert_eq!(news, 2, "clear opens a new session with the servers");
    assert_eq!(server_names(&mcp_sent(&log, "new")), ["github", "docs"]);
}

#[test]
fn mcp_servers_go_with_load_and_resume_and_none_without_set_mcp() {
    for load in [true, false] {
        // Every agent of version 2 replays.
        if over_v2() && !load {
            continue;
        }
        let mut script = Script::new();
        script.load = load;
        script.resume = !load;
        let tmp = dir();
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = SessionId::new();
        h.process.set_mcp(&id, mcp_launch());
        h.process.open(
            id.clone(),
            tmp.path().to_path_buf(),
            Some("fake-old".into()),
        );
        h.until_state(&id, SessionState::Idle);
        let sent = mcp_sent(&script, if load { "load" } else { "resume" });
        assert_eq!(server_names(&sent), ["github"]);

        let other = h.open(tmp.path());
        let sent = mcp_sent(&script, "new");
        assert_eq!(sent["servers"], serde_json::json!([]));
        // Of the user's tools none is hidden.
        let code = &sent["meta"]["claudeCode"];
        assert_eq!(
            code["options"]["disallowedTools"],
            serde_json::json!(["ListAgents"])
        );
        // Claude Code's `system/init` forwarding, which version 2 does not
        // have.
        assert_eq!(code["emitRawSDKMessages"].is_null(), over_v2());
        h.process.close(&other);
    }
}

#[test]
fn a_turned_off_mcp_tool_is_refused_before_the_policy() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "go",
        vec![Step::ask_titled("t1", "mcp__github__delete_repo").then_on(
            Some(PermissionOptionKind::RejectOnce),
            vec![Step::say("", &["refused"])],
        )],
    );
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process.set_mcp(&id, mcp_launch());
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    // Even a policy that allows everything does not run it.
    h.process.set_policy(
        &id,
        policy_with(tmp.path(), serde_json::json!({ "mode": "auto" })),
    );
    h.turn(&id, "go");
    let refused: Vec<_> = h
        .entries(&id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::Permission(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].reason.as_deref(),
        Some(crate::mcp::TOOL_OFF_REASON)
    );
    assert!(matches!(
        refused[0].state,
        PermissionState::Decided {
            kind: PermissionOptionKind::RejectOnce,
            ..
        }
    ));
    assert_eq!(h.agent_text(&id).concat(), "refused");
    assert!(log.calls().contains(&"permission:RejectOnce".to_owned()));
}

/// Claude Code with three MCP servers that offers `/mcp` (`052` T007).
fn with_live_mcp() -> Script {
    use crate::testing::FakeMcp;
    Script::new()
        .mcp_live(vec![
            FakeMcp::new("docs", "needs-auth", "project").auth_url("https://auth.example/docs"),
            FakeMcp::new("pg", "failed", "user").error("DATABASE_URL is not set."),
            FakeMcp::new("files", "connected", "project").tools(&["read", "write"]),
        ])
        .on_prompt(
            "go",
            vec![
                Step::Commands(vec![("mcp".into(), "Manage MCP servers".into(), None)]),
                Step::say("a1", &["ok"]),
            ],
        )
}

fn init_events(h: &Harness) -> Vec<crate::mcp::session::Init> {
    h.seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::McpInit(init),
                ..
            } => Some(init.clone()),
            _ => None,
        })
        .collect()
}

/// T006 and T007: sessions ask for `system/init`, a hidden `/mcp` reads the
/// servers at no turn, and nothing of it joins the conversation.
#[test]
fn a_hidden_mcp_reads_the_servers_and_stays_out_of_the_conversation() {
    let tmp = dir();
    let script = with_live_mcp();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    let new = mcp_sent(&log, "new");
    let raw = &new["meta"]["claudeCode"]["emitRawSDKMessages"];
    if over_v2() {
        assert!(raw.is_null());
    } else {
        assert_eq!(
            *raw,
            serde_json::json!([{ "type": "system", "subtype": "init" }])
        );
    }
    h.turn(&id, "go");
    // The turn's own init, which version 2 does not send: three servers,
    // with their tools.
    let inits = init_events(&h);
    if over_v2() {
        assert!(inits.is_empty());
    } else {
        assert_eq!(inits.len(), 1);
        assert_eq!(inits[0].servers.len(), 3);
        assert!(inits[0].tools.contains(&"mcp__files__read".to_owned()));
    }

    std::thread::sleep(Duration::from_millis(100));
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    let (entries, seen) = (h.entries(&id).len(), h.seen.len());
    let text = answer_of(h.process.hidden(&id, "/mcp")).unwrap();
    assert!(text.contains("**MCP servers:** 3"), "{text}");
    assert!(text.contains("DATABASE\\_URL is not set."), "{text}");
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    assert_eq!(
        h.entries(&id).len(),
        entries,
        "nothing joins the transcript"
    );
    let inits = if over_v2() { 0 } else { 2 };
    assert_eq!(init_events(&h).len(), inits, "its init reaches the UI");
    assert!(!h.seen[seen..].iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::TurnStarted(_) | SessionEvent::TurnEnded(_),
            ..
        }
    )));
    // An action is the agent's own command; the list that follows shows it.
    let after = answer_of(h.process.hidden(&id, "/mcp disable files")).unwrap();
    assert!(after.contains("Disabled `files`"), "{after}");
    assert!(after.contains("**Disabled:** `files`"), "{after}");
    assert_eq!(h.states[&id], SessionState::Idle);
}

/// T007: the title the agent derives from a hidden `/mcp` is dropped; the
/// one of the first real turn is kept.
#[test]
fn a_title_derived_from_a_hidden_mcp_does_not_name_the_session() {
    let tmp = dir();
    let mut script = with_live_mcp()
        .on_prompt("/mcp", vec![Step::Title("/mcp".into())])
        .on_prompt("hello", vec![Step::Title("Greeting".into())]);
    script.before_new = vec![Step::Commands(vec![("mcp".into(), String::new(), None)])];
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    answer_of(h.process.hidden(&id, "/mcp")).unwrap();
    h.turn(&id, "hello");
    let titles: Vec<String> = h
        .seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::Title(t),
                ..
            } => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["Greeting"]);
}

/// T006: an agent message that tells a server failed is a notice, not text.
#[test]
fn a_failed_mcp_server_notice_is_an_event_and_not_conversation_text() {
    let tmp = dir();
    let notice = Step::Notify(serde_json::json!({
        "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "\n\n> **MCP server \"pg\" failed to start:** Its tools are unavailable in this session. DATABASE_URL is not set.\n\n" },
        "_meta": { "claudeCode": { "kind": "mcpServerStatus", "server": "pg", "status": "failed" } },
    }));
    let script = Script::new().on_prompt("go", vec![notice, Step::say("a1", &["ok"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let notices: Vec<_> = h
        .seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::McpNotice(n),
                ..
            } => Some(n.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].servers, ["pg"]);
    assert_eq!(
        notices[0].error.as_deref(),
        Some("DATABASE_URL is not set.")
    );
    assert_eq!(h.agent_text(&id).concat(), "ok");
}

fn connected(h: &Harness, id: &SessionId) -> Vec<bool> {
    h.seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                session,
                event: SessionEvent::Connected(c),
            } if session == id => Some(*c),
            _ => None,
        })
        .collect()
}

#[test]
fn a_hand_off_forgets_the_session_and_closes_it_when_offered() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt("*", vec![Step::say("", &["ok"])])
        .caps(false, false, false, true, false);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.process.hand_off(&id);
    h.until("disconnected", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Connected(false),
                ..
            }
        )
    });
    assert!(
        !h.seen.iter().any(|e| matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Ended { .. },
                ..
            }
        )),
        "a hand-off does not end the session"
    );
    // The driver no longer has it: a prompt goes nowhere.
    let prompts = log
        .calls()
        .iter()
        .filter(|c| c.starts_with("session/prompt"))
        .count();
    h.process.prompt(&id, "two".into());
    h.process.list_sessions(tmp.path().to_path_buf());
    h.until("listed", |e| matches!(e, AgentEvent::Listed { .. }));
    assert_eq!(
        log.calls()
            .iter()
            .filter(|c| c.starts_with("session/prompt"))
            .count(),
        prompts
    );
    // The close goes out on its own, after the hand-off.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !log.calls().iter().any(|c| c.starts_with("session/close:")) {
        assert!(std::time::Instant::now() < deadline, "no session/close");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_hand_off_sends_no_close_when_the_agent_does_not_offer_it() {
    // Every agent of version 2 closes sessions.
    if over_v2() {
        return;
    }
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.process.hand_off(&id);
    h.until("disconnected", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Connected(false),
                ..
            }
        )
    });
    assert_eq!(connected(&h, &id).last(), Some(&false));
    h.process.list_sessions(tmp.path().to_path_buf());
    h.until("listed", |e| matches!(e, AgentEvent::Listed { .. }));
    assert!(!log.calls().iter().any(|c| c.starts_with("session/close:")));
}

fn reloaded(users: usize) -> (Harness, SessionId) {
    let replay = vec![
        Step::user_say("u1", &["one"]),
        Step::say("", &["first"]),
        Step::user_say("u2", &["two"]),
        Step::say("", &["second"]),
    ];
    let mut h = Harness::new(Script::new().supports_load(true, replay));
    h.ready();
    let id = SessionId::new();
    h.process.reload(
        id.clone(),
        dir().path().to_path_buf(),
        "fake-old".into(),
        1,
        users,
    );
    h.until_state(&id, SessionState::Idle);
    (h, id)
}

#[test]
fn a_reload_adds_only_the_turns_after_the_copy() {
    let (h, id) = reloaded(1);
    let entries = h.entries(&id);
    assert!(
        matches!(&entries[0], Entry::User { message, .. } if message.text == "two"),
        "{entries:?}"
    );
    assert_eq!(h.agent_text(&id), ["second"]);
    assert_eq!(entries.len(), 2);
}

#[test]
fn a_reload_with_nothing_new_adds_nothing() {
    let (h, id) = reloaded(2);
    assert!(h.entries(&id).is_empty(), "{:?}", h.entries(&id));
}

#[test]
fn a_reload_of_a_shorter_history_says_the_context_was_lost() {
    let (h, id) = reloaded(3);
    assert_eq!(h.entries(&id), [Entry::Notice(Notice::ContextLost)]);
}

fn suggestions(h: &Harness, id: &SessionId) -> Vec<Option<String>> {
    h.seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                session,
                event: SessionEvent::Suggestion(text),
            } if session == id => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// A suggestion reaches the session as its own event, never the
/// transcript, and a withdrawal follows it (`059`).
#[test]
fn a_suggestion_is_an_event_of_its_own() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt(
            "first",
            vec![Step::say("m1", &["done"]), Step::suggest(&["Add a test"])],
        )
        .on_prompt("second", vec![Step::suggest(&[])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "first");
    h.turn(&id, "second");
    assert_eq!(suggestions(&h, &id), [Some("Add a test".into()), None]);
    assert_eq!(h.agent_text(&id), ["done"]);
}

/// Neither a replay nor a child session suggests anything (`059` R8).
#[test]
fn a_replay_and_a_child_session_suggest_nothing() {
    let script = Script::new().supports_load(true, vec![Step::suggest(&["old"])]);
    let (h, id) = resume(script);
    assert!(suggestions(&h, &id).is_empty());

    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Find callers", "Explore", running()),
            Step::suggest(&["from the child"]).on("c1"),
            Step::say("", &["done"]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    assert!(suggestions(&h, &id).is_empty());
}

/// Whether each recorded session request of `method` turned suggestions
/// off through Claude Code's `_meta` (`059` contract).
fn suggestions_off(script: &Script, method: &str) -> Vec<bool> {
    let prefix = format!("mcp:{method}:");
    script
        .calls()
        .iter()
        .filter_map(|c| c.strip_prefix(&prefix))
        .map(|json| {
            let v: serde_json::Value = serde_json::from_str(json).unwrap();
            v["meta"]["claudeCode"]["options"]["promptSuggestions"] == serde_json::json!(false)
        })
        .collect()
}

/// The capability is declared only by a process started with the setting
/// on (`059` R2).
#[test]
fn the_capability_follows_the_setting_at_start() {
    for on in [true, false] {
        let script = Script::new();
        let (process, events) =
            AgentProcess::in_process_with(agent(), script.clone(), (fast(), on));
        let mut h = Harness {
            process,
            events,
            seen: Vec::new(),
            mirrors: HashMap::new(),
            states: HashMap::new(),
            tasks: HashMap::new(),
        };
        h.ready();
        let declared = script
            .calls()
            .contains(&"init:promptSuggestions".to_owned());
        assert_eq!(declared, on);
    }
}

/// Off: each session opened from then on tells Claude Code to make no
/// suggestion; on again: the key is gone. A side chat's fork always
/// carries it (`059` R2, FR-009).
#[test]
fn sessions_opened_while_off_and_side_chats_ask_for_none() {
    let tmp = dir();
    let script = side_script();
    let mut h = Harness::new(script.clone());
    h.ready();
    let first = h.open(tmp.path());
    h.process.set_suggestions(false);
    h.open(tmp.path());
    h.process.set_suggestions(true);
    h.open(tmp.path());
    assert_eq!(suggestions_off(&script, "new"), [false, true, false]);

    h.turn(&first, "one");
    side(&mut h, &first, tmp.path(), Some("plan"));
    assert_eq!(suggestions_off(&script, "fork"), [true]);
}

// Checkpoints, rewind and Undo (`064`).

fn git_dir() -> tempfile::TempDir {
    let tmp = dir();
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(tmp.path())
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "these tests run `git init`");
    std::fs::write(tmp.path().join("a.txt"), "one\n").unwrap();
    tmp
}

fn rewinding() -> Script {
    let mut script = forking();
    script.rewind = true;
    script.load = true;
    script
}

fn user_checkpoints(h: &Harness, id: &SessionId) -> Vec<Option<String>> {
    h.entries(id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::User { checkpoint, .. } => Some(checkpoint.map(|c| c.id)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_checkpoint_is_saved_before_each_prompt() {
    let tmp = git_dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_checkpoints(&id, true);
    h.turn(&id, "one");
    std::fs::write(tmp.path().join("a.txt"), "two\n").unwrap();
    h.turn(&id, "two");
    let saved = user_checkpoints(&h, &id);
    assert_eq!(saved.len(), 2);
    let first = saved[0].clone().expect("a checkpoint on the first message");
    let second = saved[1]
        .clone()
        .expect("a checkpoint on the second message");
    assert_ne!(first, second);
    assert!(coris_git::checkpoint::find(tmp.path(), &first).is_some());
    assert!(log.calls().contains(&"session/prompt:two".to_owned()));
}

#[test]
fn without_a_repository_the_prompt_goes_out_and_the_failure_is_told() {
    let tmp = dir();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_checkpoints(&id, true);
    h.turn(&id, "one");
    assert_eq!(user_checkpoints(&h, &id), [None]);
    assert!(saw(&h, &id, |e| matches!(
        e,
        SessionEvent::CheckpointFailed(_)
    )));
    assert!(log.calls().contains(&"session/prompt:one".to_owned()));
}

#[test]
fn every_echoed_prompt_gets_a_rewind_cursor() {
    let tmp = dir();
    let script = rewinding();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    let cursors: Vec<Option<String>> = h
        .entries(&id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::User { rewind_cursor, .. } => Some(rewind_cursor),
            _ => None,
        })
        .collect();
    assert_eq!(cursors, [Some("before:u1".to_owned())]);
    // Coris declared rewind beside cursors (`064` R1).
    assert!(log.calls().contains(&"init:rewind".to_owned()));
}

#[test]
fn a_cut_forks_aside_rewinds_and_leaves_an_earlier_attempt() {
    let tmp = dir();
    let script = rewinding();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.turn(&id, "two");
    let second = h
        .entries(&id)
        .iter()
        .rposition(|e| matches!(e, Entry::User { .. }))
        .unwrap();
    h.process.cut(
        &id,
        second,
        Restore {
            code: Some("abc".into()),
            ..Restore::default()
        },
    );
    h.until("cut", |e| {
        matches!(e, AgentEvent::Session { session, event: SessionEvent::Cut(Ok(())) } if *session == id)
    });
    let calls = log.calls();
    let fork = calls
        .iter()
        .position(|c| c.starts_with("session/fork:") && c.ends_with(':'))
        .expect("a fork at the end");
    let rewind = calls
        .iter()
        .position(|c| c.ends_with(":before:u2") && c.starts_with("session/rewind:"))
        .expect("a rewind before the second message");
    assert!(fork < rewind);
    let entries = h.entries(&id);
    assert_eq!(entries.len(), second + 1);
    let Entry::Restore(restore) = &entries[second] else {
        panic!("an earlier attempt where the message was: {entries:#?}");
    };
    assert!(restore.undo);
    assert_eq!(restore.messages(), 2);
    assert_eq!(restore.code.as_deref(), Some("abc"));
    assert!(restore.agent_session.is_some());

    // Undo: the entries come back and the session continues the kept fork.
    h.process.uncut(&id, second);
    h.until_state(&id, SessionState::Idle);
    let kept = restore.agent_session.clone().unwrap();
    assert!(calls_after(&log, rewind).contains(&format!("session/load:{kept}")));
    let back = h.entries(&id);
    assert!(matches!(back[second], Entry::User { .. }));
    assert!(!back.iter().any(|e| matches!(e, Entry::Restore(_))));
}

fn calls_after(log: &Script, i: usize) -> Vec<String> {
    log.calls().into_iter().skip(i + 1).collect()
}

#[test]
fn a_refused_cut_leaves_the_conversation() {
    let tmp = dir();
    let mut h = Harness::new(forking());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    let before = h.entries(&id);
    h.process.cut(&id, 0, Restore::default());
    h.until("refused", |e| {
        matches!(e, AgentEvent::Session { session, event: SessionEvent::Cut(Err(_)) } if *session == id)
    });
    assert_eq!(h.entries(&id), before);
}

#[test]
fn the_next_prompt_ends_undo() {
    let tmp = dir();
    let mut h = Harness::new(rewinding());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "one");
    h.process.cut(&id, 0, Restore::default());
    h.until("cut", |e| {
        matches!(e, AgentEvent::Session { session, event: SessionEvent::Cut(Ok(())) } if *session == id)
    });
    h.turn(&id, "again");
    let Entry::Restore(restore) = &h.entries(&id)[0] else {
        panic!("the restore stays first");
    };
    assert!(!restore.undo);
}

/// A draft's script (`031`): a plan mode, requests of each kind and a write.
fn draft_script(write: &Path) -> Script {
    let refused = |what: &str| vec![Step::say("", &[&format!("{what} refused")])];
    let mut script = Script::new().on_prompt(
        "draft",
        vec![
            ask("e1", ToolKind::Edit)
                .then_on(Some(PermissionOptionKind::RejectOnce), refused("edit")),
            ask("c1", ToolKind::Run)
                .then_on(Some(PermissionOptionKind::RejectOnce), refused("command")),
            ask("r1", ToolKind::Read)
                .then_on(Some(PermissionOptionKind::RejectOnce), refused("read")),
            Step::Write {
                path: write.to_path_buf(),
                text: "x".into(),
            },
            Step::say("", &["Add drafts"]),
        ],
    );
    script.modes = vec![
        ("default".into(), "Default".into()),
        ("plan".into(), "Plan Mode".into()),
    ];
    script
}

/// A draft opened and prompted at once (`031` R1, R2).
fn draft(h: &mut Harness, dir: &Path) -> SessionId {
    let id = SessionId::new();
    h.process.open_draft(id.clone(), dir.to_path_buf());
    h.process.prompt(&id, "draft".into());
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    id
}

#[test]
fn a_draft_reads_in_plan_mode_and_refuses_every_request_without_asking() {
    let tmp = dir();
    let path = tmp.path().join("new.txt");
    let script = draft_script(&path);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = draft(&mut h, tmp.path());

    let calls = log.calls();
    let mode = calls.iter().position(|c| c == "session/set_mode:plan");
    let prompt = calls.iter().position(|c| c == "session/prompt:draft");
    assert!(mode.is_some() && mode < prompt, "{calls:#?}");
    assert!(!path.exists());
    assert!(!h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session {
            event: SessionEvent::State(SessionState::NeedsApproval),
            ..
        }
    )));
    let decided = h
        .entries(&id)
        .into_iter()
        .filter(|e| matches!(
            e,
            Entry::Permission(p) if matches!(p.state, PermissionState::Decided { kind: PermissionOptionKind::RejectOnce, .. })
        ))
        .count();
    assert_eq!(decided, 3);
    let text = h.agent_text(&id).concat();
    assert!(
        text.starts_with("edit refusedcommand refusedread refusedwrite error"),
        "{text}"
    );
    assert!(text.ends_with("Add drafts"));
    assert_eq!(suggestions_off(&log, "new"), [true]);
}

#[test]
fn a_draft_keeps_an_asking_mode_when_there_is_no_plan_mode() {
    let tmp = dir();
    let path = tmp.path().join("new.txt");
    let mut script = draft_script(&path);
    script.modes = vec![("default".into(), "Default".into())];
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    draft(&mut h, tmp.path());
    assert!(
        !log.calls()
            .iter()
            .any(|c| c.starts_with("session/set_mode"))
    );
    assert!(log.calls().contains(&"session/prompt:draft".to_owned()));
    assert!(!path.exists());
}

#[test]
fn a_draft_fails_when_every_mode_acts_without_asking() {
    let tmp = dir();
    let mut script = draft_script(&tmp.path().join("new.txt"));
    script.modes = vec![("bypassPermissions".into(), "Bypass Permissions".into())];
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process.open_draft(id.clone(), tmp.path().to_path_buf());
    h.process.prompt(&id, "draft".into());
    h.until(
        "failed",
        |e| matches!(e, AgentEvent::Session { session, event: SessionEvent::State(SessionState::Failed { .. }) } if *session == id),
    );
    assert!(!log.calls().iter().any(|c| c.starts_with("session/prompt")));
}

// Plan review (`069`).

fn plan_of(h: &Harness, id: &SessionId) -> crate::PlanReview {
    h.mirrors[id].newest_plan().expect("a plan").1.clone()
}

fn plan_request(h: &Harness, id: &SessionId) -> RequestId {
    plan_of(h, id).request.expect("a request").id
}

const PLAN: &str = "# Refunds\n\n1. Check the amount\n2. Test it\n";

fn plan_script() -> Script {
    use crate::testing::claude_plan_options;
    Script::new()
        .on_prompt(
            "plan",
            vec![
                Step::ask_plan("t1", PLAN, &claude_plan_options())
                    .then_on(
                        Some(PermissionOptionKind::AllowOnce),
                        vec![
                            Step::plan_text("plan-mode", PLAN.trim()),
                            Step::say("m", &["on it"]),
                        ],
                    )
                    .then_on(
                        Some(PermissionOptionKind::RejectOnce),
                        vec![Step::EndCancelled],
                    ),
            ],
        )
        .on_prompt("*", vec![Step::say("n", &["ok"])])
}

#[test]
fn a_plan_waits_whatever_the_settings_allow_and_is_answered_by_its_option() {
    let dir = tempfile::tempdir().unwrap();
    let script = plan_script();
    let mut h = Harness::new(script.clone());
    let id = h.open(dir.path());
    let policy = policy_with(
        dir.path(),
        serde_json::json!({ "mode": "auto", "allow": ["*"] }),
    );
    h.process.set_policy(&id, policy);
    h.process.prompt(&id, "plan".into());
    h.until_state(&id, SessionState::NeedsApproval);
    let plan = plan_of(&h, &id);
    assert_eq!(plan.state(), crate::PlanState::Waiting);
    assert_eq!(
        (plan.title().as_str(), plan.text.as_str()),
        ("Refunds", PLAN)
    );
    let request = plan.request.unwrap();
    assert_eq!(request.kind, PermissionKind::Plan);
    assert_eq!(request.options.len(), 4);
    h.process
        .decide(&id, request.id, Some("exit-plan-default".into()));
    h.until_state(&id, SessionState::Idle);
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::Approved);
    assert_eq!(h.agent_text(&id), ["on it"]);
    let plans = h.entries(&id);
    let plans = plans.iter().filter(|e| matches!(e, Entry::PlanReview(_)));
    assert_eq!(
        plans.count(),
        1,
        "the approved text sent again is the same plan"
    );
    assert!(script.calls().contains(&"permission:AllowOnce".to_owned()));
}

/// Claude Code ends the turn as cancelled: no "Stopped by you", but the
/// queue is told it stopped.
#[test]
fn refusing_a_plan_is_not_a_stop_by_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(plan_script());
    let id = h.open(dir.path());
    let stopped = |h: &Harness| h.entries(&id).contains(&Entry::Notice(Notice::Stopped));
    h.process.prompt(&id, "plan".into());
    h.until_state(&id, SessionState::NeedsApproval);
    let request = plan_request(&h, &id);
    h.process.decide(&id, request, Some("reject".into()));
    h.until("turn end", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnEnded(TurnOutcome::Stopped),
                ..
            }
        )
    });
    assert!(!stopped(&h));
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::ChangesAsked);

    // Stop while a plan waits is one, and leaves the plan unanswered.
    h.process.prompt(&id, "plan".into());
    h.until_state(&id, SessionState::NeedsApproval);
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    assert!(stopped(&h));
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::NotAnswered);
}

#[test]
fn a_plan_is_refused_without_an_option_and_ends_with_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let only = [("go", "Go", PermissionOptionKind::AllowOnce)];
    let script = Script::new().on_prompt("*", vec![Step::ask_plan("t1", PLAN, &only)]);
    let mut h = Harness::new(script.clone());
    let id = h.open(dir.path());
    h.process.prompt(&id, "plan".into());
    h.until_state(&id, SessionState::NeedsApproval);
    let request = plan_request(&h, &id);
    h.process.decide(&id, request, None);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::ChangesAsked);
    assert!(script.calls().contains(&"permission:cancelled".to_owned()));

    h.process.prompt(&id, "again".into());
    h.until_state(&id, SessionState::NeedsApproval);
    h.process.close(&id);
    h.until("ended", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Ended { .. },
                ..
            }
        )
    });
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::NotAnswered);
}

/// A mode request without a plan stays a permission, and so does a
/// sub-agent's plan; both are of kind `Plan`, which no key may allow.
#[test]
fn a_mode_request_without_a_plan_is_a_permission_of_kind_plan() {
    use crate::testing::claude_plan_options;
    let dir = tempfile::tempdir().unwrap();
    for plan in ["", "  \n"] {
        let script = Script::new().on_prompt(
            "*",
            vec![Step::ask_plan("t1", plan, &claude_plan_options())],
        );
        let mut h = Harness::new(script);
        let id = h.open(dir.path());
        h.process.prompt(&id, "plan".into());
        h.until_state(&id, SessionState::NeedsApproval);
        let entries = h.entries(&id);
        let request = entries.iter().find_map(|e| match e {
            Entry::Permission(p) => Some(p),
            _ => None,
        });
        assert_eq!(request.unwrap().kind, PermissionKind::Plan);
        assert!(h.mirrors[&id].newest_plan().is_none());
    }
}

/// `069` R5: reading a plan of a turn started elsewhere takes longer than
/// the quiet after which such a turn ends.
#[test]
fn a_remote_turn_waits_while_its_plan_is_read() {
    use crate::testing::codex_plan_options;
    let dir = tempfile::tempdir().unwrap();
    let mut steps = vec![
        // The prompt's turn is over by then.
        Step::Sleep(100),
        Step::UserSay {
            id: "remote".into(),
            chunks: vec!["plan it".into()],
        },
        Step::ask_plan("t1", PLAN, &codex_plan_options()),
    ];
    // Version 2 says when the turn ends; the quiet is for version 1.
    if over_v2() {
        steps.push(Step::Usage {
            used: 1,
            size: 2,
            cost_cents: None,
        });
    }
    let mut h = Harness::with(
        Script::new()
            .on_prompt("*", vec![Step::say("m", &["ok"])])
            .after_prompt(steps),
        Timeouts {
            remote_quiet: Duration::from_millis(100),
            ..fast()
        },
    );
    let id = h.open(dir.path());
    h.process.prompt(&id, "hi".into());
    h.until_state(&id, SessionState::NeedsApproval);
    std::thread::sleep(Duration::from_millis(400));
    let request = plan_request(&h, &id);
    h.process.decide(&id, request, Some("revise_plan".into()));
    h.until_state(&id, SessionState::Idle);
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::ChangesAsked);
}

/// Codex sends its plan as it writes it, then asks.
#[test]
fn a_streamed_plan_becomes_the_one_asked_about() {
    use crate::testing::codex_plan_options;
    let dir = tempfile::tempdir().unwrap();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::plan(&[("a step", PlanStatus::Pending)]),
            Step::plan_text("p", "# Refunds"),
            Step::plan_text("p", PLAN),
            Step::ask_plan("t1", PLAN, &codex_plan_options()),
        ],
    );
    let mut h = Harness::new(script);
    let id = h.open(dir.path());
    h.process.prompt(&id, "plan".into());
    h.until_state(&id, SessionState::NeedsApproval);
    let kinds: Vec<bool> = h
        .entries(&id)
        .iter()
        .filter(|e| matches!(e, Entry::PlanReview(_) | Entry::Plan { .. }))
        .map(|e| matches!(e, Entry::PlanReview(_)))
        .collect();
    assert_eq!(kinds, [false, true], "the to-do list and one plan");
    assert!(h.agent_text(&id).is_empty(), "not as a message too");
    assert_eq!(plan_of(&h, &id).state(), crate::PlanState::Waiting);
}

/// No turn runs, so none would end: the queue is told all the same.
#[test]
fn refusing_a_plan_outside_a_turn_still_lets_the_changes_go() {
    use crate::testing::codex_plan_options;
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(
        Script::new()
            .on_prompt("*", vec![Step::say("m", &["ok"])])
            .after_prompt(vec![
                // The prompt's turn is over by then.
                Step::Sleep(100),
                Step::ask_plan("t1", PLAN, &codex_plan_options()),
            ]),
    );
    let id = h.open(dir.path());
    h.process.prompt(&id, "hi".into());
    h.until_state(&id, SessionState::NeedsApproval);
    let request = plan_request(&h, &id);
    h.process.decide(&id, request, Some("revise_plan".into()));
    h.until("turn end", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnEnded(TurnOutcome::Stopped),
                ..
            }
        )
    });
}

// Background tasks (`073`).

impl Harness {
    /// Reads events until the session's tasks are as `pred` wants them.
    fn until_tasks(
        &mut self,
        id: &SessionId,
        what: &str,
        pred: impl Fn(&crate::TaskList) -> bool,
    ) -> crate::TaskList {
        loop {
            if let Some(list) = self.tasks.get(id).filter(|list| pred(list)) {
                return list.clone();
            }
            assert!(self.next().is_some(), "no `{what}`; saw {:#?}", self.seen);
        }
    }
}

/// A prompt that leaves `pnpm dev` running, call `t1`.
fn leaves_running() -> Script {
    Script::new().on_prompt(
        "*",
        vec![
            Step::in_background("t1", "pnpm dev"),
            Step::background(&["t1"]),
            Step::say("", &["It runs."]),
        ],
    )
}

#[test]
fn a_command_in_the_background_outlives_its_turn_and_tells_its_end() {
    let tmp = dir();
    let script = leaves_running().after_prompt(vec![
        Step::task_output("t1", "ready\n"),
        Step::WaitFor("end".into()),
        Step::task_exit("t1", Some(0)),
        Step::background(&[]),
    ]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    if !over_v2() {
        // An agent of version 1 reports none.
        assert!(h.tasks.is_empty());
        return;
    }
    // The turn is over and the task runs on.
    let list = h.until_tasks(&id, "output", |l| {
        l.of_call("t1").is_some_and(|t| t.output.is_shared())
    });
    let task = list.of_call("t1").unwrap();
    assert_eq!((task.name.as_str(), task.can_stop), ("pnpm dev", true));
    assert_eq!(task.output.bytes(), b"ready\n");
    assert_eq!(task.owner, None);
    assert_eq!(h.states[&id], SessionState::Idle);
    script.release("end");
    let list = h.until_tasks(&id, "the end", |l| l.running_count() == 0);
    assert_eq!(
        list.of_call("t1").unwrap().state,
        crate::TaskState::Finished
    );
}

#[test]
fn a_command_that_failed_says_its_code() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = leaves_running().after_prompt(vec![Step::task_exit("t1", Some(3))]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let list = h.until_tasks(&id, "the end", |l| l.running_count() == 0 && !l.is_empty());
    let task = list.of_call("t1").unwrap();
    assert_eq!(task.state, crate::TaskState::Failed);
    assert_eq!(task.reason.as_deref(), Some("exit code 3"));
}

#[test]
fn a_childs_task_is_its_roots_with_the_childs_id() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Run the tests", "general-purpose", running()),
            Step::in_background("t9", "cargo test").on("c1"),
            Step::background(&["t9"]).on("c1"),
            Step::say("", &["done"]),
        ],
    );
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    let list = h.until_tasks(&id, "the task", |l| l.running_count() == 1);
    let task = list.of_call("t9").unwrap();
    assert_eq!(task.owner.as_deref(), Some("c1"));
    assert_eq!(task.name, "cargo test");
}

/// A script whose first turn leaves the commands `ids` running.
fn leaves(ids: &[&str]) -> Script {
    let mut steps: Vec<Step> = ids
        .iter()
        .map(|id| Step::in_background(id, &format!("run {id}")))
        .collect();
    steps.push(Step::background(ids));
    steps.push(Step::say("", &["They run."]));
    Script::new().on_prompt("*", steps)
}

fn task_id(id: &str) -> crate::TaskId {
    crate::TaskId(id.into())
}

/// The requests to stop a task the fake got.
fn stops(log: &Script) -> Vec<String> {
    let calls = log.calls();
    calls
        .into_iter()
        .filter(|c| c.starts_with("task/stop:"))
        .collect()
}

impl Harness {
    fn task_state(&self, id: &SessionId, task: &str) -> crate::TaskState {
        self.tasks[id].get(&task_id(task)).unwrap().state
    }

    /// A session whose first turn left these commands running.
    fn left_running(&mut self, dir: &Path, ids: &[&str]) -> SessionId {
        let id = self.open(dir);
        self.turn(&id, "go");
        self.until_tasks(&id, "the tasks", |l| l.running_count() == ids.len());
        id
    }

    fn until_task(&mut self, id: &SessionId, task: &str, state: crate::TaskState) {
        let task = task_id(task);
        self.until_tasks(id, &format!("{state:?}"), |l| {
            l.get(&task).is_some_and(|t| t.state == state)
        });
    }
}

/// US2.1 and SC-003: only the task asked for stops.
#[test]
fn stop_ends_that_task_and_no_other() {
    if !over_v2() {
        return;
    }
    use crate::{StoppedBy, TaskState};
    let tmp = dir();
    let script = leaves(&["a", "b", "c"]);
    let mut h = Harness::new(script.clone());
    h.ready();
    for n in 1..=100 {
        let id = h.left_running(tmp.path(), &["a", "b", "c"]);
        h.process.stop_task(&id, &task_id("b"));
        h.until_task(&id, "b", TaskState::Stopping);
        h.until_task(&id, "b", TaskState::Stopped(StoppedBy::User));
        for other in ["a", "c"] {
            assert_eq!(h.task_state(&id, other), TaskState::Running);
        }
        let asked = stops(&script);
        assert_eq!(asked.len(), n);
        assert_eq!(asked[n - 1], format!("task/stop:fake-{n}:b"));
    }
}

#[test]
fn a_childs_task_is_stopped_in_the_childs_session() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::child("c1", "Run the tests", "general-purpose", running()),
            Step::in_background("t9", "cargo test").on("c1"),
            Step::background(&["t9"]).on("c1"),
            Step::say("", &["done"]),
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.left_running(tmp.path(), &["t9"]);
    h.process.stop_task(&id, &task_id("t9"));
    let stopped = crate::TaskState::Stopped(crate::StoppedBy::User);
    h.until_task(&id, "t9", stopped);
    assert_eq!(stops(&script), ["task/stop:c1:t9"]);
}

/// US2.3: refused, not done, or not even answered.
#[test]
fn a_task_that_does_not_stop_runs_again_and_says_so() {
    use crate::TaskState;
    use crate::testing::StopTask;
    if !over_v2() {
        return;
    }
    let tmp = dir();
    for how in [StopTask::Refuses, StopTask::Silent, StopTask::NoAnswer] {
        let mut script = leaves(&["t"]).after_prompt(vec![
            Step::WaitFor("late".into()),
            Step::task_exit("t", Some(0)),
        ]);
        script.stop_task = how;
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.left_running(tmp.path(), &["t"]);
        // The first counts, however often it is pressed.
        h.process.stop_task(&id, &task_id("t"));
        h.process.stop_task(&id, &task_id("t"));
        let failed = |l: &crate::TaskList| {
            let task = l.of_call("t").unwrap();
            task.state == TaskState::Running && task.stop_failed
        };
        h.until_tasks(&id, "the failure", failed);
        assert_eq!(stops(&script).len(), 1, "{how:?}");
        // It can be asked again.
        h.process.stop_task(&id, &task_id("t"));
        h.until_task(&id, "t", TaskState::Stopping);
        h.until_tasks(&id, "the second failure", failed);
        assert_eq!(stops(&script).len(), 2, "{how:?}");
        // An end that comes later is the agent's own.
        script.release("late");
        h.until_task(&id, "t", TaskState::Finished);
        // It is over: nothing is asked.
        h.process.stop_task(&id, &task_id("t"));
        h.turn(&id, "more");
        assert_eq!(stops(&script).len(), 2, "{how:?}");
    }
}

/// US2.4: Stop of the turn is not a stop of what runs beside it.
#[test]
fn stopping_the_turn_leaves_the_tasks() {
    let tmp = dir();
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::in_background("t", "pnpm dev"),
            Step::background(&["t"]),
            Step::WaitCancel,
        ],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    if over_v2() {
        h.until_tasks(&id, "the task", |l| l.running_count() == 1);
    }
    h.process.cancel(&id);
    h.until_state(&id, SessionState::Idle);
    if over_v2() {
        assert_eq!(h.task_state(&id, "t"), crate::TaskState::Running);
    } else {
        // An agent that reports none is never asked about one.
        h.process.stop_task(&id, &task_id("t"));
        assert!(h.tasks.is_empty());
    }
    assert_eq!(stops(&script), Vec::<String>::new());
}

/// US3.1: the clock of the idle stop, which the automatic update reads too,
/// stands still while a task of any session runs, then starts again.
#[test]
fn a_task_keeps_the_agent_from_the_idle_stop() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let mut h = Harness::new(leaves(&["t"]));
    h.ready();
    let a = h.left_running(tmp.path(), &["t"]);
    let b = h.left_running(tmp.path(), &["t"]);
    let pause = Duration::from_millis(150);
    let stopped = crate::TaskState::Stopped(crate::StoppedBy::User);
    std::thread::sleep(pause);
    assert_eq!(h.process.idle_for(), Duration::ZERO);
    h.process.stop_task(&a, &task_id("t"));
    h.until_task(&a, "t", stopped);
    std::thread::sleep(pause);
    assert_eq!(h.process.idle_for(), Duration::ZERO, "the other session's");
    h.process.stop_task(&b, &task_id("t"));
    h.until_task(&b, "t", stopped);
    assert!(h.process.idle_for() < pause, "the time starts at the end");
    std::thread::sleep(pause);
    assert!(h.process.idle_for() >= pause);
}

/// A sub-agent in the background is no task, but it is work.
#[test]
fn a_sub_agent_in_the_background_holds_the_agent_too() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let list = |agents: &[&str]| Step::Background {
        commands: Vec::new(),
        calls: Vec::new(),
        agents: agents.iter().map(|a| a.to_string()).collect(),
    };
    let script = Script::new()
        .on_prompt("*", vec![list(&["c1"]), Step::say("", &["ok"])])
        .after_prompt(vec![Step::WaitFor("end".into()), list(&[])]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.process.idle_for(), Duration::ZERO);
    script.release("end");
    let limit = Instant::now() + Duration::from_secs(5);
    while h.process.idle_for() < Duration::from_millis(50) {
        assert!(Instant::now() < limit, "the agent stays held");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Closing or handing off a session ends its tasks, not those of the
/// process's other session (R7).
#[test]
fn ending_a_session_ends_its_tasks_only() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = leaves(&["t"]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let (a, b) = (
        h.left_running(tmp.path(), &["t"]),
        h.left_running(tmp.path(), &["t"]),
    );
    let c = h.left_running(tmp.path(), &["t"]);
    let stopped = crate::TaskState::Stopped(crate::StoppedBy::User);
    h.process.close(&a);
    h.until_task(&a, "t", stopped);
    h.process.hand_off(&b);
    h.until_task(&b, "t", stopped);
    assert_eq!(h.task_state(&c, "t"), crate::TaskState::Running);
    assert_eq!(h.process.idle_for(), Duration::ZERO);
    let limit = Instant::now() + Duration::from_secs(5);
    for session in ["session/close:fake-1", "session/close:fake-2"] {
        while !script.calls().iter().any(|call| call == session) {
            assert!(Instant::now() < limit, "no {session}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(!script.calls().contains(&"session/close:fake-3".to_owned()));
}

/// End session closes it with the agent when the agent offers that.
#[test]
fn closing_a_session_tells_an_agent_that_offers_it() {
    let tmp = dir();
    for offered in [true, false] {
        // Every agent of version 2 closes sessions.
        if over_v2() && !offered {
            continue;
        }
        let mut script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        script.close = offered;
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.turn(&id, "go");
        h.process.close(&id);
        h.until("the end", |e| {
            matches!(
                e,
                AgentEvent::Session {
                    event: SessionEvent::Ended { .. },
                    ..
                }
            )
        });
        // What the agent got before this is in its log.
        h.open(tmp.path());
        let closed = script
            .calls()
            .iter()
            .any(|c| c.starts_with("session/close:"));
        assert_eq!(closed, offered);
    }
}

/// US3.6: the process goes by itself, or Coris stops it.
#[test]
fn the_end_of_the_process_says_what_is_known_of_its_tasks() {
    use crate::{StoppedBy, TaskState};
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = leaves(&["t"]).after_prompt(vec![Step::WaitFor("die".into()), Step::Exit(1)]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.left_running(tmp.path(), &["t"]);
    script.release("die");
    h.until_task(&id, "t", TaskState::NotKnown);
    h.until("the crash", |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    // It holds nothing.
    std::thread::sleep(Duration::from_millis(20));
    assert!(h.process.idle_for() > Duration::ZERO);

    let mut h = Harness::new(leaves(&["t"]));
    h.ready();
    let id = h.left_running(tmp.path(), &["t"]);
    let Harness {
        process,
        events,
        mut tasks,
        ..
    } = h;
    process.shutdown();
    let rest: Vec<AgentEvent> = futures::executor::block_on(events.collect());
    for event in rest {
        if let AgentEvent::Session {
            event: SessionEvent::Task(change),
            ..
        } = event
        {
            tasks.get_mut(&id).unwrap().apply(change);
        }
    }
    let task = tasks[&id].of_call("t").unwrap();
    assert_eq!(task.state, TaskState::Stopped(StoppedBy::User));
}

// Turns the agent starts by itself (`073` US5).

/// "go" ends at once; then the agent goes on by itself with these steps.
fn goes_on(steps: Vec<Step>) -> Script {
    Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![Step::SelfTurn(steps)])
}

/// The transcript in short.
fn outline(h: &Harness, id: &SessionId) -> Vec<String> {
    h.entries(id)
        .iter()
        .map(|e| match e {
            Entry::User { message, .. } => format!("you:{}", message.text),
            Entry::Agent { text, .. } => format!("agent:{text}"),
            Entry::SelfStarted { .. } => "by itself".into(),
            Entry::Notice(notice) => format!("{notice:?}"),
            Entry::TurnSummary { turn } => format!("summary:{turn}"),
            Entry::TurnEnd { .. } => "end".into(),
            Entry::Permission(_) => "permission".into(),
            _ => "step".into(),
        })
        .collect()
}

fn turn_ends(h: &Harness) -> Vec<TurnOutcome> {
    h.seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::TurnEnded(outcome),
                ..
            } => Some(*outcome),
            _ => None,
        })
        .collect()
}

/// US5.1 and US5.4: a line, then a turn like any other. The idle clock
/// stands still while it runs, however quiet it is.
#[test]
fn a_turn_the_agent_starts_runs_and_ends() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let file = tmp.path().canonicalize().unwrap().join("notes.md");
    let script = goes_on(vec![
        Step::say("a2", &["The build failed."]),
        Step::EditBehindBack {
            tool_call: "e1".into(),
            path: file.clone(),
            text: "fixed\n".into(),
        },
        Step::WaitFor("end".into()),
    ]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    // Longer than the quiet time that ends a guessed turn.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(h.process.idle_for(), Duration::ZERO);
    assert_eq!(h.states[&id], SessionState::Running);
    script.release("end");
    h.until_state(&id, SessionState::Idle);
    assert_eq!(
        outline(&h, &id),
        [
            "you:go",
            "agent:ok",
            "end",
            "by itself",
            "agent:The build failed.",
            "step",
            "summary:2",
            "end"
        ]
    );
    assert!(h.seen.iter().any(|e| matches!(e,
        AgentEvent::Session { event: SessionEvent::FileChanged { turn: 2, path, .. }, .. }
            if *path == file)));
    let tokens = h.seen.iter().rev().find_map(|e| match e {
        AgentEvent::Session {
            event: SessionEvent::Usage(usage),
            ..
        } => usage.tokens,
        _ => None,
    });
    assert_eq!(tokens, Some((3, 2)));
}

/// US5.3: Stop asks the agent, and a turn that does not stop is let go.
#[test]
fn stop_ends_a_turn_the_agent_started() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    for deaf in [false, true] {
        let wait = if deaf {
            Step::WaitFor("never".into())
        } else {
            Step::WaitCancel
        };
        let script = goes_on(vec![Step::say("a2", &["Looking."]), wait]);
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.turn(&id, "go");
        h.until_state(&id, SessionState::Running);
        h.process.cancel(&id);
        h.until("the end", |e| {
            matches!(
                e,
                AgentEvent::Session {
                    event: SessionEvent::TurnEnded(TurnOutcome::Stopped),
                    ..
                }
            )
        });
        let cancels = |c: &&String| c.starts_with("session/cancel");
        assert_eq!(script.calls().iter().filter(cancels).count(), 1);
        let shown = outline(&h, &id);
        assert_eq!(shown[shown.len() - 2..], ["Stopped", "end"]);
        script.release("never");
    }
}

/// US5.2: a request in such a turn is answered as in any other (`015`).
#[test]
fn a_turn_the_agent_starts_asks_as_any_other() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let policies = [
        (serde_json::json!({}), None),
        (
            serde_json::json!({ "run_command": "deny" }),
            Some(PermissionOptionKind::RejectOnce),
        ),
        (
            serde_json::json!({ "rules": [{ "kind": "allow", "pattern": "cargo *" }] }),
            Some(PermissionOptionKind::AllowOnce),
        ),
        (
            serde_json::json!({ "mode": "auto" }),
            Some(PermissionOptionKind::AllowOnce),
        ),
    ];
    for (permissions, answer) in policies {
        let script = goes_on(vec![
            Step::WaitFor("ask".into()),
            Step::ask_command("t1", "cargo test"),
        ]);
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.process
            .set_policy(&id, policy_with(tmp.path(), permissions.clone()));
        h.turn(&id, "go");
        h.until_state(&id, SessionState::Running);
        script.release("ask");
        if answer.is_none() {
            let request = h.pending_request(&id);
            h.process.decide(&id, request.id, Some("allow".into()));
            h.until_state(&id, SessionState::Running);
        }
        h.until_state(&id, SessionState::Idle);
        let kind = answer.unwrap_or(PermissionOptionKind::AllowOnce);
        let calls = script.calls();
        assert!(
            calls.contains(&format!("permission:{kind:?}")),
            "{permissions}: {calls:?}"
        );
    }
}

/// A prompt sent before Coris knew of the agent's turn goes out, and what
/// follows is its turn.
#[test]
fn a_prompt_sent_as_the_agent_starts_a_turn_is_not_lost() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = goes_on(vec![
        Step::say("a2", &["Looking."]),
        Step::WaitFor("itself".into()),
    ])
    .on_prompt(
        "more",
        vec![Step::WaitFor("mine".into()), Step::say("a3", &["Sure."])],
    );
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    h.process.prompt(&id, "more".into());
    h.until("the turn", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnStarted(3),
                ..
            }
        )
    });
    script.release("itself");
    std::thread::sleep(Duration::from_millis(100));
    script.release("mine");
    h.until("the end", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::TurnEnded(_),
                ..
            }
        )
    });
    // The agent's own turn became the message's: one end for both.
    assert_eq!(turn_ends(&h), [TurnOutcome::Ended, TurnOutcome::Ended]);
    let shown = outline(&h, &id);
    assert_eq!(shown[3], "by itself");
    assert_eq!(shown[shown.len() - 2..], ["agent:Sure.", "end"]);
    assert!(shown.contains(&"you:more".to_owned()));
}

/// A hidden command and another client's message are not the agent's own.
#[test]
fn only_the_agents_own_turns_have_the_line() {
    let tmp = dir();
    let script = Script::new()
        .on_prompt(
            "go",
            vec![
                Step::Commands(vec![("context".into(), String::new(), None)]),
                Step::say("a1", &["ok"]),
            ],
        )
        .on_prompt("/context", vec![Step::say("c", &["half full"])])
        .on_prompt("phone", vec![Step::say("a2", &["ok"])]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    answer_of(h.process.hidden(&id, "/context")).unwrap();
    h.turn(&id, "phone");
    assert!(!outline(&h, &id).contains(&"by itself".to_owned()));

    let script = Script::new()
        .on_prompt("go", vec![Step::say("a1", &["ok"])])
        .after_prompt(vec![
            Step::Sleep(100),
            Step::user_say("r1", &["from the phone"]),
            Step::say("a2", &["on it"]),
            Step::Usage {
                used: 1,
                size: 2,
                cost_cents: None,
            },
        ]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    let shown = outline(&h, &id);
    assert_eq!(shown[3..], ["you:from the phone", "agent:on it", "end"]);
}

/// An agent that dies during such a turn leaves the session usable.
#[test]
fn a_crash_ends_a_turn_the_agent_started() {
    if !over_v2() {
        return;
    }
    let tmp = dir();
    let script = goes_on(vec![Step::WaitFor("die".into()), Step::Exit(1)]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "go");
    h.until_state(&id, SessionState::Running);
    script.release("die");
    h.until("the crash", |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    assert_eq!(h.states[&id], SessionState::Idle);
    assert_eq!(turn_ends(&h), [TurnOutcome::Ended, TurnOutcome::Failed]);
}

// ---- options and choices (`085`) -------------------------------------------

/// Two models, an effort only the first has, a switch and a setting.
fn with_options() -> Script {
    let mut script = Script::new()
        .supports_load(true, Vec::new())
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    script.models = vec![
        ("big".into(), "Big".into()),
        ("small".into(), "Small".into()),
    ];
    script.efforts = vec![("low".into(), "Low".into()), ("high".into(), "High".into())];
    script.plain_models = vec!["small".into()];
    script.options = vec![
        crate::testing::FakeOption::new("fast", "Fast mode", "speed").about("Costs more."),
        crate::testing::FakeOption::new("context", "Context", "model_config")
            .values(&["200K", "1M"]),
    ];
    script
}

/// The choices and prompts the agent got, in order.
fn sent(script: &Script) -> Vec<String> {
    script
        .calls()
        .iter()
        .filter_map(|c| {
            c.strip_prefix("session/set_config_option:")
                .or_else(|| c.strip_prefix("session/prompt:"))
        })
        .map(str::to_owned)
        .collect()
}

impl Harness {
    fn config(&self, id: &SessionId) -> Vec<ConfigChoice> {
        let last = self.seen.iter().rev().find_map(|e| match e {
            AgentEvent::Session {
                session,
                event: SessionEvent::Config(c),
            } if session == id => Some(c.clone()),
            _ => None,
        });
        last.unwrap_or_default()
    }

    fn current(&self, id: &SessionId, option: &str) -> String {
        let config = self.config(id);
        let option = config.iter().find(|c| c.id == option);
        option.map(|c| c.current.clone()).unwrap_or_default()
    }

    fn until_ended(&mut self, id: &SessionId) -> TurnOutcome {
        let ended = self.until("the end", |e| {
            matches!(e, AgentEvent::Session { session, event: SessionEvent::TurnEnded(_) } if session == id)
        });
        match ended {
            AgentEvent::Session {
                event: SessionEvent::TurnEnded(outcome),
                ..
            } => outcome,
            _ => unreachable!(),
        }
    }

    /// What was refused, and the messages that came back.
    fn refused(&self) -> (Vec<String>, Vec<String>) {
        let (mut names, mut unsent) = (Vec::new(), Vec::new());
        for e in &self.seen {
            match e {
                AgentEvent::Session {
                    event: SessionEvent::ChoiceRefused { choice, .. },
                    ..
                } => names.push(choice.name.clone()),
                AgentEvent::Session {
                    event: SessionEvent::Unsent(m),
                    ..
                } => unsent.push(m.text.clone()),
                _ => {}
            }
        }
        (names, unsent)
    }
}

fn choice(option: &str, value: &str, kind: ConfigKind, kept: bool) -> Choice {
    Choice {
        option: option.into(),
        value: value.into(),
        name: value.into(),
        kind,
        kept,
    }
}

#[test]
fn switches_and_settings_are_read_and_sent_as_they_are() {
    let tmp = dir();
    let script = with_options();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    let config = h.config(&id);
    let kinds: Vec<_> = config.iter().map(|c| (c.kind, c.switch)).collect();
    assert_eq!(
        kinds,
        [
            (ConfigKind::Model, false),
            (ConfigKind::Effort, false),
            (ConfigKind::Speed, true),
            (ConfigKind::ModelSetting, false),
        ]
    );
    let fast = &config[2];
    assert_eq!(fast.current, crate::SWITCH_OFF);
    assert_eq!(fast.description.as_deref(), Some("Costs more."));
    h.process
        .set_config(&id, "fast".into(), crate::SWITCH_ON.into());
    h.until("fast", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::Config(c), .. } if c[2].is_faster())
    });
    assert_eq!(sent(&script), ["fast=true"]);
}

#[test]
fn a_message_waits_for_the_choices_made_before_it() {
    let tmp = dir();
    let script = with_options();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    // Out of order, one twice, and one that is current already.
    let choices = vec![
        choice("context", "1m", ConfigKind::ModelSetting, false),
        choice("effort", "high", ConfigKind::Effort, false),
        choice("model", "big", ConfigKind::Model, false),
    ];
    h.process.open_after(
        id.clone(),
        tmp.path().to_path_buf(),
        None,
        0,
        false,
        choices,
    );
    h.process.set_config(&id, "context".into(), "200k".into());
    h.process.set_config(&id, "context".into(), "1m".into());
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Ended);
    assert_eq!(sent(&script), ["effort=high", "context=1m", "hi"]);
    // Just before Send on an open session.
    h.process.set_config(&id, "fast".into(), "true".into());
    h.process.set_config(&id, "effort".into(), "low".into());
    h.process.prompt(&id, "again".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Ended);
    let sent = sent(&script);
    assert_eq!(sent.last().unwrap(), "again");
    assert_eq!(sent.len(), 6);
    let users = h.entries(&id);
    let users = users.iter().filter(|e| matches!(e, Entry::User { .. }));
    assert_eq!(users.count(), 2);
}

#[test]
fn a_refused_choice_gives_the_message_back() {
    let tmp = dir();
    let mut script = with_options();
    script.refuse_config = vec!["model=small".into()];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_config(&id, "model".into(), "small".into());
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Failed);
    assert_eq!(h.refused(), (vec!["Small".into()], vec!["hi".into()]));
    assert_eq!(h.current(&id, "model"), "big");
    assert_eq!(h.states[&id], SessionState::Idle);
    assert!(h.entries(&id).is_empty());
    // Sent again, it goes with what the agent has.
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Ended);
    assert_eq!(sent(&script), ["model=small", "hi"]);
}

#[test]
fn a_choice_the_new_model_does_not_have_is_refused() {
    let tmp = dir();
    let script = with_options();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    let choices = vec![
        choice("model", "small", ConfigKind::Model, false),
        choice("effort", "high", ConfigKind::Effort, false),
    ];
    h.process.open_after(
        id.clone(),
        tmp.path().to_path_buf(),
        None,
        0,
        false,
        choices,
    );
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Failed);
    assert_eq!(h.refused(), (vec!["high".into()], vec!["hi".into()]));
    assert_eq!(sent(&script), ["model=small"]);
}

#[test]
fn a_session_opened_again_gets_its_options_back() {
    let tmp = dir();
    let mut script = with_options();
    script.resume_forgets_config = true;
    let mut h = Harness::new(script.clone());
    h.ready();
    let resume = |h: &Harness, choices| {
        let id = SessionId::new();
        h.process.open_after(
            id.clone(),
            tmp.path().to_path_buf(),
            Some("fake-old".into()),
            1,
            false,
            choices,
        );
        h.process.prompt(&id, "hi".into());
        id
    };
    // The effort and the gone setting are not worth stopping a message for.
    let id = resume(
        &h,
        vec![
            choice("gone", "x", ConfigKind::ModelSetting, true),
            choice("effort", "high", ConfigKind::Effort, true),
            choice("model", "small", ConfigKind::Model, true),
        ],
    );
    assert_eq!(h.until_ended(&id), TurnOutcome::Ended);
    assert_eq!(sent(&script), ["model=small", "hi"]);
    assert_eq!(h.current(&id, "model"), "small");
    assert_eq!(h.refused().0, Vec::<String>::new());
}

#[test]
fn a_session_whose_model_is_gone_does_not_send() {
    let tmp = dir();
    let mut script = with_options();
    script.resume_forgets_config = true;
    script.refuse_config = vec!["model=retired".into()];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process.open_after(
        id.clone(),
        tmp.path().to_path_buf(),
        Some("fake-old".into()),
        1,
        false,
        vec![choice("model", "retired", ConfigKind::Model, true)],
    );
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Failed);
    assert_eq!(h.refused(), (vec!["retired".into()], vec!["hi".into()]));
    assert_eq!(sent(&script), ["model=retired"]);
}

#[test]
fn stop_takes_back_a_message_that_waits_for_a_choice() {
    let tmp = dir();
    let mut script = with_options();
    script.silent_config = true;
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_config(&id, "model".into(), "small".into());
    h.process.prompt(&id, "hi".into());
    h.process.cancel(&id);
    assert_eq!(h.until_ended(&id), TurnOutcome::Stopped);
    assert_eq!(h.refused(), (Vec::new(), vec!["hi".into()]));
    assert!(h.entries(&id).is_empty());
    assert_eq!(h.states[&id], SessionState::Idle);
    assert!(!sent(&script).contains(&"hi".to_owned()));
}

#[test]
fn clearing_a_session_keeps_its_options() {
    let tmp = dir();
    let script = with_options();
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_config(&id, "effort".into(), "high".into());
    h.until("high", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::Config(c), .. } if c[1].current == "high")
    });
    h.process.clear(&id);
    h.process.prompt(&id, "hi".into());
    assert_eq!(h.until_ended(&id), TurnOutcome::Ended);
    assert_eq!(h.current(&id, "effort"), "high");
}

// ---- the account (`085`) ----------------------------------------------------

fn account(label: &str, email: &str, active: Option<bool>) -> crate::testing::FakeAccount {
    crate::testing::FakeAccount {
        label: label.into(),
        name: Some("Ada Example".into()),
        email: Some(email.into()),
        organization: Some("Example Ltd".into()),
        active,
        ..Default::default()
    }
}

fn with_account() -> Script {
    let mut script = Script::new();
    script.accounts = Some(vec![account("Max", "ada@example.com", None)]);
    script.logins = vec![
        ("sub".into(), "Subscription".into(), true),
        ("key".into(), "Console".into(), false),
    ];
    script.logout = Some(crate::testing::FakeLogout::Leaves(Vec::new()));
    script
}

impl Harness {
    fn account(&mut self) -> AccountState {
        match self.until("the account", |e| matches!(e, AgentEvent::Account(_))) {
            AgentEvent::Account(state) => state,
            _ => unreachable!(),
        }
    }

    fn logins(&mut self) -> Logins {
        match self.until("the logins", |e| matches!(e, AgentEvent::Logins(_))) {
            AgentEvent::Logins(logins) => logins,
            _ => unreachable!(),
        }
    }
}

fn labels(state: &AccountState) -> Vec<&str> {
    match state {
        AccountState::LoggedIn(accounts) => accounts.iter().map(|a| a.label.as_str()).collect(),
        state => panic!("{state:?}"),
    }
}

#[test]
fn the_account_is_read_at_start_and_when_asked() {
    let script = with_account();
    let mut h = Harness::new(script.clone());
    let logins = h.logins();
    assert!(logins.account && logins.logout);
    let ways: Vec<_> = logins
        .methods
        .iter()
        .map(|m| (m.id.as_str(), m.terminal_args.is_some()))
        .collect();
    assert_eq!(ways, [("sub", true), ("key", false)]);
    let AccountState::LoggedIn(accounts) = h.account() else {
        panic!("logged out");
    };
    assert_eq!(accounts[0].label, "Max");
    assert_eq!(accounts[0].email.as_deref(), Some("ada@example.com"));
    assert_eq!(accounts[0].organization.as_deref(), Some("Example Ltd"));
    h.process.refresh_account();
    assert_eq!(labels(&h.account()), ["Max"]);
    let asked = |c: &&String| *c == "auth/status";
    assert_eq!(script.calls().iter().filter(asked).count(), 2);
}

#[test]
fn only_the_active_accounts_show() {
    let mut script = with_account();
    script.accounts = Some(vec![
        account("Max", "ada@example.com", Some(false)),
        account("Key", "ops@example.com", Some(true)),
    ]);
    assert_eq!(labels(&Harness::new(script).account()), ["Key"]);
}

#[test]
fn a_state_coris_does_not_know_is_not_reported() {
    for state in ["unknown", "not_required", "_vendor"] {
        let mut script = with_account();
        script.auth_state = Some(state.into());
        assert_eq!(Harness::new(script).account(), AccountState::NotReported);
    }
}

#[test]
fn an_agent_without_an_account_is_not_asked() {
    let script = Script::new();
    let mut h = Harness::new(script.clone());
    assert_eq!(h.logins(), Logins::default());
    h.process.refresh_account();
    h.open(dir().path());
    assert!(!script.calls().iter().any(|c| c.starts_with("auth/")));
}

#[test]
fn logging_out_and_in_reports_the_account_again() {
    let script = with_account();
    let mut h = Harness::new(script.clone());
    h.account();
    h.process.logout();
    h.until("logged out", |e| *e == AgentEvent::LogoutEnded(Ok(())));
    assert_eq!(h.account(), AccountState::LoggedOut);
    h.process.authenticate("key".into());
    h.until("logged in", |e| *e == AgentEvent::LoginEnded(Ok(())));
    h.until("the account", |e| {
        matches!(e, AgentEvent::Account(AccountState::LoggedIn(_)))
    });
    let logouts = script
        .calls()
        .iter()
        .filter(|c| *c == "auth/logout")
        .count();
    assert_eq!(logouts, 1);
}

#[test]
fn a_logout_that_fails_says_why_and_the_account_stays() {
    let mut script = with_account();
    script.logout = Some(crate::testing::FakeLogout::Fails("no network".into()));
    let mut h = Harness::new(script);
    h.account();
    h.process.logout();
    h.until("the reason", |e| {
        *e == AgentEvent::LogoutEnded(Err("no network".into()))
    });
    assert_eq!(labels(&h.account()), ["Max"]);
}

#[test]
fn the_account_is_in_no_log_and_no_debug_text() {
    let mut script = with_account();
    script.logout = Some(crate::testing::FakeLogout::Leaves(vec![account(
        "Key",
        "ops@example.com",
        None,
    )]));
    let mut h = Harness::new(script);
    h.account();
    h.process.authenticate("key".into());
    h.until("logged in", |e| matches!(e, AgentEvent::LoginEnded(_)));
    h.account();
    h.process.logout();
    h.until("logged out", |e| matches!(e, AgentEvent::LogoutEnded(_)));
    while labels(&h.account()) != ["Key"] {}
    let mut text = h.process.traffic().join("\n");
    assert!(text.contains("auth/status"));
    text.push_str(&format!("{:?}", h.seen));
    for word in ["ada@", "ops@", "Ada", "Example Ltd"] {
        assert!(!text.contains(word), "{word} in {text}");
    }
}

/// The answer to `session/load` may leave the options out: a choice made
/// while it is on its way is not taken for one that is gone.
#[test]
fn a_choice_made_while_a_session_opens_reaches_an_agent_that_told_no_options() {
    let tmp = dir();
    let mut script = Script::new().supports_load(true, Vec::new());
    script.models = vec![
        ("small".into(), "Small".into()),
        ("big".into(), "Big".into()),
    ];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process
        .open(id.clone(), tmp.path().to_path_buf(), Some("old".into()));
    h.process.set_config(&id, "model".into(), "big".into());
    h.turn(&id, "hello");
    assert_eq!(sent(&script), ["model=big", "hello"]);
}

// ---- more folders than one (`085` US4)

/// An agent that takes more folders and has background tasks at hand.
fn with_folders() -> Script {
    let mut script = with_options();
    script.folders = true;
    script.resume = true;
    script
}

fn canonical(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().canonicalize().unwrap()
}

/// The folders of the open requests, as `resume:<name>,<name>`.
fn told(script: &Script) -> Vec<(String, Vec<PathBuf>)> {
    script
        .calls()
        .iter()
        .filter_map(|c| c.strip_prefix("folders:")?.split_once(':'))
        .map(|(request, paths)| {
            let paths = paths.split(',').filter(|p| !p.is_empty());
            (request.to_owned(), paths.map(PathBuf::from).collect())
        })
        .collect()
}

impl Harness {
    fn until_folders(&mut self, id: &SessionId) -> Vec<PathBuf> {
        let event = self.until("folders", |e| {
            matches!(e, AgentEvent::Session { session, event: SessionEvent::Folders(_) } if session == id)
        });
        match event {
            AgentEvent::Session {
                event: SessionEvent::Folders(folders),
                ..
            } => folders,
            _ => unreachable!(),
        }
    }

    fn until_waiting(&mut self, id: &SessionId, want: Option<Vec<PathBuf>>) {
        self.until("folders waiting", |e| {
            matches!(e, AgentEvent::Session { session, event: SessionEvent::FoldersWaiting(w) } if session == id && *w == want)
        });
    }
}

#[test]
fn every_open_request_says_the_folders() {
    let (tmp, web) = (dir(), dir());
    let folders = vec![canonical(&web)];
    let mut script = with_folders();
    script.fork = true;
    script.close = true;
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process
        .set_folders(&id, folders.clone(), FolderChange::WhenQuiet);
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    let fork = SessionId::new();
    h.process
        .fork(&id, fork.clone(), "c".into(), tmp.path().to_path_buf());
    h.until_state(&fork, SessionState::Idle);
    h.process.clear(&id);
    h.until_state(&id, SessionState::Idle);
    let again = SessionId::new();
    h.process
        .set_folders(&again, folders.clone(), FolderChange::WhenQuiet);
    h.process.open(
        again.clone(),
        tmp.path().to_path_buf(),
        Some("fake-1".into()),
    );
    h.until_state(&again, SessionState::Idle);
    let told = told(&script);
    let requests: Vec<&str> = told.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(requests, ["new", "fork", "new", "load"]);
    assert!(told.iter().all(|(_, f)| *f == folders), "{told:?}");
}

/// `091` R7: also where the driver opens a session by itself, long after the
/// window looked at the folder.
#[test]
fn every_open_request_looks_at_what_the_folder_brings() {
    for leaves_out in [true, false] {
        let tmp = dir();
        let mut script = with_folders();
        script.fork = true;
        let mut h = Harness::new(script.clone());
        h.ready();
        let allowed = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let now = allowed.clone();
        let brings = crate::mcp::Brings::new(leaves_out, move || {
            now.load(Ordering::SeqCst).then(|| vec!["run.sh".into()])
        });
        let launch = crate::mcp::McpLaunch {
            brings: Some(brings),
            ..Default::default()
        };
        let id = SessionId::new();
        h.process.set_mcp(&id, launch);
        h.process.open(id.clone(), tmp.path().to_path_buf(), None);
        h.until_state(&id, SessionState::Idle);
        let options =
            |method: &str| mcp_sent(&script, method)["meta"]["claudeCode"]["options"].clone();
        let new = options("new");
        assert!(new["settingSources"].is_null());
        let asks = new["settings"]["permissions"]["ask"].to_string();
        assert!(asks.contains("Edit(**/run.sh)"), "{asks}");

        allowed.store(false, Ordering::SeqCst);
        let fork = SessionId::new();
        h.process
            .fork(&id, fork.clone(), "c".into(), tmp.path().to_path_buf());
        if leaves_out {
            h.until_state(&fork, SessionState::Idle);
            let user = serde_json::json!(["user"]);
            assert_eq!(options("fork")["settingSources"], user);
        } else {
            h.until("the refusal", |e| {
                matches!(e, AgentEvent::Session { session, event: SessionEvent::State(SessionState::Failed { reason }) }
                    if *session == fork && reason.contains("What this folder brings"))
            });
            let sent = script.calls();
            assert!(!sent.iter().any(|c| c.starts_with("mcp:fork:")), "{sent:?}");
        }
    }
}

#[test]
fn an_agent_with_one_folder_is_not_told_of_more() {
    let (tmp, web) = (dir(), dir());
    let mut script = with_folders();
    script.folders = false;
    script.refuse_folders = vec![crate::folders::name(&canonical(&web))];
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process
        .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
}

#[test]
fn an_added_folder_is_reached_and_a_third_or_a_link_out_is_not() {
    // Version 2 has no files of the client.
    if over_v2() {
        return;
    }
    let (tmp, web, third) = (dir(), dir(), dir());
    std::fs::write(web.path().join("a.txt"), "in web").unwrap();
    std::fs::write(third.path().join("secret"), "no").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(third.path().join("secret"), web.path().join("link")).unwrap();
    let read = |path: PathBuf| Step::Read {
        path,
        line: None,
        limit: None,
    };
    let mut script = with_folders().on_prompt(
        "files",
        vec![
            read(web.path().join("a.txt")),
            read(third.path().join("secret")),
            read(web.path().join("link")),
            Step::Write {
                path: web.path().join("new.txt"),
                text: "hello".into(),
            },
        ],
    );
    script.prompts.rotate_right(1);
    let mut h = Harness::new(script);
    h.ready();
    let id = SessionId::new();
    h.process
        .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    h.process.prompt(&id, "files".into());
    answer_files(&mut h, None, false);
    let text = h.agent_text(&id).concat();
    assert!(text.contains("read: in web"), "{text}");
    assert!(!text.contains("read: no"), "{text}");
    assert_eq!(text.matches("read error").count(), 2, "{text}");
    let new = web.path().join("new.txt");
    assert_eq!(std::fs::read_to_string(new).unwrap(), "hello");
    assert!(h.seen.iter().any(|e| matches!(e,
        AgentEvent::Session { event: SessionEvent::FileChanged { path, .. }, .. }
            if *path == canonical(&web).join("new.txt"))));
}

#[test]
fn a_folder_is_added_between_two_turns_with_the_options_kept() {
    let (tmp, web) = (dir(), dir());
    let folders = vec![canonical(&web)];
    let mut script = with_folders().on_prompt("long", vec![Step::WaitFor("on".into())]);
    script.prompts.rotate_right(1);
    script.resume_forgets_config = true;
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.set_config(&id, "model".into(), "small".into());
    h.process.prompt(&id, "long".into());
    h.until_state(&id, SessionState::Running);
    h.process
        .set_folders(&id, folders.clone(), FolderChange::WhenQuiet);
    h.until_waiting(&id, Some(folders.clone()));
    assert_eq!(told(&script).len(), 1, "nothing before the turn is over");
    script.release("on");
    h.until_ended(&id);
    // Sent as the next queued message is: right after the turn.
    h.process.prompt(&id, "next".into());
    assert_eq!(h.until_folders(&id), folders);
    h.until_waiting(&id, None);
    h.until_ended(&id);
    assert_eq!(told(&script)[1], ("resume".to_owned(), folders));
    // The model is set again before the next message goes out.
    assert_eq!(
        sent(&script),
        ["model=small", "long", "model=small", "next"]
    );
    // The conversation is kept, and no message was sent for it.
    let users = h.entries(&id);
    let users = users.iter().filter(|e| matches!(e, Entry::User { .. }));
    assert_eq!(users.count(), 2);
}

#[test]
fn a_waiting_change_is_taken_back() {
    let (tmp, web) = (dir(), dir());
    let mut script = with_folders().on_prompt("long", vec![Step::WaitFor("on".into())]);
    script.prompts.rotate_right(1);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "long".into());
    h.until_state(&id, SessionState::Running);
    h.process
        .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
    h.until_waiting(&id, Some(vec![canonical(&web)]));
    h.process.keep_folders(&id);
    h.until_waiting(&id, None);
    script.release("on");
    h.until_ended(&id);
    h.turn(&id, "next");
    assert_eq!(told(&script).len(), 1);
}

#[test]
fn background_work_is_waited_for_unless_told_otherwise() {
    // Version 1 reports none.
    if !over_v2() {
        return;
    }
    let (tmp, web) = (dir(), dir());
    let folders = vec![canonical(&web)];
    let mut script = leaves_running().after_prompt(vec![
        Step::WaitFor("end".into()),
        Step::task_exit("t1", Some(0)),
        Step::background(&[]),
    ]);
    (script.folders, script.resume) = (true, true);
    let start = |script: &Script| {
        let mut h = Harness::new(script.clone());
        h.ready();
        let id = h.open(tmp.path());
        h.turn(&id, "go");
        h.until_tasks(&id, "a task", |l| l.running_count() == 1);
        h.process
            .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
        h.until_waiting(&id, Some(vec![canonical(&web)]));
        (h, id)
    };
    let (mut h, id) = start(&script);
    assert_eq!(told(&script).len(), 1);
    script.release("end");
    assert_eq!(h.until_folders(&id), folders);
    assert_eq!(h.tasks[&id].running_count(), 0);
    drop(h);

    // "Add Now" ends it.
    let mut script = leaves_running();
    (script.folders, script.resume) = (true, true);
    let (mut h, id) = start(&script);
    h.process
        .set_folders(&id, folders.clone(), FolderChange::Now);
    assert_eq!(h.until_folders(&id), folders);
    let ended = h.tasks[&id].of_call("t1").unwrap().state;
    assert!(matches!(ended, crate::TaskState::Stopped(_)), "{ended:?}");
}

#[test]
fn a_folder_the_agent_refuses_leaves_the_old_ones_and_a_line() {
    let (tmp, web, docs) = (dir(), dir(), dir());
    let mut script = with_folders();
    script.refuse_folders = vec![crate::folders::name(&canonical(&docs))];
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process
        .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    h.process.set_folders(
        &id,
        vec![canonical(&web), canonical(&docs)],
        FolderChange::WhenQuiet,
    );
    assert_eq!(h.until_folders(&id), [canonical(&web)]);
    h.until_state(&id, SessionState::Idle);
    let name = crate::folders::name(&canonical(&docs));
    let line = h.entries(&id).into_iter().find_map(|e| match e {
        Entry::Notice(Notice::Folders(text)) => Some(text),
        _ => None,
    });
    let line = line.expect("a line");
    assert!(
        line.starts_with(&format!("{name} is not added: ")),
        "{line}"
    );
    h.turn(&id, "go on");
}

#[test]
fn an_untrusted_folder_is_refused_at_once_and_told_after_the_turn() {
    // Version 2 has no files of the client.
    if over_v2() {
        return;
    }
    let (tmp, web) = (dir(), dir());
    std::fs::write(web.path().join("a.txt"), "in web").unwrap();
    let mut script = with_folders().on_prompt(
        "long",
        vec![
            Step::WaitFor("on".into()),
            Step::Read {
                path: web.path().join("a.txt"),
                line: None,
                limit: None,
            },
        ],
    );
    script.prompts.rotate_right(1);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = SessionId::new();
    h.process
        .set_folders(&id, vec![canonical(&web)], FolderChange::WhenQuiet);
    h.process.open(id.clone(), tmp.path().to_path_buf(), None);
    h.until_state(&id, SessionState::Idle);
    h.process.prompt(&id, "long".into());
    h.until_state(&id, SessionState::Running);
    h.process
        .set_folders(&id, Vec::new(), FolderChange::Untrusted);
    // Cancel does not bring it back.
    h.process.keep_folders(&id);
    h.until_waiting(&id, Some(Vec::new()));
    script.release("on");
    assert_eq!(h.until_folders(&id), Vec::<PathBuf>::new());
    let text = h.agent_text(&id).concat();
    assert!(
        text.contains("read error") && !text.contains("in web"),
        "{text}"
    );
    assert_eq!(told(&script).last().unwrap().1, Vec::<PathBuf>::new());
}

fn reviews(h: &Harness, id: &SessionId) -> Vec<crate::CodeReview> {
    let review = |e| match e {
        Entry::CodeReview(r) => Some(*r),
        _ => None,
    };
    h.entries(id).into_iter().filter_map(review).collect()
}

fn finding_at(file: &str, line: u32, summary: &str) -> serde_json::Value {
    serde_json::json!({ "file": file, "line": line, "summary": summary, "severity": "nit" })
}

/// `087`: over both versions the messages of contracts/wire.md become one
/// card, also a sub-agent's; a call that failed stays a call.
#[test]
fn a_code_review_becomes_a_card() {
    let tmp = dir();
    std::fs::write(tmp.path().join("a.py"), "one\ntwo\n").unwrap();
    let list = |text: &str| serde_json::json!([finding_at("a.py", 2, text)]);
    let ends = |id: &str, status, parent: Option<&str>| Step::Findings {
        id: id.into(),
        list: list("Theirs."),
        status,
        parent: parent.map(str::to_owned),
    };
    let script = Script::new()
        .on_prompt(
            "/code-review low",
            vec![
                Step::findings("f", list("Wrong.")),
                Step::say("m", &["One finding."]),
            ],
        )
        .on_prompt(
            "sub",
            vec![
                Step::tool("agent", ToolKind::Think, "Review", ToolStatus::Running)
                    .subagent("Explore", "review it"),
                ends("g", ToolStatus::Completed, Some("agent")),
            ],
        )
        .on_prompt("fails", vec![ends("h", ToolStatus::Failed, None)]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    h.turn(&id, "/code-review low");
    let kinds: Vec<&str> = h
        .entries(&id)
        .iter()
        .map(|e| match e {
            Entry::User { .. } => "user",
            Entry::CodeReview(_) => "review",
            Entry::Agent { .. } => "agent",
            Entry::TurnEnd { .. } => "end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["user", "review", "agent", "end"]);
    let review = &reviews(&h, &id)[0];
    assert_eq!((review.call.as_str(), review.turn), ("f", 1));
    assert_eq!(review.asked(), Some("low"));
    assert_eq!(review.level.as_deref(), Some("medium"));
    let finding = &review.findings[0];
    let file = tmp.path().canonicalize().unwrap().join("a.py");
    assert_eq!(finding.path.as_ref(), Some(&file));
    assert_eq!(finding.anchor.as_ref().unwrap().line, "two");
    assert!(finding.blob.is_some());
    h.turn(&id, "sub");
    assert_eq!(reviews(&h, &id)[1].call, "g");
    h.turn(&id, "fails");
    assert_eq!(reviews(&h, &id).len(), 2);
}

/// `087` R6: a place leads only to a file inside the session's folders.
#[cfg(unix)]
#[test]
fn a_finding_points_only_inside_the_sessions_folders() {
    let tmp = dir();
    let top = tmp.path().canonicalize().unwrap();
    let work = top.join("repo/sub");
    std::fs::create_dir_all(work.join("folder")).unwrap();
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(top.join("repo"))
        .status();
    assert!(git.unwrap().success());
    for file in ["repo/sub/a.py", "repo/top.py", "out.py"] {
        std::fs::write(top.join(file), "x\n").unwrap();
    }
    std::os::unix::fs::symlink(top.join("out.py"), work.join("link.py")).unwrap();
    let absolute = work.join("a.py").display().to_string();
    let outside = top.join("out.py").display().to_string();
    let files = [
        "a.py",
        "sub/a.py",
        absolute.as_str(),
        "folder/../a.py",
        "top.py",
        "../top.py",
        "../../out.py",
        outside.as_str(),
        "link.py",
        "folder",
        "missing.py",
    ];
    let list: Vec<_> = files.iter().map(|f| finding_at(f, 1, f)).collect();
    let script = Script::new().on_prompt("*", vec![Step::findings("f", list.into())]);
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(&work);
    h.turn(&id, "/code-review");
    let review = &reviews(&h, &id)[0];
    let inside: Vec<&str> = review
        .findings
        .iter()
        .filter(|f| f.path.is_some())
        .map(|f| f.file.as_str())
        .collect();
    assert_eq!(inside, files[..4]);
    for finding in &review.findings {
        assert!(finding.path.iter().all(|p| *p == work.join("a.py")));
        assert_eq!(finding.path.is_some(), finding.blob.is_some());
    }
}

/// `087` R3: how a turn that got findings ends. Each prompt asks for the
/// finding of `a.py`; what the agent does is the script's.
#[test]
fn a_turn_that_fixes_tells_which_files_differ() {
    let tmp = dir();
    let top = tmp.path().canonicalize().unwrap();
    let file = top.join("a.py");
    std::fs::write(&file, "one\n").unwrap();
    std::fs::write(top.join("b.py"), "b\n").unwrap();
    let edit = |call: &str, path: &Path, text: &str| Step::EditBehindBack {
        tool_call: call.into(),
        path: path.into(),
        text: text.into(),
    };
    let write = |path: &Path| Step::Write {
        path: path.into(),
        text: "written\n".into(),
    };
    let script = Script::new()
        .on_prompt(
            "tool",
            vec![edit("e1", &file, "two\n"), Step::say("", &["Fixed.\n"])],
        )
        .on_prompt("client", vec![write(&file)])
        .on_prompt(
            "shell",
            vec![
                Step::say("", &["I ran it.\n\nAll done."]),
                Step::WaitFor("shell".into()),
            ],
        )
        .on_prompt(
            "other",
            vec![
                edit("e2", &top.join("b.py"), "B\n"),
                Step::say("", &["Elsewhere."]),
            ],
        )
        .on_prompt("nothing", vec![Step::say("", &["I could not."])])
        .on_prompt("stop", vec![Step::say("", &["Working"]), Step::WaitCancel])
        .on_prompt("refused", vec![Step::RefusePrompt("no".into())])
        .on_prompt("plain", vec![edit("e3", &file, "plain\n")]);
    let mut h = Harness::new(script.clone());
    h.ready();
    let id = h.open(&top);
    let to_fix = |text: &str| OutgoingMessage {
        text: text.into(),
        findings: vec![crate::findings::ToFix {
            finding: crate::FindingRef {
                review: "r".into(),
                finding: 0,
            },
            path: Some(file.clone()),
        }],
        ..OutgoingMessage::default()
    };
    let ended = |h: &mut Harness| {
        let from = h.seen.len();
        h.until("the end", |e| {
            matches!(
                e,
                AgentEvent::Session {
                    event: SessionEvent::TurnEnded(_),
                    ..
                }
            )
        });
        h.seen[from..].iter().find_map(|e| match e {
            AgentEvent::Session {
                event: SessionEvent::FixEnded { differs, last, .. },
                ..
            } => Some((differs.clone(), last.clone())),
            _ => None,
        })
    };
    let differs = vec![file.clone()];
    for (prompt, want) in [
        ("tool", Some((differs.clone(), "Fixed."))),
        ("client", Some((differs.clone(), "write ok"))),
        ("shell", Some((differs.clone(), "All done."))),
        ("other", Some((vec![], "Elsewhere."))),
        ("nothing", Some((vec![], "I could not."))),
        ("stop", Some((vec![], "Stopped by you"))),
        ("refused", None),
    ] {
        // Version 2 has no file writes through the client.
        if prompt == "client" && over_v2() {
            continue;
        }
        h.process.prompt(&id, to_fix(prompt));
        h.until_state(&id, SessionState::Running);
        if prompt == "shell" {
            // No call of the agent says that it writes the file.
            std::fs::write(&file, "by a command\n").unwrap();
            script.release("shell");
        }
        if prompt == "stop" {
            h.process.cancel(&id);
        }
        let want = want.map(|(files, last)| (files, last.to_owned()));
        assert_eq!(ended(&mut h), want, "{prompt}");
    }
    h.process.prompt(&id, "plain".into());
    assert_eq!(ended(&mut h), None, "a message without findings");
}

/// A message steered into a turn makes it one that fixes.
#[test]
fn a_steered_fix_belongs_to_the_turn_it_joins() {
    let tmp = dir();
    let file = tmp.path().canonicalize().unwrap().join("a.py");
    std::fs::write(&file, "one\n").unwrap();
    let mut h = Harness::new(steer_script(true));
    h.ready();
    let id = h.open(tmp.path());
    h.process.prompt(&id, "go".into());
    h.until_state(&id, SessionState::Running);
    let mut message = OutgoingMessage::text("fix it");
    message.findings = vec![crate::findings::ToFix {
        finding: crate::FindingRef {
            review: "r".into(),
            finding: 0,
        },
        path: Some(file.clone()),
    }];
    h.process.steer(&id, message);
    h.until("steered", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::Conversation(c), .. }
            if c.iter().any(|(_, e)| matches!(e, Entry::User { steered: true, .. })))
    });
    std::fs::write(&file, "two\n").unwrap();
    h.process.cancel(&id);
    h.until("the end of the fix", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::FixEnded { turn: 1, differs, .. }, .. }
            if *differs == [file.clone()])
    });
}

// Between sessions (`089`).

use crate::between::{Asked, By, How, Peer, SessionCall};

/// An agent that calls tools of Coris when it is asked "go".
fn caller(steps: Vec<Step>) -> Script {
    let mut script = Script::new().on_prompt("go", steps);
    script.mcp_acp = true;
    script
}

fn own() -> crate::mcp::McpLaunch {
    crate::mcp::McpLaunch {
        own: true,
        ..Default::default()
    }
}

fn rename(id: &str, gives_up: Option<Duration>) -> Vec<Step> {
    let arguments = serde_json::json!({ "session": "b", "name": "Cart", "from": "forged" });
    Step::own_tool(id, "rename_session", arguments, gives_up)
}

fn step(request: RequestId, asked: &Asked, state: StepState) -> SessionStep {
    SessionStep {
        id: request,
        at: request.0,
        tool_call: Some("t1".into()),
        call: asked.call.clone(),
        with: asked.session.clone().map(|id| Peer {
            id,
            title: "Old".into(),
            agent: "Fake".into(),
        }),
        state,
    }
}

impl Harness {
    fn open_own(&mut self, dir: &Path) -> SessionId {
        let id = SessionId::new();
        self.process.set_mcp(&id, own());
        self.process.open(id.clone(), dir.to_path_buf(), None);
        self.until_state(&id, SessionState::Idle);
        id
    }

    /// The next call of an own tool: whose, its id and what it asks for.
    fn call(&mut self) -> (SessionId, RequestId, Asked) {
        let event = self.until("a call", |e| {
            matches!(
                e,
                AgentEvent::Session {
                    event: SessionEvent::SessionCall { .. },
                    ..
                }
            )
        });
        match event {
            AgentEvent::Session {
                session,
                event:
                    SessionEvent::SessionCall {
                        request,
                        tool_call,
                        asked,
                    },
            } => {
                assert_eq!(tool_call.as_deref(), Some("t1"));
                (session, request, asked)
            }
            _ => unreachable!(),
        }
    }

    fn until_gone(&mut self, request: RequestId) {
        self.until("the call is gone", |e| {
            matches!(e, AgentEvent::Session { event: SessionEvent::CallGone(r), .. } if *r == request)
        });
    }

    fn steps(&self, id: &SessionId) -> Vec<SessionStep> {
        self.entries(id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Session(s) => Some(*s),
                _ => None,
            })
            .collect()
    }
}

/// Waits for the fake to record a line that begins so.
fn tool_told(script: &Script, tool: &str) -> Vec<String> {
    let prefix = format!("told:{tool}:");
    for _ in 0..300 {
        let calls = script.calls();
        let told: Vec<String> = calls
            .iter()
            .filter_map(|c| c.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        if !told.is_empty() {
            return told;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{tool} was not answered: {:#?}", script.calls());
}

/// FR-004, FR-005: the call comes with whose it is, waits in the transcript,
/// and the agent is told what came of it.
#[test]
fn a_call_waits_and_is_answered_with_what_came_of_it() {
    let tmp = dir();
    let script = caller(rename("t1", None));
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open_own(tmp.path());
    assert!(h.seen.iter().any(|e| matches!(
        e,
        AgentEvent::Session { event: SessionEvent::Caps(c), .. } if c.sessions
    )));
    let sent = mcp_sent(&log, "new");
    assert_eq!(sent["servers"][0]["type"], "acp");
    assert_eq!(sent["servers"][0]["name"], "coris");
    let options = &sent["meta"]["claudeCode"]["options"];
    assert_eq!(
        options["disallowedTools"],
        serde_json::json!(["ListAgents"])
    );
    assert_eq!(options["settings"]["crossSessionInbound"], "refuse");

    h.process.prompt(&id, "go".into());
    let (whose, request, asked) = h.call();
    assert_eq!(whose, id);
    let name = String::from("Cart");
    assert_eq!(asked.call, SessionCall::Rename { name });
    assert_eq!(asked.session, Some(SessionId("b".into())));

    h.process
        .show_step(&id, step(request, &asked, StepState::Waiting));
    h.until_state(&id, SessionState::NeedsApproval);
    assert!(h.steps(&id)[0].waits());
    let done = StepState::Done {
        by: By::Once,
        how: How::Renamed {
            from: "Old".into(),
            undone: false,
        },
    };
    let ended = step(request, &asked, done);
    h.process
        .end_call(&id, ended.clone(), "Renamed.".into(), false);
    h.until_state(&id, SessionState::Running);
    h.until_state(&id, SessionState::Idle);
    assert_eq!(h.steps(&id), [ended]);
    assert_eq!(tool_told(&log, "rename_session"), ["ok:Renamed."]);
    // One word at once, so the agent goes on waiting (research R3).
    let calls = log.calls();
    let notes = calls
        .iter()
        .filter(|c| *c == "mcp/message:notifications/message");
    assert_eq!(notes.count(), 1);
}

/// `074` R13: a line of Coris is in the transcript, and the agent does not
/// hear of it.
#[test]
fn a_line_about_the_pull_request_is_not_told_to_the_agent() {
    use crate::pull_request::{PrLine, PrLineKind};
    let tmp = dir();
    let script = Script::default();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    let line = PrLine {
        number: 128,
        at: 7,
        kind: PrLineKind::Closed,
    };
    let before = log.calls();
    h.process.note(&id, line.clone());
    h.until("the line", |e| {
        matches!(e, AgentEvent::Session { event: SessionEvent::Conversation(changes), .. }
            if changes.iter().any(|(_, e)| *e == Entry::PullRequest(line.clone())))
    });
    assert_eq!(h.entries(&id), [Entry::PullRequest(line)]);
    assert_eq!(log.calls(), before);
}

/// `082` FR-011: the same for the tests after a turn, whose line changes in
/// its place.
#[test]
fn the_line_about_the_tests_is_not_told_to_the_agent() {
    use crate::{TestsLine, TestsState};
    let tmp = dir();
    let script = Script::default();
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open(tmp.path());
    let before = log.calls();
    let mut line = TestsLine {
        id: 7,
        what: vec!["api".into()],
        state: TestsState::Waiting { turn: false },
        notes: Vec::new(),
    };
    for state in [line.state.clone(), TestsState::DidNotBuild] {
        line.state = state;
        h.process.show_tests(&id, line.clone());
        h.until("the line", |e| {
            matches!(e, AgentEvent::Session { event: SessionEvent::Conversation(changes), .. }
                if changes.iter().any(|(_, e)| *e == Entry::Tests(line.clone())))
        });
        assert_eq!(h.entries(&id), [Entry::Tests(line.clone())]);
    }
    assert_eq!(log.calls(), before);
}

/// FR-005: the id a session was given says whose call it is.
#[test]
fn two_sessions_of_one_process_are_told_apart() {
    let tmp = dir();
    let script = caller(rename("t1", None));
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let (a, b) = (h.open_own(tmp.path()), h.open_own(tmp.path()));
    let (one, two) = (log.own_id("fake-1").unwrap(), log.own_id("fake-2").unwrap());
    assert_ne!(one, two);
    for id in [&b, &a] {
        h.process.prompt(id, "go".into());
        let (whose, request, asked) = h.call();
        assert_eq!(whose, *id);
        let why = StepState::NotDone(Why::Denied);
        let no = step(request, &asked, why);
        let (text, error) = no.answer();
        h.process.end_call(id, no, text, error);
        h.until_state(id, SessionState::Idle);
    }
}

/// A session without the tools, and an agent that takes none.
#[test]
fn only_a_session_that_may_gets_the_tools() {
    let tmp = dir();
    for (announced, given) in [(true, false), (false, true)] {
        let mut script = caller(rename("t1", None));
        script.mcp_acp = announced;
        let log = script.clone();
        let mut h = Harness::new(script);
        h.ready();
        let id = match given {
            true => h.open_own(tmp.path()),
            false => h.open(tmp.path()),
        };
        h.turn(&id, "go");
        assert_eq!(tool_told(&log, "rename_session"), ["no server"]);
        // Claude Code's own way round Coris stays shut either way.
        let sent = mcp_sent(&log, "new");
        let options = &sent["meta"]["claudeCode"]["options"];
        assert_eq!(options["settings"]["crossSessionInbound"], "refuse");
    }
}

/// US2.5: what ends a call that waits: the turn, the agent, a clear.
#[test]
fn a_waiting_call_ends_with_its_turn_and_when_the_agent_gives_up() {
    let tmp = dir();
    let late = Some(Duration::from_millis(80));
    for gives_up in [None, late] {
        let script = caller(rename("t1", gives_up));
        let log = script.clone();
        let mut h = Harness::new(script);
        h.ready();
        let id = h.open_own(tmp.path());
        h.process.prompt(&id, "go".into());
        let (_, request, asked) = h.call();
        h.process
            .show_step(&id, step(request, &asked, StepState::Waiting));
        if gives_up.is_none() {
            h.until_state(&id, SessionState::NeedsApproval);
            h.process.cancel(&id);
        }
        h.until_gone(request);
        let why = match gives_up {
            None => Why::TurnEnded,
            Some(_) => Why::TimeOut,
        };
        assert_eq!(h.steps(&id)[0].state, StepState::NotDone(why));
        h.until_state(&id, SessionState::Idle);
        // An answer that comes too late changes nothing.
        h.process
            .show_step(&id, step(request, &asked, StepState::Waiting));
        h.turn(&id, "hello");
        assert!(!h.steps(&id)[0].waits());
        assert_eq!(h.steps(&id).len(), 1);
        drop(log);
    }
}

/// After a clear, a close or a new opening the old id is nobody's.
#[test]
fn an_id_ends_with_the_opening_it_was_made_for() {
    let tmp = dir();
    let script = caller(rename("t1", None));
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open_own(tmp.path());
    let old = log.own_id("fake-1").unwrap();
    h.process.clear(&id);
    h.until("Cleared", |e| {
        matches!(
            e,
            AgentEvent::Session {
                event: SessionEvent::Cleared,
                ..
            }
        )
    });
    h.until_state(&id, SessionState::Idle);
    let new = log.own_id("fake-2").unwrap();
    assert_ne!(old, new);
    // The agent's first conversation goes on with its old id.
    log.give_own("fake-2", &old);
    h.process.prompt(&id, "go".into());
    let answer = tool_told(&log, "rename_session");
    assert!(answer[0].starts_with("fault:"), "{answer:?}");
    assert!(answer[0].contains("Unknown server"), "{answer:?}");
}

/// What cannot be read is told to the agent and asks nobody.
#[test]
fn a_call_that_is_not_valid_never_reaches_the_user() {
    let tmp = dir();
    let empty = serde_json::json!({ "session": "b", "text": "  " });
    let steps = Step::own_tool("t1", "send_message", empty, None);
    let script = caller(steps);
    let log = script.clone();
    let mut h = Harness::new(script);
    h.ready();
    let id = h.open_own(tmp.path());
    h.turn(&id, "go");
    assert!(tool_told(&log, "send_message")[0].starts_with("error:"));
    assert!(h.steps(&id).is_empty());
}

/// Research R4: the agent's own question is not a second one, and only for
/// Coris's tools in a session that has them.
#[test]
fn the_agents_question_for_an_own_tool_is_answered_by_coris() {
    let tmp = dir();
    for (tool, given, asks) in [
        ("mcp__coris__archive_session", true, false),
        ("mcp__coris__archive_session", false, true),
        ("mcp__coris__other", true, true),
        ("mcp__other__archive_session", true, true),
    ] {
        let mut steps = Step::mcp_call(
            "t1",
            tool,
            serde_json::json!({}),
            ToolStatus::Completed,
            "",
            None,
        );
        steps.insert(2, Step::ask_titled("t1", tool));
        let script = caller(steps);
        let log = script.clone();
        let mut h = Harness::new(script);
        h.ready();
        let id = match given {
            true => h.open_own(tmp.path()),
            false => h.open(tmp.path()),
        };
        h.process.prompt(&id, "go".into());
        if asks {
            h.until_state(&id, SessionState::NeedsApproval);
            continue;
        }
        h.until_state(&id, SessionState::Idle);
        assert!(log.calls().contains(&"permission:AllowOnce".to_owned()));
        let asked = |e: &Entry| matches!(e, Entry::Permission(_));
        assert!(!h.entries(&id).iter().any(asked));
    }
}
