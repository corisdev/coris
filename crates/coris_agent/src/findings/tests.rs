use std::path::Path;

use serde_json::json;

use super::*;
use crate::{ChangeSource, MessageQueue, QueueKind};

fn report(list: Value) -> Report {
    read(&json!({ "level": "medium", "findings": list })).unwrap()
}

fn review(list: Value) -> CodeReview {
    CodeReview::new("r".into(), 0, None, report(list))
}

fn titles(review: &CodeReview) -> Vec<&str> {
    review.findings.iter().map(|f| f.title.as_str()).collect()
}

#[test]
fn a_finding_is_read_with_all_its_fields() {
    let r = report(json!([{
        "file": "src/orders.py", "line": 9,
        "summary": "An order can be refunded more than was paid. Fix: count them.",
        "short_summary": "refund ignores\nearlier refunds",
        "failure_scenario": "twice", "severity": "important", "category": "correctness",
        "outcome": "skipped", "unheard_of": [1]
    }]));
    assert_eq!(r.level.as_deref(), Some("medium"));
    let f = &r.findings[0];
    assert_eq!((f.file.as_str(), f.line), ("src/orders.py", Some(9)));
    assert_eq!(f.title, "refund ignores earlier refunds");
    assert!(f.text.ends_with("count them."));
    assert_eq!(f.scenario.as_deref(), Some("twice"));
    assert_eq!(f.level, Some(Level::Important));
    assert_eq!(f.outcome, Some(Outcome::Skipped));
}

#[test]
fn missing_and_wrong_fields_leave_the_rest() {
    let r = report(json!([
        { "file": "a", "summary": "First one. Then more." },
        { "file": "a", "summary": "Wrong", "line": 0, "severity": "huge", "outcome": 3,
          "short_summary": 7, "failure_scenario": " " },
        { "file": "a", "summary": "Wrong", "line": -4 },
        { "file": "a", "summary": "Wrong", "line": "9" },
        { "file": "a" },
        { "summary": "No file" },
        { "file": 1, "summary": "x" },
        "text",
        null
    ]));
    assert_eq!((r.findings.len(), r.unreadable), (4, 5));
    assert_eq!(r.findings[0].title, "First one");
    for f in &r.findings {
        assert_eq!((f.line, f.level, f.outcome), (None, None, None));
        assert_eq!(f.scenario, None);
    }
}

#[test]
fn only_a_list_that_can_be_read_is_one() {
    assert_eq!(read(&json!({})), None);
    assert_eq!(read(&json!({ "findings": "none" })), None);
    assert_eq!(read(&json!({ "findings": [{ "file": "a" }, 3] })), None);
    let empty = read(&json!({ "findings": [] })).unwrap();
    assert_eq!((empty.findings.len(), empty.unreadable), (0, 0));
}

#[test]
fn long_lists_and_texts_are_cut() {
    let one = json!({ "file": "a", "summary": "é".repeat(5_000),
                      "short_summary": "é".repeat(300) });
    let r = report(json!(vec![one; 300]));
    assert_eq!((r.findings.len(), r.unreadable), (200, 100));
    assert_eq!(r.findings[0].text, format!("{}…", "é".repeat(4_000)));
    assert_eq!(r.findings[0].title, format!("{}…", "é".repeat(200)));
}

/// US1.2.
#[test]
fn the_order_is_by_level_then_the_agents() {
    let f = |title: &str, severity: &str| json!({ "file": "a", "summary": title, "severity": severity });
    let r = review(json!([
        f("none 1", ""),
        f("old", "pre_existing"),
        f("minor 1", "nit"),
        f("big 1", "important"),
        f("minor 2", "nit"),
        f("big 2", "important"),
        f("none 2", "?"),
    ]));
    let want = [
        "big 1", "big 2", "minor 1", "minor 2", "old", "none 1", "none 2",
    ];
    assert_eq!(titles(&r), want);
}

#[test]
fn the_command_is_known_and_nothing_like_it() {
    for yes in ["/code-review", " /code-review --fix", "/code-review\nhigh"] {
        assert!(review_command(yes), "{yes}");
    }
    for no in [
        "/code-reviewer",
        "run /code-review",
        "code-review",
        "/review",
    ] {
        assert!(!review_command(no), "{no}");
    }
}

const PATH: &str = "/w/a.rs";

/// Findings `One.` (important), `Two.` (minor) in one file and `Three.` in
/// another.
fn three() -> CodeReview {
    let mut r = review(json!([
        { "file": "a.rs", "summary": "One.", "severity": "important", "line": 1 },
        { "file": "a.rs", "summary": "Two.", "severity": "nit", "line": 5 },
        { "file": "b.rs", "summary": "Three.", "severity": "pre_existing" },
    ]));
    for f in &mut r.findings {
        f.path = Some(Path::new("/w").join(&f.file));
    }
    r.turn = 1;
    r
}

fn edit(store: &mut ReviewStore, turn: u32, path: &str) {
    let (a, b) = ("one\ntwo\n", "one\nTWO\nthree\n");
    store.record(
        turn,
        Path::new(path),
        Some(a),
        Some(b),
        ChangeSource::Snapshot,
    );
}

const CHANGED: State = State::Changed {
    added: 2,
    removed: 1,
};
const OPEN: State = State::Open(None);

/// Each row of the table of states, and their order.
#[test]
fn a_state_follows_the_first_rule_that_holds() {
    let r = three();
    let refs: Vec<FindingRef> = r.findings.iter().map(|f| r.reference(f)).collect();
    let mut kept = Findings::default();
    let mut store = ReviewStore::default();
    let of = |kept: &Findings, waiting: &[FindingRef], store: &ReviewStore, live| {
        states(&r, kept, waiting, store, live)
    };
    assert_eq!(of(&kept, &[], &store, None), [OPEN, OPEN, OPEN]);

    kept.begin(2, 20, refs[..2].to_vec());
    let fixing = [State::Fixing, State::Fixing, OPEN];
    assert_eq!(of(&kept, &[], &store, Some(2)), fixing);
    // An edit during the turn does not end it.
    edit(&mut store, 2, PATH);
    assert_eq!(of(&kept, &[], &store, Some(2)), fixing);
    kept.end(2, vec![PATH.into()], "Done.".into());
    assert_eq!(of(&kept, &[], &store, None), [CHANGED, CHANGED, OPEN]);

    // Sent again: queued, then fixing, then without any edit.
    assert_eq!(of(&kept, &refs[..1], &store, None)[0], State::Queued);
    kept.begin(3, 30, refs[..1].to_vec());
    assert_eq!(of(&kept, &[], &store, Some(3))[0], State::Fixing);
    kept.end(3, Vec::new(), "I could not.".into());
    let could_not = State::CouldNotFix("I could not.".into());
    assert_eq!(of(&kept, &[], &store, None)[0], could_not);
    // The same turn edited another file, then this one behind Coris's back.
    edit(&mut store, 3, "/w/other.rs");
    assert_eq!(of(&kept, &[], &store, None)[0], State::NoEdit);
    kept.end(3, vec![PATH.into()], String::new());
    assert_eq!(of(&kept, &[], &store, None)[0], State::FileChanged);

    // Dismissed comes before all; undone, the state is there again.
    kept.dismiss(&refs[..1]);
    assert_eq!(of(&kept, &refs, &store, Some(3))[0], State::Dismissed);
    assert_eq!(kept.undo_dismiss(None).as_ref(), Some(&refs[0]));
    assert_eq!(kept.undo_dismiss(None), None);
    assert_eq!(of(&kept, &[], &store, None)[0], State::FileChanged);
}

/// US3.5.
#[test]
fn a_rejected_fix_opens_the_finding_and_undo_brings_it_back() {
    let r = three();
    let mut kept = Findings::default();
    let mut store = ReviewStore::default();
    kept.begin(2, 20, vec![r.reference(&r.findings[0])]);
    edit(&mut store, 2, PATH);
    kept.end(2, Vec::new(), String::new());
    let now = |store: &ReviewStore| states(&r, &kept, &[], store, None).remove(0);
    let path = Path::new(PATH);
    let after = Some("one\nTWO\nthree\n");
    store.reject(2, path, None, after).unwrap();
    assert_eq!(now(&store), State::Open(Some(OpenWhy::FixRejected)));
    store.undo(2, path, 0, Some("one\ntwo\n")).unwrap();
    assert_eq!(now(&store), CHANGED);
    store.keep(2, path, None);
    assert_eq!(now(&store), CHANGED);
}

/// What the agent says it did counts only as far as Coris saw it.
#[test]
fn the_agents_own_outcome_gives_a_state() {
    let mut r = three();
    r.findings[0].outcome = Some(Outcome::Fixed);
    r.findings[1].outcome = Some(Outcome::Skipped);
    r.findings[2].outcome = Some(Outcome::NoChangeNeeded);
    let mut store = ReviewStore::default();
    let kept = Findings::default();
    let open = |why| State::Open(Some(why));
    let rest = [open(OpenWhy::Skipped), open(OpenWhy::NoChangeNeeded)];
    let now = states(&r, &kept, &[], &store, None);
    assert_eq!((&now[0], &now[1..]), (&State::NoEdit, &rest[..]));
    edit(&mut store, 1, PATH);
    assert_eq!(states(&r, &kept, &[], &store, None)[0], CHANGED);
    let turn = |n: usize| kept.turn_of(&r, &r.findings[n]);
    assert_eq!((turn(0), turn(1)), (Some(1), None));
}

/// A fork numbers its turns from one again: the states from before it stay
/// as they were, whatever its own turns do.
#[test]
fn a_fork_keeps_the_states_and_not_the_turns() {
    let r = three();
    let refs: Vec<FindingRef> = r.findings.iter().map(|f| r.reference(f)).collect();
    let mut kept = Findings::default();
    let mut store = ReviewStore::default();
    kept.begin(2, 20, refs[..1].to_vec());
    edit(&mut store, 2, PATH);
    kept.end(2, Vec::new(), String::new());
    kept.dismiss(&refs[2..]);
    let now = states(&r, &kept, &refs[1..2], &store, None);
    assert_eq!(now, [CHANGED, State::Queued, State::Dismissed]);

    let mut fork = kept.settle([(&r, now)].into_iter());
    let store = ReviewStore::default();
    let settled = [CHANGED, OPEN, State::Dismissed];
    assert_eq!(states(&r, &fork, &[], &store, Some(2)), settled);
    assert_eq!((fork.last_turn(), fork.is_empty()), (0, false));
    // Asked again in the fork, its own turn counts.
    fork.begin(1, 10, refs[..1].to_vec());
    assert_eq!(states(&r, &fork, &[], &store, Some(1))[0], State::Fixing);
    fork.undo_dismiss(None);
    assert_eq!(states(&r, &fork, &[], &store, Some(1))[2], OPEN);
}

/// `064`: a turn that was cut away fixed nothing, until Undo.
#[test]
fn a_turn_that_was_cut_does_not_count() {
    let r = three();
    let one = vec![r.reference(&r.findings[0])];
    let mut kept = Findings::default();
    let mut store = ReviewStore::default();
    kept.begin(2, 20, one.clone());
    kept.end(2, Vec::new(), "I could not.".into());
    kept.begin(3, 30, one.clone());
    edit(&mut store, 3, PATH);
    let asked = |at| Entry::User {
        message: OutgoingMessage::text("Fix it"),
        state: crate::SendState::Sent,
        at,
        message_id: None,
        fork_cursor: None,
        rewind_cursor: None,
        checkpoint: None,
        steered: false,
        remote: false,
    };
    let restore = |dropped| Restore {
        at: 40,
        to: None,
        dropped,
        code: None,
        code_restored: false,
        agent_session: None,
        undo: true,
    };
    let now = |kept: &Findings, restores: &[Restore]| {
        let left = kept.without_cut(restores.iter());
        states(&r, &left, &[], &store, None).remove(0)
    };
    assert_eq!(now(&kept, &[]), CHANGED);
    // Only the code was restored: the conversation is whole.
    assert_eq!(now(&kept, &[restore(vec![])]), CHANGED);
    let could_not = State::CouldNotFix("I could not.".into());
    assert_eq!(now(&kept, &[restore(vec![asked(29)])]), could_not);
    assert_eq!(now(&kept, &[restore(vec![asked(19)])]), OPEN);
    // Asked again after the cut.
    kept.begin(4, 50, one);
    assert_eq!(
        now(&kept, &[restore(vec![asked(19)])]),
        State::CouldNotFix(String::new())
    );
}

/// US2.2: a queued message that is edited keeps its findings; removed, they
/// are open again. A run that never ended, as Coris was closed, is over.
#[test]
fn queued_and_unfinished_messages() {
    let r = three();
    let chosen = &r.findings[0];
    let now = place(chosen, Some(""));
    let mut queue = MessageQueue::default();
    let id = queue.push(message(&[(&r, chosen, now)]), QueueKind::AfterTurn);
    queue.edit(id, "Fix it well".into()).unwrap();
    let store = ReviewStore::default();
    let mut kept = Findings::default();
    let state = |queue: &MessageQueue, kept: &Findings| {
        states(&r, kept, &queue.findings(), &store, None).remove(0)
    };
    assert_eq!(state(&queue, &kept), State::Queued);
    queue.remove(id);
    assert_eq!(state(&queue, &kept), OPEN);
    kept.begin(2, 20, vec![r.reference(chosen)]);
    assert_eq!(state(&queue, &kept), State::CouldNotFix(String::new()));
    // The message did not go out after all.
    kept.unsent(2, &[r.reference(chosen)]);
    assert_eq!((state(&queue, &kept), kept.last_turn()), (OPEN, 0));
    // A reference to a card that is gone means nothing.
    kept.dismiss(&[FindingRef {
        review: "gone".into(),
        finding: 0,
    }]);
    assert_eq!(states(&r, &kept, &[], &store, None)[1], OPEN);
}

#[test]
fn the_counts_are_per_level_then_per_state() {
    let r = three();
    let open = [OPEN, OPEN, OPEN];
    assert_eq!(
        summary(&r, &open),
        "3 findings · 1 important, 1 minor, 1 older"
    );
    let mixed = [CHANGED, State::Dismissed, OPEN];
    assert_eq!(
        summary(&r, &mixed),
        "3 findings · 1 open, 1 changed, 1 dismissed"
    );
    let all = [State::CouldNotFix("x".into()), State::Queued, State::Fixing];
    assert_eq!(
        summary(&r, &all),
        "3 findings · 1 queued, 1 fixing, 1 could not fix"
    );
    let one = review(json!([{ "file": "a", "summary": "x" }]));
    assert_eq!(summary(&one, &[OPEN]), "1 finding");
    assert_eq!(rows(&mixed), [0, 2, 1]);
}

#[test]
fn at_least_six_rows_and_every_important_one_show() {
    let many = |important: usize, rest: usize| {
        let f = |severity: &str| json!({ "file": "a", "summary": "x", "severity": severity });
        let mut list = vec![f("important"); important];
        list.extend(vec![f("nit"); rest]);
        review(json!(list))
    };
    let shown = |r: &CodeReview| first_rows(r, &vec![OPEN; r.findings.len()]);
    assert_eq!(shown(&many(2, 28)), 6);
    assert_eq!(shown(&many(9, 5)), 9);
    assert_eq!(shown(&many(1, 2)), 3);
    assert_eq!(shown(&many(0, 0)), 0);
}

#[test]
fn a_walk_leaves_out_what_is_dismissed_or_in_no_diff() {
    let r = three();
    assert_eq!(walk(&r, &[OPEN, OPEN, OPEN], |_| true), [0, 1, 2]);
    assert_eq!(
        walk(&r, &[OPEN, State::Dismissed, CHANGED], |_| true),
        [0, 2]
    );
    assert_eq!(walk(&r, &[OPEN, OPEN, OPEN], |id| id == 1), [1]);
}

/// SC-003, and the text of contracts/wire.md.
#[test]
fn a_message_holds_the_chosen_findings_and_no_other() {
    let mut r = three();
    r.findings[0].scenario = Some("Twice.".into());
    let at = |place, changed| Now { place, changed };
    let one = message(&[(&r, &r.findings[0], at(Place::Same, false))]);
    assert_eq!(
        one.text,
        "Fix this finding of the code review.\n\na.rs:1 — One\n\nOne.\n\nWhen it goes wrong: Twice."
    );
    let chosen = ToFix {
        finding: r.reference(&r.findings[0]),
        path: Some(PATH.into()),
    };
    assert_eq!(one.findings, [chosen]);
    let two = message(&[
        (&r, &r.findings[1], at(Place::Moved { line: 8 }, true)),
        (&r, &r.findings[2], at(Place::NoLine, false)),
    ]);
    assert_eq!(
        two.text,
        "Fix these 2 findings of the code review.\n\n1. a.rs:8 — Two\n\nTwo.\n\n\
         The code has changed since the review.\n\n2. b.rs — Three\n\nThree."
    );
    assert_eq!(two.findings.len(), 2);
    let unclear = message(&[(&r, &r.findings[1], at(Place::Unclear, true))]);
    assert!(unclear.text.contains("a.rs (was line 5) — Two"));
}

/// Line `line` of `then` followed to `now`.
fn follow(then: &str, line: u32, now: &str) -> Place {
    let mut finding = Finding {
        path: Some(PATH.into()),
        line: Some(line),
        ..Finding::default()
    };
    locate(&mut finding, then);
    place(&finding, Some(now)).place
}

fn numbered(lines: std::ops::RangeInclusive<u32>) -> String {
    lines.map(|n| format!("line {n}\n")).collect()
}

/// SC-005: each row of the table of places.
#[test]
fn a_line_is_followed_only_for_certain() {
    let then = numbered(1..=30);
    assert_eq!(follow(&then, 12, &then), Place::Same);
    // A change elsewhere below, then five lines put above.
    let below = then.replace("line 25", "other");
    assert_eq!(follow(&then, 12, &below), Place::Same);
    let above = format!("{}{then}", "new\n".repeat(5));
    assert_eq!(follow(&then, 12, &above), Place::Moved { line: 17 });
    assert_eq!(follow(&then, 1, &above), Place::Moved { line: 6 });
    assert_eq!(follow(&then, 30, &above), Place::Moved { line: 35 });
    assert_eq!(
        follow(&then, 12, &then.replace("line 12\n", "")),
        Place::LineGone
    );
    // The line is there, its neighbour is not.
    let around = above.replace("line 11\n", "x\n");
    assert_eq!(follow(&then, 12, &around), Place::Unclear);
    // The block is there twice, and at neither place it had.
    let twice = format!("{above}{then}");
    assert_eq!(follow(&then, 12, &twice), Place::Unclear);
    // A copy elsewhere does not matter while the line is where it was.
    let copy = format!("{then}{then}");
    assert_eq!(follow(&then, 12, &copy), Place::Same);
}

#[test]
fn a_block_grows_until_it_is_the_only_one() {
    let same = "a\nb\nc\nd\ne\nf\ng\n";
    let then = format!("top\n{same}middle\n{same}end\n");
    // Line 5 is `d` of the first block: three lines around do not do.
    let above = format!("new\n{then}");
    assert_eq!(follow(&then, 5, &above), Place::Moved { line: 6 });
    // Never the only one: followed while nothing changed, not after.
    let then = "x\n".repeat(100);
    assert_eq!(follow(&then, 50, &then), Place::Same);
    assert_eq!(follow(&then, 50, &format!("new\n{then}")), Place::Unclear);
    // A line the file never had.
    assert_eq!(follow("a\n", 9, "a\nb\n"), Place::Unclear);
}

#[test]
fn line_ends_do_not_count_and_files_go() {
    let then = numbered(1..=9);
    let crlf = then.replace('\n', "\r\n");
    let mut finding = Finding {
        path: Some(PATH.into()),
        line: Some(4),
        ..Finding::default()
    };
    locate(&mut finding, &then);
    let same = Now {
        place: Place::Same,
        changed: false,
    };
    assert_eq!(place(&finding, Some(&crlf)), same);
    assert_eq!(
        follow(&crlf, 4, &format!("new\n{then}")),
        Place::Moved { line: 5 }
    );
    assert_eq!(place(&finding, None).place, Place::FileGone);
    finding.line = None;
    assert_eq!(place(&finding, Some("")).place, Place::NoLine);
    // The agent named something that is not in the session's folders.
    finding.path = None;
    assert!(!place(&finding, None).changed);
}
