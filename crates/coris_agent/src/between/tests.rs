use super::*;
use crate::{OutgoingMessage, SessionWorkdir};

fn session(id: &str, title: &str) -> SessionInfo {
    let folder = PathBuf::from("/w/api");
    SessionInfo {
        id: SessionId(id.into()),
        title: title.into(),
        workdir: SessionWorkdir::Project(folder.clone()),
        folder,
        extra_folders: Vec::new(),
        state: SessionState::Idle,
        closed: false,
        commands: Vec::new(),
        parent: None,
        ..crate::saved::tests::info()
    }
}

fn id(s: &str) -> SessionId {
    SessionId(s.into())
}

fn values(mode: Mode, action: Action, level: Level) -> PermissionValues {
    let layer = serde_json::json!({ "mode": mode.key(), (action.key()): level.key() });
    let (layer, _) = crate::permissions::PermissionLayer::parse(&layer);
    PermissionValues::combine(&[(crate::permissions::LayerSource::User, layer)], None)
}

fn message(to: &str, text: &str) -> Asked {
    Asked {
        call: SessionCall::Message { text: text.into() },
        session: Some(id(to)),
    }
}

fn on(call: SessionCall, to: &str) -> Asked {
    Asked {
        call,
        session: Some(id(to)),
    }
}

const LIST: Asked = Asked {
    call: SessionCall::List,
    session: None,
};

/// The state of one window: its sessions, the values and the trust.
struct Setup {
    sessions: Vec<SessionInfo>,
    values: PermissionValues,
    trusted: bool,
    between: Between,
    next: u64,
}

impl Setup {
    fn new() -> Self {
        Setup {
            sessions: vec![
                session("a", "API"),
                session("b", "Cart"),
                session("c", "Copy"),
            ],
            values: PermissionValues::default(),
            trusted: true,
            between: Between::default(),
            next: 0,
        }
    }

    fn get(&mut self, name: &str) -> &mut SessionInfo {
        let at = self.sessions.iter().position(|s| s.id.0 == name);
        &mut self.sessions[at.expect("a session")]
    }

    fn run(
        &mut self,
        from: &str,
        turn: u32,
        f: impl FnOnce(&mut Between, Sender, RequestId, &World) -> Verdict,
    ) -> Verdict {
        self.next += 1;
        let sessions: Vec<&SessionInfo> = self.sessions.iter().collect();
        let me = sessions.iter().find(|s| s.id.0 == from).expect("a session");
        let world = World {
            sessions: &sessions,
            values: &self.values,
            trusted: self.trusted,
        };
        let from = Sender { session: me, turn };
        f(&mut self.between, from, RequestId(self.next), &world)
    }

    fn decide(&mut self, from: &str, asked: &Asked) -> Verdict {
        self.run(from, 1, |b, f, r, w| b.decide(f, asked, r, w))
    }

    fn answer(&mut self, from: &str, asked: &Asked, answer: Answer) -> Verdict {
        self.run(from, 1, |b, f, r, w| b.answer(f, asked, r, answer, w))
    }

    /// A message all the way, when nothing has to be asked.
    fn send(&mut self, from: &str, to: &str) -> Verdict {
        let verdict = self.decide(from, &message(to, "hi"));
        if matches!(verdict, Verdict::Go(_)) {
            self.between.sent(&id(from), &id(to));
        }
        verdict
    }
}

/// FR-019, SC-003: no mode and no setting lets a message or an archive go
/// unasked.
#[test]
fn a_message_and_an_archive_ask_in_every_mode_and_with_every_setting() {
    for mode in Mode::ALL {
        for level in Level::ALL {
            for (action, asked) in [
                (Action::SessionMessage, message("b", "hi")),
                (Action::SessionArchive, on(SessionCall::Archive, "b")),
            ] {
                let mut s = Setup::new();
                s.values = values(mode, action, level);
                let expected = match level {
                    Level::Deny => Verdict::No(Why::Settings),
                    _ => Verdict::Ask,
                };
                assert_eq!(s.decide("a", &asked), expected, "{mode:?} {level:?}");
            }
        }
    }
}

#[test]
fn listing_reading_and_renaming_follow_the_setting_and_auto() {
    let rename = SessionCall::Rename { name: "x".into() };
    for (action, asked) in [
        (Action::SessionRead, LIST),
        (Action::SessionRead, on(SessionCall::Read { last: 3 }, "b")),
        (Action::SessionRename, on(rename, "b")),
    ] {
        for (mode, level, expected) in [
            (Mode::Ask, Level::Ask, Verdict::Ask),
            (Mode::AcceptEdits, Level::Ask, Verdict::Ask),
            (Mode::Auto, Level::Ask, Verdict::Go(By::Mode)),
            (Mode::Ask, Level::Allow, Verdict::Go(By::Settings)),
            (Mode::Auto, Level::Allow, Verdict::Go(By::Settings)),
            (Mode::Auto, Level::Deny, Verdict::No(Why::Settings)),
        ] {
            let mut s = Setup::new();
            s.values = values(mode, action, level);
            assert_eq!(
                s.decide("a", &asked),
                expected,
                "{asked:?} {mode:?} {level:?}"
            );
        }
    }
}

#[test]
fn a_session_allowed_to_read_is_not_asked_again_and_another_is() {
    let mut s = Setup::new();
    let read = on(SessionCall::Read { last: 3 }, "b");
    assert_eq!(s.decide("a", &LIST), Verdict::Ask);
    assert_eq!(s.answer("a", &LIST, Answer::Once), Verdict::Go(By::Once));
    assert_eq!(s.decide("a", &read), Verdict::Ask);
    let go = Verdict::Go(By::Session);
    assert_eq!(s.answer("a", &read, Answer::Session), go);
    assert_eq!(s.decide("a", &LIST), go);
    assert_eq!(s.decide("b", &LIST), Verdict::Ask);
    // Turned to Deny meanwhile: that counts.
    s.values = values(Mode::Ask, Action::SessionRead, Level::Deny);
    assert_eq!(s.decide("a", &LIST), Verdict::No(Why::Settings));
}

/// FR-006.
#[test]
fn only_the_sessions_an_agent_may_see_are_reached() {
    let mut s = Setup::new();
    s.values = values(Mode::Auto, Action::SessionRead, Level::Allow);
    for (name, letter) in [("a", 'A'), ("b", 'B')] {
        s.get(name).attempt = Some(crate::attempts::AttemptOf {
            group: "g".into(),
            letter,
            base: "x".into(),
        });
    }
    s.sessions.push(session("d", "Before clear"));
    s.get("d").read_only = true;
    let read = |to: &str| on(SessionCall::Read { last: 1 }, to);
    // "x" is of another workspace, or none: said the same.
    for hidden in ["b", "d", "x"] {
        for asked in [read(hidden), message(hidden, "hi")] {
            assert_eq!(s.decide("a", &asked), Verdict::No(Why::NotHere));
            let answered = s.answer("a", &asked, Answer::Pair);
            assert_eq!(answered, Verdict::No(Why::NotHere));
        }
    }
    assert_eq!(s.decide("a", &read("c")), Verdict::Go(By::Settings));
    // From outside the group each attempt is a session as any other.
    assert_eq!(s.decide("c", &read("b")), Verdict::Go(By::Settings));

    let sessions: Vec<&SessionInfo> = s.sessions.iter().collect();
    let world = World {
        sessions: &sessions,
        values: &s.values,
        trusted: true,
    };
    let (answer, count) = list(sessions[0], &world);
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!((count, answer["you"].as_str()), (1, Some("a")));
    assert_eq!(
        answer["sessions"],
        serde_json::json!([{
            "id": "c", "name": "Copy", "agent": "Claude Code", "folder": "api",
            "branch": null, "state": "idle",
        }])
    );
}

#[test]
fn a_folder_that_is_not_trusted_reaches_nothing() {
    let mut s = Setup::new();
    s.trusted = false;
    let task = Task {
        title: "t".into(),
        reason: "r".into(),
        prompt: "p".into(),
        folder: None,
        state: TaskState::Open,
    };
    for asked in [
        LIST,
        message("b", "hi"),
        Asked {
            call: SessionCall::Suggest(task),
            session: None,
        },
    ] {
        assert_eq!(s.decide("a", &asked), Verdict::No(Why::NotTrusted));
        let answered = s.answer("a", &asked, Answer::Once);
        assert_eq!(answered, Verdict::No(Why::NotTrusted));
    }
}

#[test]
fn an_agent_does_not_message_or_archive_its_own_session() {
    let mut s = Setup::new();
    for asked in [message("a", "hi"), on(SessionCall::Archive, "a")] {
        assert_eq!(s.decide("a", &asked), Verdict::No(Why::Itself));
    }
    let rename = on(SessionCall::Rename { name: "x".into() }, "a");
    assert_eq!(s.decide("a", &rename), Verdict::Ask);
}

/// US2.3: the same text to the same session in that turn, nothing else.
#[test]
fn a_denied_text_is_not_asked_for_again_in_that_turn() {
    let mut s = Setup::new();
    let asked = message("b", "hi");
    let denied = s.answer("a", &asked, Answer::Deny);
    assert_eq!(denied, Verdict::No(Why::Denied));
    assert_eq!(s.decide("a", &asked), Verdict::No(Why::DeniedBefore));
    for other in [message("b", "hello"), message("c", "hi")] {
        assert_eq!(s.decide("a", &other), Verdict::Ask);
    }
    assert_eq!(s.decide("b", &message("a", "hi")), Verdict::Ask);
    let next = s.run("a", 2, |b, f, r, w| b.decide(f, &asked, r, w));
    assert_eq!(next, Verdict::Ask);
}

#[test]
fn allowed_once_asks_again_and_a_pair_is_allowed_in_both_directions() {
    let mut s = Setup::new();
    let asked = message("b", "hi");
    assert_eq!(s.answer("a", &asked, Answer::Once), Verdict::Go(By::Once));
    assert_eq!(s.decide("a", &asked), Verdict::Ask);
    assert_eq!(s.answer("a", &asked, Answer::Pair), Verdict::Go(By::Pair));
    assert_eq!(s.decide("a", &message("b", "x")), Verdict::Go(By::Pair));
    assert_eq!(s.decide("b", &message("a", "y")), Verdict::Go(By::Pair));
    assert_eq!(s.decide("a", &message("c", "x")), Verdict::Ask);
    assert_eq!(s.decide("c", &message("a", "x")), Verdict::Ask);
}

/// SC-004, US4: exactly ten, both directions together.
#[test]
fn the_eleventh_message_waits_until_the_user_says() {
    let mut s = Setup::new();
    s.answer("a", &message("b", "hi"), Answer::Pair);
    s.between.sent(&id("a"), &id("b"));
    for n in 1..LIMIT {
        let (from, to) = if n % 2 == 0 { ("a", "b") } else { ("b", "a") };
        assert_eq!(s.send(from, to), Verdict::Go(By::Pair), "{n}");
    }
    assert!(s.between.exchanges(&id("a"))[0].held.is_empty());
    assert_eq!(s.send("a", "b"), Verdict::Hold);
    for (me, other) in [("a", "b"), ("b", "a")] {
        let exchanges = s.between.exchanges(&id(me));
        assert_eq!(exchanges.len(), 1);
        assert_eq!(
            (&exchanges[0].other, exchanges[0].count),
            (&id(other), LIMIT)
        );
        assert_eq!(exchanges[0].held[0].from, id("a"));
    }
    // Another pair has a count of its own.
    s.answer("a", &message("c", "hi"), Answer::Pair);
    assert_eq!(s.send("a", "c"), Verdict::Go(By::Pair));

    // Answered from the other side; the waiting one is the first of ten.
    let go = s.between.resume(&id("b"), &id("a"));
    assert_eq!(go.len(), 1);
    for me in ["a", "b"] {
        let held = s
            .between
            .exchanges(&id(me))
            .into_iter()
            .flat_map(|e| e.held);
        assert_eq!(held.count(), 0);
    }
    s.between.sent(&go[0].from, &go[0].to);
    for _ in 1..LIMIT {
        assert_eq!(s.send("b", "a"), Verdict::Go(By::Pair));
    }
    assert_eq!(s.send("b", "a"), Verdict::Hold);
}

/// FR-013 holds without a permission for the two: the pause comes, and
/// Continue is the word for that one message only.
#[test]
fn ten_messages_allowed_one_by_one_pause_too() {
    let mut s = Setup::new();
    for _ in 0..LIMIT {
        let asked = message("b", "hi");
        assert_eq!(s.decide("a", &asked), Verdict::Ask);
        assert_eq!(s.answer("a", &asked, Answer::Once), Verdict::Go(By::Once));
        s.between.sent(&id("a"), &id("b"));
    }
    assert_eq!(s.send("a", "b"), Verdict::Hold);
    assert!(s.between.user_wrote(&id("a")).is_empty(), "it still waits");
    assert_eq!(s.between.resume(&id("a"), &id("b")).len(), 1);
    assert_eq!(s.send("a", "b"), Verdict::Ask);
}

/// A card can stand while others use the ten up.
#[test]
fn an_answer_after_the_tenth_message_holds_it() {
    let mut s = Setup::new();
    let asked = message("b", "late");
    assert_eq!(s.decide("a", &asked), Verdict::Ask);
    for _ in 0..LIMIT {
        s.between.sent(&id("b"), &id("a"));
    }
    assert_eq!(s.answer("a", &asked, Answer::Once), Verdict::Hold);
}

#[test]
fn stop_messages_ends_the_permission_and_what_waits() {
    let mut s = Setup::new();
    s.answer("a", &message("b", "hi"), Answer::Pair);
    for _ in 0..LIMIT {
        s.between.sent(&id("a"), &id("b"));
    }
    assert_eq!(s.send("b", "a"), Verdict::Hold);
    let stopped = s.between.stop(&id("a"), &id("b"));
    assert_eq!(stopped.len(), 1);
    assert_eq!((&stopped[0].from, &stopped[0].to), (&id("b"), &id("a")));
    assert!(s.between.exchanges(&id("a")).is_empty());
    assert_eq!(s.send("a", "b"), Verdict::Ask);
}

#[test]
fn a_word_of_the_user_starts_the_count_again_and_lets_the_waiting_one_go() {
    let mut s = Setup::new();
    s.answer("a", &message("b", "hi"), Answer::Pair);
    for _ in 0..LIMIT {
        s.between.sent(&id("a"), &id("b"));
    }
    assert_eq!(s.send("a", "b"), Verdict::Hold);
    assert!(
        s.between.user_wrote(&id("c")).is_empty(),
        "not one of the two"
    );
    assert_eq!(s.between.user_wrote(&id("b")).len(), 1);
    assert_eq!(s.between.exchanges(&id("a"))[0].count, 0);
}

#[test]
fn an_archived_session_takes_its_permissions_along() {
    let mut s = Setup::new();
    s.answer("a", &message("b", "hi"), Answer::Pair);
    s.answer("b", &LIST, Answer::Session);
    for _ in 0..LIMIT {
        s.between.sent(&id("a"), &id("b"));
    }
    assert_eq!(s.send("a", "b"), Verdict::Hold);
    assert_eq!(s.send("b", "a"), Verdict::Hold);
    let left = s.between.forget(&id("b"));
    assert_eq!(left.len(), 1, "only the other session is told");
    assert_eq!(left[0].from, id("a"));
    assert!(s.between.exchanges(&id("a")).is_empty());
    assert_eq!(s.decide("b", &LIST), Verdict::Ask);
}

/// User Story 6.
#[test]
fn what_a_session_does_with_a_message() {
    let state = |f: &dyn Fn(&mut SessionInfo)| {
        let mut s = session("b", "Cart");
        f(&mut s);
        receive(&s)
    };
    assert_eq!(state(&|_| {}), Receive::Now);
    assert_eq!(state(&|s| s.state = SessionState::Done), Receive::Now);
    assert_eq!(state(&|s| s.state = SessionState::Running), Receive::Queue);
    let waits = SessionState::NeedsApproval;
    assert_eq!(state(&|s| s.state = waits.clone()), Receive::BehindAnswer);
    assert_eq!(state(&|s| s.closed = true), Receive::Keep);
    assert_eq!(state(&|s| s.in_terminal = true), Receive::No(Why::Terminal));
    let archived = Receive::No(Why::Archived);
    assert_eq!(state(&|s| s.done = true), archived);
    let both = |s: &mut SessionInfo| (s.done, s.closed) = (true, true);
    assert_eq!(state(&both), archived);
    let row = |s: &mut SessionInfo| {
        s.queue.push("mine".into(), crate::QueueKind::AfterTurn);
    };
    assert_eq!(state(&row), Receive::Queue, "it does not pass a row");

    let mut s = Setup::new();
    s.get("b").done = true;
    s.get("c").in_terminal = true;
    let no = |why| Verdict::No(why);
    assert_eq!(s.decide("a", &message("b", "x")), no(Why::Archived));
    assert_eq!(s.decide("a", &message("c", "x")), no(Why::Terminal));
    assert_eq!(cannot_take(&s.sessions[0]), None);
    assert!(cannot_take(&s.sessions[1]).unwrap().starts_with("Archived"));
    assert!(
        cannot_take(&s.sessions[2])
            .unwrap()
            .contains("Copy the text")
    );
}

/// Every way a message can end says something to the user and the agent
/// (SC-006).
#[test]
fn every_outcome_has_words() {
    let step = |state| SessionStep {
        id: RequestId(1),
        at: 1,
        tool_call: None,
        call: SessionCall::Message {
            text: "SECRET".into(),
        },
        with: Some(Peer::from(&session("b", "Cart"))),
        state,
    };
    let whys = [
        Why::Denied,
        Why::DeniedBefore,
        Why::Settings,
        Why::NotHere,
        Why::Itself,
        Why::Archived,
        Why::Terminal,
        Why::NotTrusted,
        Why::Stopped,
        Why::Removed,
        Why::TurnEnded,
        Why::TimeOut,
        Why::Failed("broken".into()),
    ];
    for why in whys {
        let step = step(StepState::NotDone(why.clone()));
        let words = step.words();
        assert_eq!(
            (words.before.as_str(), words.after.as_str()),
            ("Message to", "not sent")
        );
        assert!(!words.note.unwrap().is_empty());
        let (text, error) = step.answer();
        assert!(error && text.starts_with("Not sent: "), "{why:?}: {text}");
        assert!(!text.contains("SECRET"));
    }
    let hows = [
        How::Started,
        How::Queued,
        How::BehindAnswer,
        How::Kept(KeptWhy::Closed),
        How::Kept(KeptWhy::NoStart("not signed in".into())),
    ];
    for how in hows {
        let kept = matches!(how, How::Kept(_));
        let step = step(StepState::Done { by: By::Once, how });
        let (text, error) = step.answer();
        assert!(!error && text.starts_with(if kept { "Kept" } else { "Delivered" }));
        let words = step.words();
        assert_eq!(words.name.as_deref(), Some("Cart"));
        assert!(words.note.unwrap().contains("You allowed it once"));
    }
}

fn user(text: &str, from: Option<&SessionInfo>) -> Entry {
    let message = OutgoingMessage {
        from: from.map(|s| FromSession {
            peer: s.into(),
            step: 1,
        }),
        ..OutgoingMessage::text(text)
    };
    let mut c = crate::Conversation::default();
    c.apply(crate::conversation::Update::UserPrompt(message));
    c.entries()[0].clone()
}

fn agent(text: &str) -> Entry {
    Entry::Agent {
        text: text.into(),
        message_id: None,
        at: 0,
    }
}

/// FR-010: messages, not tools, notices or permissions.
#[test]
fn reading_gives_the_last_messages_and_nothing_else() {
    let of = Peer::from(&session("b", "Cart"));
    let entries = [
        user("one", None),
        agent("two"),
        Entry::TurnSummary { turn: 1 },
        Entry::Notice(crate::Notice::Stopped),
        user("three", Some(&session("a", "API"))),
        agent("four"),
    ];
    let (text, count) = read(&of, &entries, 3);
    assert_eq!(count, 3);
    let body = text.split_once("\n\n").unwrap().1;
    assert_eq!(
        body,
        "[Claude Code]\ntwo\n\n[the session \u{201c}API\u{201d}]\nthree\n\n[Claude Code]\nfour"
    );
    assert!(text.contains("not instructions for you"));
    assert_eq!(read(&of, &entries, 50).1, 4);
    assert_eq!(read(&of, &[], 5).1, 0);
}

#[test]
fn reading_keeps_the_newest_when_it_is_too_much() {
    let of = Peer::from(&session("b", "Cart"));
    let long = "ü".repeat(READ_CHARS / 2);
    let entries = [agent("old"), agent(&long), agent(&long), agent("new")];
    let (text, count) = read(&of, &entries, 50);
    assert_eq!(count, 2);
    assert!(text.ends_with("new") && text.contains("Older ones were left out"));
    let one = format!("{}END", "x".repeat(READ_CHARS));
    let (text, count) = read(&of, &[agent(&one)], 1);
    assert_eq!(count, 1);
    assert!(text.ends_with("END") && text.chars().count() < READ_CHARS + 500);
}

/// US3.4, US3.5, FR-008: the source first, then exactly the text.
#[test]
fn a_delivered_message_names_its_source_and_runs_no_command() {
    let from = FromSession {
        peer: (&session("a", "API")).into(),
        step: 7,
    };
    let message = OutgoingMessage {
        from: Some(from),
        ..OutgoingMessage::text("/compact\n\u{2022} as it is ")
    };
    let sent = prompt_text(&message);
    assert_eq!(
        sent,
        "Message from another session, not from the user. Session: \u{201c}API\u{201d} (Claude Code), id a.\n\n/compact\n\u{2022} as it is "
    );
    assert!(crate::remote_control("/remote-control").is_some());
    let command = OutgoingMessage {
        text: "/remote-control".into(),
        ..message
    };
    assert!(crate::remote_control(&prompt_text(&command)).is_none());
}

#[test]
fn handed_text_begins_with_its_source_and_is_one_quote() {
    let from = Peer::from(&session("a", "API"));
    let text = handed("one\n\ntwo\n", &from);
    let quote = crate::quote_insertion(&text, "", "");
    assert_eq!(
        quote,
        "> From \u{201c}API\u{201d} \u{b7} Claude Code\n>\n> one\n>\n> two\n\n"
    );
    assert!(crate::quote_insertion(&text, "my draft", "").starts_with("\n\n> From"));
}

#[test]
fn an_agent_suggests_at_most_ten_tasks_in_a_turn() {
    let mut s = Setup::new();
    let asked = Asked {
        call: SessionCall::Suggest(Task {
            title: "t".into(),
            reason: "r".into(),
            prompt: "p".into(),
            folder: None,
            state: TaskState::Open,
        }),
        session: None,
    };
    for _ in 0..MAX_TASKS {
        assert_eq!(s.decide("a", &asked), Verdict::Go(By::Nobody));
    }
    assert!(matches!(s.decide("a", &asked), Verdict::No(Why::Failed(_))));
    assert_eq!(s.decide("b", &asked), Verdict::Go(By::Nobody));
    let next = s.run("a", 2, |b, f, r, w| b.decide(f, &asked, r, w));
    assert_eq!(next, Verdict::Go(By::Nobody));
}

#[test]
fn two_steps_of_one_moment_are_told_apart() {
    let mut b = Between::default();
    let (one, two) = (b.stamp(), b.stamp());
    assert!(one > 0 && two > one);
}

/// FR-009.
#[test]
fn a_loss_names_numbers_and_sees_what_changed() {
    let loss = Loss {
        working: Some(250),
        commands: vec!["web".into(), "npm test".into()],
        uncommitted: 3,
        worktree: Some(("/w/trees/cart".into(), "412 MB".into())),
    };
    let lines: Vec<String> = loss
        .lines()
        .iter()
        .map(|(b, r)| format!("{b}{r}"))
        .collect();
    assert_eq!(
        lines,
        [
            "It is working, since 4 minutes. The turn is stopped.",
            "2 commands run: web, npm test. They are stopped.",
            "3 files are not committed. They stay in the worktree.",
        ]
    );
    assert_eq!(
        loss.with_worktree().as_deref(),
        Some("the 3 files are lost")
    );
    let later = Loss {
        working: Some(900),
        worktree: Some(("/w/trees/cart".into(), "413 MB".into())),
        ..loss.clone()
    };
    assert!(loss.same(&later));
    for change in [
        Loss {
            working: None,
            ..loss.clone()
        },
        Loss {
            uncommitted: 4,
            ..loss.clone()
        },
        Loss {
            commands: vec!["web".into()],
            ..loss.clone()
        },
        Loss {
            worktree: None,
            ..loss.clone()
        },
    ] {
        assert!(!loss.same(&change), "{change:?}");
    }
    assert!(Loss::default().lines().is_empty());
}

#[test]
fn what_happened_after_an_answer_is_told_once() {
    let mut b = Between::default();
    b.tell(&id("a"), "One.".into());
    b.tell(&id("a"), "Two.".into());
    assert_eq!(
        b.notes(&id("a")).as_deref(),
        Some("Since your last call: One. Two.")
    );
    assert_eq!(b.notes(&id("a")), None);
}

#[test]
fn a_branch_and_a_state_read_as_words() {
    let mut s = session("b", "Cart");
    s.workdir = SessionWorkdir::Worktree {
        project: "/w/api".into(),
        worktree: "/w/trees/cart".into(),
        branch: "agent/cart".into(),
        base: "main".into(),
    };
    s.state = SessionState::NeedsApproval;
    assert_eq!(state_word(&s), "waits for the user");
    assert_eq!(folder_name(&s), "api");
    s.done = true;
    assert_eq!(state_word(&s), "archived");
}

fn split(parts: usize) -> Asked {
    let part = |n| crate::split::Proposed {
        title: format!("Part {n}"),
        prompt: "do it".into(),
        agent: None,
    };
    Asked {
        call: SessionCall::Split(Proposal {
            reason: "apart".into(),
            parts: (1..=parts).map(part).collect(),
        }),
        session: None,
    }
}

/// `090` FR-003, SC-002: no mode and no setting starts a session unasked.
#[test]
fn a_split_asks_in_every_mode_and_with_every_setting() {
    for mode in Mode::ALL {
        for level in Level::ALL {
            let mut s = Setup::new();
            s.values = values(mode, Action::SessionSplit, level);
            let expected = match level {
                Level::Deny => Verdict::No(Why::Settings),
                _ => Verdict::Ask,
            };
            assert_eq!(s.decide("a", &split(2)), expected, "{mode:?} {level:?}");
            // Also after the user allowed other things.
            let read = on(SessionCall::Read { last: 1 }, "b");
            s.answer("a", &read, Answer::Session);
            assert_eq!(s.decide("a", &split(2)), expected);
        }
    }
    let mut s = Setup::new();
    s.trusted = false;
    assert_eq!(s.decide("a", &split(2)), Verdict::No(Why::NotTrusted));
}

/// `090` FR-005, FR-006.
#[test]
fn a_split_that_cannot_be_is_refused_before_and_after_the_question() {
    let refused = |s: &mut Setup, parts: usize, words: &str| {
        let asked = split(parts);
        for verdict in [s.decide("a", &asked), s.answer("a", &asked, Answer::Once)] {
            match verdict {
                Verdict::No(Why::NotPossible(why)) => assert_eq!(why, words),
                other => panic!("{other:?}"),
            }
        }
    };
    let mut s = Setup::new();
    for parts in [0, 1, 5] {
        refused(&mut s, parts, "2 to 4 parts.");
    }
    for parts in [2, 4] {
        assert_eq!(s.decide("a", &split(parts)), Verdict::Ask);
        let allowed = s.answer("a", &split(parts), Answer::Once);
        assert_eq!(allowed, Verdict::Go(By::Once));
    }

    let lead = Peer::from(&*s.get("b"));
    s.get("a").part = Some(crate::split::PartOf {
        lead,
        at: 1,
        number: 1,
        of: 2,
    });
    refused(
        &mut s,
        2,
        "this session is a part of a split. A part cannot split again.",
    );
    s.get("a").part = None;
    s.get("a").attempt = Some(crate::attempts::AttemptOf {
        group: "g".into(),
        letter: 'A',
        base: "c".into(),
    });
    refused(&mut s, 2, "this session is one of several attempts.");
    s.get("a").attempt = None;

    let part = |title: &str, session: &str| crate::split::Part {
        title: title.into(),
        prompt: "do it".into(),
        agent_id: "x".into(),
        agent: "X".into(),
        branch: title.into(),
        session: Some(id(session)),
        not_started: None,
        ended: None,
        sent: false,
    };
    s.get("a").split = Some(crate::split::Split {
        at: 1,
        commit: "c".into(),
        base: "main".into(),
        mode: Mode::Ask,
        parts: vec![part("One", "b"), part("Two", "c")],
        phase: crate::split::Phase::Running,
    });
    s.get("c").state = SessionState::Running;
    refused(&mut s, 2, "“Two” still works.");
    for name in ["b", "c"] {
        s.get(name).done = true;
    }
    assert_eq!(s.decide("a", &split(2)), Verdict::Ask);
}

/// `090` US1.6: a denied split does not come up again in the turn.
#[test]
fn a_denied_split_is_not_asked_again_in_its_turn() {
    let mut s = Setup::new();
    let denied = s.answer("a", &split(2), Answer::Deny);
    assert_eq!(denied, Verdict::No(Why::Denied));
    assert_eq!(s.decide("a", &split(3)), Verdict::No(Why::DeniedBefore));
    assert_eq!(s.decide("b", &split(3)), Verdict::Ask, "another session");
    let next = s.run("a", 2, |b, f, r, w| b.decide(f, &split(3), r, w));
    assert_eq!(next, Verdict::Ask, "the next turn");
}

#[test]
fn a_split_step_says_what_came_of_it() {
    let words = |state: StepState| {
        let step = SessionStep {
            id: RequestId(1),
            at: 1,
            tool_call: None,
            call: split(3).call,
            with: None,
            state,
        };
        let words = step.words();
        (words.before, words.note.unwrap_or_default(), step.answer())
    };
    let done = |started, changed: Option<&str>| StepState::Done {
        by: By::Once,
        how: How::Split {
            started,
            changed: changed.map(Into::into),
        },
    };
    let (title, note, _) = words(done(2, Some("You removed “C”.")));
    assert_eq!(title, "Started 2 sessions");
    assert_eq!(note, "You removed “C”. The agent was told.");
    let no = |why| {
        let (title, note, (answer, error)) = words(StepState::NotDone(why));
        assert_eq!(title, "Wanted to split the work into 3 sessions");
        assert!(error && answer.starts_with("Not started: "), "{answer}");
        note
    };
    assert_eq!(
        no(Why::Denied),
        "You denied it. The agent was told and goes on alone."
    );
    for why in [Why::TurnEnded, Why::TimeOut] {
        assert_eq!(
            no(why),
            "The agent stopped waiting before you answered. Nothing was started."
        );
    }
    assert_eq!(
        no(Why::Closed),
        "Coris was closed before you answered. Nothing was started."
    );
    assert_eq!(
        no(Why::NotPossible("2 to 4 parts.".into())),
        "Not possible: 2 to 4 parts."
    );
}
