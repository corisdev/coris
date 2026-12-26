use super::*;
use crate::{OutgoingMessage, QueueKind};

fn proposal() -> Proposal {
    let part = |title: &str, agent: Option<&str>| Proposed {
        title: title.into(),
        prompt: format!("Do {title}."),
        agent: agent.map(Into::into),
    };
    Proposal {
        reason: "They do not touch the same files.".into(),
        parts: vec![
            part("Refund endpoint", None),
            part("Refund button", None),
            part("Refund docs", Some("Codex")),
        ],
    }
}

fn agent(name: Option<&str>) -> PartAgent {
    let name = name.unwrap_or("Claude Code");
    PartAgent {
        id: name.to_lowercase(),
        name: name.into(),
        cannot: None,
    }
}

fn draft() -> Draft {
    let ground = Ground {
        commit: "4e1c9a2f00".into(),
        base: "main".into(),
        uncommitted: 4,
        branches: vec!["main".into(), "agent/refund-button".into()],
    };
    Draft::new(&proposal(), ground, Mode::Ask, "agent/", agent)
}

fn info(id: &str, state: SessionState) -> SessionInfo {
    SessionInfo {
        id: SessionId(id.into()),
        state,
        closed: false,
        ..crate::saved::tests::info()
    }
}

/// A split whose parts all have a session, "s-0" to "s-2".
fn running() -> Split {
    let mut split = draft().approved(7);
    for (i, part) in split.parts.iter_mut().enumerate() {
        part.session = Some(SessionId(format!("s-{i}")));
    }
    split
}

fn see(info: &SessionInfo) -> Option<Seen<'_>> {
    Some(Seen { info, setup: None })
}

#[test]
fn a_draft_takes_free_branches_and_counts_what_is_left() {
    let mut d = draft();
    let branches: Vec<&str> = d.parts.iter().map(|p| p.branch.as_str()).collect();
    assert_eq!(
        branches,
        [
            "agent/refund-endpoint",
            "agent/refund-button-2",
            "agent/refund-docs"
        ]
    );
    assert_eq!((d.left(), d.can_start()), (3, true));
    assert_eq!(d.changes(&proposal()), None);

    d.parts[2].agent.cannot = Some(Cannot::NotSignedIn);
    assert!(!d.can_start(), "it waits for another agent");
    assert_eq!(
        d.parts[2].agent.problem().unwrap(),
        "Codex is not signed in. Choose another agent or remove this part."
    );
    d.parts[2].removed = true;
    assert_eq!((d.left(), d.can_start()), (2, true));
    d.parts[0].prompt = "  ".into();
    assert!(!d.can_start(), "an empty prompt");
    for part in &mut d.parts {
        part.removed = true;
    }
    assert_eq!((d.left(), d.can_start()), (0, false));
}

#[test]
fn two_parts_of_one_title_get_two_branches() {
    let mut p = proposal();
    p.parts[1].title = p.parts[0].title.clone();
    let d = Draft::new(&p, Ground::default(), Mode::Ask, "agent/", agent);
    assert_ne!(d.parts[0].branch, d.parts[1].branch);
}

/// US1.4, FR-004: what goes out is what the card shows, and the words say
/// what the user changed.
#[test]
fn the_approved_split_holds_the_prompts_as_shown() {
    let mut d = draft();
    d.parts[0].prompt.push_str(" Amounts are in cents.\n");
    d.parts[1].agent = agent(Some("Codex"));
    d.parts[2].removed = true;
    assert_eq!(
        d.changes(&proposal()).unwrap(),
        "You changed the prompt of “Refund endpoint”, gave “Refund button” to Codex and removed “Refund docs”."
    );
    let split = d.approved(7);
    assert_eq!(split.parts.len(), 2);
    assert_eq!(
        split.parts[0].prompt,
        "Do Refund endpoint. Amounts are in cents."
    );
    assert_eq!(split.parts[1].agent_id, "codex");
    assert_eq!(split.phase, Phase::Running);

    let mut split = split;
    split.parts[0].session = Some(SessionId("s-0".into()));
    split.parts[1].not_started = Some("no disk".into());
    let (text, error) = split.started(d.changes(&proposal()).as_deref());
    assert!(!error);
    assert!(
        text.starts_with("Started 1 of 2 parts. The user changed the prompt of"),
        "{text}"
    );
    assert!(
        text.contains("branch agent/refund-endpoint, session s-0"),
        "{text}"
    );
    assert!(text.contains("not started: no disk"), "{text}");
    split.parts[0].session = None;
    assert!(split.started(None).1, "none runs");
}

#[test]
fn a_part_is_never_looser_than_the_settings() {
    assert_eq!(modes_under(Mode::Ask), [Mode::Ask]);
    assert_eq!(
        modes_under(Mode::AcceptEdits),
        [Mode::Ask, Mode::AcceptEdits]
    );
    assert_eq!(modes_under(Mode::Auto), Mode::ALL);
}

/// Each row of data-model.md "The state of a part".
#[test]
fn the_state_of_a_part_comes_from_its_session() {
    use SessionState as S;
    let mut split = running();
    let idle = info("s-0", S::Idle);
    assert_eq!(
        split.state(0, see(&idle)),
        PartState::Starting,
        "no turn yet"
    );
    for (state, expected) in [
        (S::Starting, PartState::Starting),
        (S::Running, PartState::Working),
        (S::NeedsApproval, PartState::NeedsUser),
        (S::Done, PartState::Stopped),
        (
            S::Failed {
                reason: "gone".into(),
            },
            PartState::Failed("gone".into()),
        ),
    ] {
        assert_eq!(split.state(0, see(&info("s-0", state))), expected);
    }
    for (ended, expected) in [
        (Ended::Done, PartState::Done),
        (Ended::Stopped, PartState::Stopped),
        (Ended::Failed("x".into()), PartState::Failed("x".into())),
    ] {
        split.parts[0].ended = Some(ended);
        assert_eq!(split.state(0, see(&idle)), expected);
        assert_eq!(
            split.state(0, see(&info("s-0", S::Running))),
            PartState::Working,
            "it works again"
        );
    }

    // A message that goes out next: it is not over, unless the queue waits.
    split.parts[0].ended = Some(Ended::Done);
    let mut queued = idle.clone();
    queued
        .queue
        .push(OutgoingMessage::text("more"), QueueKind::AfterTurn);
    assert_eq!(split.state(0, see(&queued)), PartState::Working);
    queued.queue.restored();
    assert_eq!(split.state(0, see(&queued)), PartState::Done);

    let setup = |waits| {
        Some(Seen {
            info: &idle,
            setup: Some(SetupSeen {
                step: 2,
                of: 3,
                waits,
            }),
        })
    };
    split.parts[0].ended = None;
    assert_eq!(
        split.state(0, setup(false)),
        PartState::SettingUp { step: 2, of: 3 }
    );
    assert_eq!(split.state(0, setup(true)), PartState::NeedsUser);

    // Archived or deleted.
    let mut done = idle.clone();
    done.done = true;
    assert_eq!(split.state(0, see(&done)), PartState::Stopped);
    assert_eq!(split.state(0, None), PartState::Stopped);

    split.parts[0].session = None;
    assert_eq!(split.state(0, None), PartState::Starting);
    split.parts[0].not_started = Some("no disk".into());
    assert_eq!(
        split.state(0, None),
        PartState::NotStarted("no disk".into())
    );
}

/// FR-011, FR-016, FR-017: once, when all are over, and never after a stop, a
/// restart or an early send.
#[test]
fn results_are_due_once_when_every_part_is_over() {
    use PartState as P;
    let mut split = running();
    let over = [P::Done, P::Failed("x".into()), P::Stopped];
    assert!(split.due(&over));
    for waits in [P::Working, P::NeedsUser, P::Starting] {
        let states = [P::Done, waits, P::Done];
        assert!(!split.due(&states));
        assert_eq!(split.to_send(&states), [0, 2]);
    }
    for phase in [Phase::Stopped, Phase::Closed, Phase::Sent] {
        split.phase = phase;
        assert!(!split.due(&over), "{phase:?}");
    }
    split.phase = Phase::Running;
    split.restored();
    assert_eq!(split.phase, Phase::Closed);
    assert!(!split.due(&over));
    split.phase = Phase::Sent;
    split.restored();
    assert_eq!(split.phase, Phase::Sent);
    split.parts[0].sent = true;
    assert_eq!(split.to_send(&over), [1, 2], "not a second time");
}

/// US2.6, card 7: what the user does to a part or to the results after.
#[test]
fn a_part_works_again_and_results_are_taken_back() {
    let mut split = running();
    split.parts[1].ended = Some(Ended::Done);
    split.went(&[1]);
    assert_eq!((split.phase, split.parts[1].sent), (Phase::Sent, true));
    let of = |title: &str, session: &str| Results {
        parts: vec![PartResult {
            title: title.into(),
            session: Some(SessionId(session.into())),
            ..result("")
        }],
        ..results()
    };
    split.taken_back(&of("Refund button", "s-9"));
    assert_eq!(split.phase, Phase::Sent, "of a split before");
    split.taken_back(&of("Refund button", "s-1"));
    assert_eq!((split.phase, split.parts[1].sent), (Phase::Stopped, false));

    split.went(&[1]);
    split.works_again(&SessionId("s-1".into()));
    assert!(split.parts[1].ended.is_none() && !split.parts[1].sent);
}

#[test]
fn a_split_is_open_until_its_results_went_or_its_parts_are_archived() {
    let mut split = running();
    let mut sessions: Vec<SessionInfo> = (0..3)
        .map(|i| info(&format!("s-{i}"), SessionState::Idle))
        .collect();
    let open = |split: &Split, sessions: &[SessionInfo]| {
        let all: Vec<&SessionInfo> = sessions.iter().collect();
        split.is_open(&all).then(|| split.in_the_way(&all))
    };
    assert_eq!(
        open(&split, &sessions).unwrap(),
        "the results of the split before were not sent yet."
    );
    sessions[2].state = SessionState::Running;
    assert_eq!(
        open(&split, &sessions).unwrap(),
        "“Refund docs” still works."
    );
    split.phase = Phase::Sent;
    assert_eq!(open(&split, &sessions), None);
    split.phase = Phase::Stopped;
    for s in &mut sessions {
        s.done = true;
    }
    assert_eq!(open(&split, &sessions), None);
}

#[test]
fn the_line_counts_the_parts() {
    use PartState as P;
    let mut split = running();
    assert_eq!(
        split.line(&[P::Done, P::Working, P::NeedsUser]),
        "3 parts · 1 done, 1 working, 1 needs you"
    );
    assert_eq!(
        split.counts(&[P::NeedsUser, P::Starting, P::NeedsUser]),
        [
            ("1 working".to_owned(), false),
            ("2 need you".to_owned(), true)
        ]
    );
    split.phase = Phase::Closed;
    assert_eq!(
        split.line(&[P::Done, P::Stopped, P::Stopped]),
        "3 parts · 1 done, 2 stopped when Coris closed"
    );
}

fn result(title: &str) -> PartResult {
    PartResult {
        title: title.into(),
        agent: "Codex".into(),
        session: Some(SessionId("s-0".into())),
        outcome: Outcome::Done,
        branch: "agent/refund".into(),
        size: ChangeSize {
            added: 44,
            removed: 6,
            files: 2,
            uncommitted: 1,
        },
        answer: "The button is there.".into(),
        cut: false,
    }
}

/// FR-012, FR-013: what goes to the lead, and that no user wrote it.
#[test]
fn the_results_name_what_the_lead_needs_and_nothing_else() {
    let mut nothing = result("Refund docs");
    nothing.size = ChangeSize::default();
    nothing.cut = true;
    let mut lost = result("Refund test");
    lost.outcome = Outcome::NotStarted("no disk".into());
    let results = Results {
        parts: vec![result("Refund button"), nothing, lost],
        of: 4,
        by_user: true,
        working: vec!["Refund endpoint".into()],
        shared: vec![("src/order.ts".into(), vec!["A".into(), "B".into()])],
    };
    assert_eq!(results.title(), "Results of 3 of 4 parts");
    let text = results.text();
    assert!(text.starts_with(SOURCE_PREFIX));
    for part in [
        "1. “Refund button” (Codex): done",
        "Branch agent/refund: +44 −6 in 2 files. 1 file is not committed: only in its worktree.",
        "Its last answer:\nThe button is there.",
        "Branch agent/refund: no changes.",
        "(Shortened. The whole answer is in session s-0.)",
        "3. “Refund test” (Codex): not started (no disk)",
        "src/order.ts was changed by “A” and “B”.",
        "Refund endpoint still works. Its result will not come by itself.",
    ] {
        assert!(text.contains(part), "{part}\n---\n{text}");
    }
    assert_eq!(
        still_works(&["A".into(), "B".into()]).unwrap(),
        "A and B still work. Their results will not come by themselves."
    );
}

#[test]
fn a_long_last_answer_is_cut_between_characters() {
    let reply = |text: &str| Entry::Agent {
        text: text.into(),
        message_id: None,
        at: 0,
    };
    let entries = |n: usize| vec![reply("before"), reply(&"ü".repeat(n)), reply("  ")];
    let (whole, cut) = last_answer(&entries(MAX_ANSWER));
    assert_eq!((whole.chars().count(), cut), (MAX_ANSWER, false));
    let (short, cut) = last_answer(&entries(MAX_ANSWER + 1));
    assert_eq!((short.chars().count(), cut), (MAX_ANSWER + 1, true));
    assert!(short.ends_with('…'));
    assert_eq!(last_answer(&[]), (String::new(), false));
}

#[test]
fn shared_files_are_those_of_several_parts() {
    let parts = [
        ("A".to_owned(), vec!["order.ts".into(), "a.ts".into()]),
        ("B".to_owned(), vec!["order.ts".into()]),
        ("C".to_owned(), vec!["c.ts".into()]),
    ];
    let shared = shared_files(&parts);
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].0, PathBuf::from("order.ts"));
    assert_eq!(titles(&shared[0].1), "“A” and “B”");
}

fn results() -> Results {
    Results {
        parts: vec![result("A")],
        of: 1,
        by_user: false,
        working: Vec::new(),
        shared: Vec::new(),
    }
}

/// FR-004, FR-013: the prompt goes word for word, the results are not the
/// user's words, and neither can be changed or put into a running turn.
#[test]
fn a_prompt_goes_as_approved_and_results_are_from_coris() {
    let lead = Peer {
        id: SessionId("s".into()),
        title: "Refunds".into(),
        agent: "Claude Code".into(),
    };
    let text = "1. one\n   \u{2022} two\n\n/clear";
    let prompt = OutgoingMessage {
        proposed_by: Some(Box::new(lead)),
        ..OutgoingMessage::text(text)
    };
    assert!(prompt.is_users());
    assert_eq!(crate::compose::prompt_text(&prompt), text);

    let message = OutgoingMessage::of_results(results());
    assert!(!message.is_users());
    assert_eq!(message.of_coris().as_deref(), Some("Results of 1 part"));
    assert_eq!(crate::compose::prompt_text(&message), results().text());
    let mut queue = crate::MessageQueue::default();
    let row = queue.push(message.clone(), QueueKind::AfterTurn);
    queue.set_kind(row, QueueKind::Steer);
    assert_eq!(queue.rows()[0].kind, QueueKind::AfterTurn);
    assert!(queue.edit(row, "x".into()).is_err());

    let mut c = crate::Conversation::default();
    for message in [prompt, message] {
        c.apply(crate::Update::UserPrompt(message));
        c.apply(crate::Update::Accepted);
    }
    let entries = c.entries();
    let markdown = crate::transcript::to_markdown(&info("s", SessionState::Idle), entries);
    assert!(
        markdown.contains("## Prompt by Claude Code, started by you"),
        "{markdown}"
    );
    assert!(markdown.contains("## Results of 1 part"), "{markdown}");
    let of = Peer::from(&info("s", SessionState::Idle));
    let (read, _) = crate::between::read(&of, entries, 5);
    assert!(read.contains("[Results of 1 part]"), "{read}");
}

/// FR-017: after a restart nothing goes on by itself, and a card that stood
/// is closed; what was proposed stays readable.
#[test]
fn a_split_comes_back_as_closed() {
    use crate::between::{SessionCall, SessionStep, StepState, Why};
    let mut live = info("s", SessionState::Idle);
    live.split = Some(running());
    live.part = Some(PartOf {
        lead: Peer::from(&live),
        at: 1,
        number: 2,
        of: 3,
    });
    live.mode = Some(Mode::AcceptEdits);
    let mut c = crate::Conversation::default();
    c.apply(crate::Update::Session(Box::new(SessionStep {
        id: crate::RequestId(1),
        at: 7,
        tool_call: None,
        call: SessionCall::Split(proposal()),
        with: None,
        state: StepState::Waiting,
    })));
    let saved = crate::SavedSession::from_live(&live, &c, &Default::default());
    let back = crate::SavedSession::from_json(&saved.to_json()).unwrap();
    let split = back.info.split.as_ref().unwrap();
    assert_eq!(split.phase, Phase::Closed);
    assert_eq!(split.parts, running().parts);
    assert_eq!((&back.info.part, back.info.mode), (&live.part, live.mode));
    let [Entry::Session(step)] = &back.entries[..] else {
        panic!("a step");
    };
    assert_eq!(step.state, StepState::NotDone(Why::Closed));
    assert_eq!(step.call, SessionCall::Split(proposal()));

    let copy = crate::transcript::before_clear_copy(&back, SessionId("c".into()));
    assert!(copy.info.split.is_none() && copy.info.part.is_none());
}
