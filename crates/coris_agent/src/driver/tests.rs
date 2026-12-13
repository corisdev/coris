//! The driver against the scripted fake agent, in process (research R3).

use std::collections::HashMap;
use std::time::Duration;

use super::*;
use crate::testing::{Script, Step};
use crate::{Command, Notice, PermissionOptionKind, PlanStatus, ToolCall, ToolKind, ToolStatus};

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
    }
}

/// The events of one process, with a mirror of each session's transcript.
struct Harness {
    process: AgentProcess,
    events: UnboundedReceiver<AgentEvent>,
    seen: Vec<AgentEvent>,
    mirrors: HashMap<SessionId, Conversation>,
    states: HashMap<SessionId, SessionState>,
}

impl Harness {
    fn new(script: Script) -> Self {
        Self::with(script, fast())
    }

    fn with(script: Script, timeouts: Timeouts) -> Self {
        let (process, events) = AgentProcess::in_process_with(agent(), script, timeouts);
        Harness {
            process,
            events,
            seen: Vec::new(),
            mirrors: HashMap::new(),
            states: HashMap::new(),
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

#[test]
fn another_protocol_version_is_refused() {
    let mut script = Script::new();
    script.protocol_version = Some(2);
    let mut h = Harness::new(script);
    let event = h.until("crash", |e| {
        matches!(e, AgentEvent::Process(ProcessEvent::Crashed { .. }))
    });
    let AgentEvent::Process(ProcessEvent::Crashed { reason, .. }) = event else {
        unreachable!()
    };
    assert!(reason.contains("version 2"), "{reason}");
}

#[test]
fn a_session_opened_while_starting_fails_with_the_process() {
    let mut script = Script::new();
    script.protocol_version = Some(2);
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
        h.process.decide(&id, request.id, option.into());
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
    h.process.decide(&id, request.id, "not-an-option".into());
    h.process.decide(&other, request.id, "allow".into());
    h.process.decide(&id, RequestId(999), "allow".into());
    // No timer answers it (US3.7).
    std::thread::sleep(Duration::from_millis(400));
    while let Ok(event) = h.events.try_recv() {
        h.seen.push(event);
    }
    assert!(!script.calls().iter().any(|c| c.starts_with("permission:")));
    assert_eq!(h.states[&id], SessionState::NeedsApproval);
    h.process.decide(&id, request.id, "allow".into());
    h.until_state(&id, SessionState::Idle);
    // A decided request is not decided again.
    h.process.decide(&id, request.id, "deny".into());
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
    h.process.decide(&id, first.id, "ok".into());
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
    h.process.decide(&id, request.id, "allow".into());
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
    assert_eq!(
        usages,
        [
            SessionUsage {
                context: Some((29_000, 200_000)),
                tokens: None,
                cost: Some("$0.84".into()),
                spent: Some((84, "USD".into())),
            },
            SessionUsage {
                context: None,
                tokens: Some((184_000, 12_000)),
                cost: None,
                spent: None,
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
    assert!(contained(&root, &root.join("new/dir/file.rs")).is_ok());
    assert!(contained(&root, Path::new("relative.rs")).is_err());
    assert!(contained(&root, &root.join("../escape")).is_err());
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
