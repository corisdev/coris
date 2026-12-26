//! Window tests of "Fix failing checks" (`074` US5) and of both switches
//! together (US8).

use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionId, SessionState};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::merge_tests::{accept, required, turned_on};
use super::tests::{Stand, check, open, open_script, pass, pull, with_fields};
use super::view_tests::{CHIP, draft, merged, notices, press, sent};
use crate::agent_sessions::window_tests::{
    agents, entries, focus_composer, forget_sessions, send, start, state, wait_idle, wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};

const SWITCH: &str = "pr-fixing-switch";
const OFF: &str = "Fix failing checks. Off for every new pull request. Each try uses your plan";

/// "test" failed for the commit `head`, and its log says `error`.
fn failed(stand: &Stand, head: &str, error: &str) -> Value {
    stand.answer(
        "job",
        &json!({ "steps": [{ "name": "Run tests", "conclusion": "failure",
            "started_at": "2026-12-26T10:00:00Z", "completed_at": "2026-12-26T10:00:09Z" }] })
        .to_string(),
    );
    let log = format!("2026-12-26T10:00:05.1Z {error}\n");
    stand.answer("logs", &log);
    at(
        pull(vec![required("test", "failed"), check("lint", "passed")]),
        head,
    )
}

fn at(pr: Value, head: &str) -> Value {
    with_fields(pr, json!({ "headRefOid": head.repeat(40) }))
}

fn row(cx: &mut TestAppContext, o: &Opened) -> String {
    if !present(cx, o.window, "pr-popover") {
        click(cx, o.window, CHIP);
    }
    label(cx, o.window, "pr-fixing")
}

fn lines(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
    let entries = entries(cx, o, id);
    let line = |e: &Entry| match e {
        Entry::PullRequest(line) => Some(line.text()),
        _ => None,
    };
    entries.iter().filter_map(line).collect()
}

/// Time goes by until its message is there, and its turn has ended.
fn tried(cx: &mut TestAppContext, o: &Opened, id: &SessionId, n: usize) {
    for _ in 0..70 {
        if sent(cx, o, id) < n {
            pass(cx, 5);
        }
    }
    wait_until(cx, "the try", |cx| {
        sent(cx, o, id) == n && state(cx, o, id) == SessionState::Idle
    });
}

fn a_moment(cx: &mut TestAppContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
}

/// The independent test of US5: three messages, no fourth.
#[gpui_kit::test]
fn it_tries_three_times_and_then_needs_the_user(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![required("test", "running")])));
    let told = notices(cx, &o);
    assert_eq!(row(cx, &o), OFF);
    click(cx, o.window, SWITCH);
    assert_eq!(
        row(cx, &o),
        "Fix failing checks. On for #128 \u{b7} 0 of 3 tries used"
    );
    press(cx, &o, "escape");
    VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    for (i, (head, error)) in [("2", "left: a"), ("3", "left: b"), ("4", "left: c")]
        .into_iter()
        .enumerate()
    {
        // One still runs: it waits for all of them.
        let mut pr = failed(&stand, head, error);
        stand.pull(Some(with_fields(
            pr.clone(),
            json!({ "statusCheckRollup": { "contexts": { "nodes": [
                required("test", "failed"), check("slow", "running")] } } }),
        )));
        pass(cx, 310);
        assert_eq!(sent(cx, &o, &id), i);
        pr = failed(&stand, head, error);
        stand.pull(Some(pr));
        tried(cx, &o, &id, i + 1);
        if i == 0 {
            assert_eq!(
                label(cx, o.window, "sent-by-fixing-0"),
                "Sent by Fix failing checks \u{b7} 1 of 3"
            );
        }
        // The agent pushed something, and its checks fail too.
        stand.pull(Some(failed(&stand, "9", "left: d")));
    }
    let first = entries(cx, &o, &id)
        .into_iter()
        .find_map(|e| match e {
            Entry::User { message, .. } => Some(message),
            _ => None,
        })
        .unwrap();
    assert!(first.text.ends_with("Commit the fix and push it to main."));
    assert_eq!(first.attachments.len(), 1);

    pass(cx, 620);
    assert_eq!(sent(cx, &o, &id), 3);
    let ended = "Fix failing checks went off for #128: a check still fails after 3 tries";
    wait_until(cx, "the line", |cx| {
        lines(cx, &o, &id).last().is_some_and(|l| l == ended)
    });
    // One notification about it, and not one for each failed check. That a
    // turn ended is told as for any other.
    {
        let told = told.borrow();
        let titles = told.iter().map(|n| n.title.as_str());
        let of_pull: Vec<_> = titles.filter(|t| !t.contains("finished a turn")).collect();
        assert_eq!(of_pull, ["Fix failing checks went off"]);
    }
    assert!(label(cx, o.window, "sessions-needs-you").contains("its pull request"));
    assert_eq!(row(cx, &o), OFF);
    assert!(!present(cx, o.window, "sessions-needs-you"));
    pass(cx, 620);
    assert_eq!(sent(cx, &o, &id), 3);
}

/// US5.3: a draft and a request hold it, and it is dropped when the checks
/// have changed meanwhile.
#[gpui_kit::test]
fn it_waits_for_the_user_and_the_agent(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("ask", vec![Step::ask_command("t1", "ls")])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let running = pull(vec![required("test", "running")]);
    let (o, id, stand) = open_script(cx, script, Some(running));
    row(cx, &o);
    click(cx, o.window, SWITCH);
    press(cx, &o, "escape");
    focus_composer(cx, &o, &id);
    with(cx, o.window, |w, cx| w.input("wait", cx));
    stand.pull(Some(failed(&stand, "2", "left: a")));
    pass(cx, 310);
    assert_eq!(sent(cx, &o, &id), 0);
    assert_eq!(draft(cx, &o, &id), "wait");
    // The failed check was run again and passed: there is nothing to send.
    stand.pull(Some(at(pull(vec![required("test", "passed")]), "2")));
    pass(cx, 310);
    for _ in 0.."wait".len() {
        press(cx, &o, "backspace");
    }
    pass(cx, 10);
    assert_eq!(sent(cx, &o, &id), 0);

    send(cx, &o, &id, "ask");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    stand.pull(Some(failed(&stand, "3", "left: a")));
    pass(cx, 310);
    assert_eq!(sent(cx, &o, &id), 1);
    let list = agents(cx, &o);
    cx.update(|cx| list.read(cx).cancel(&id));
    wait_idle(cx, &o, &id);
    pass(cx, 10);
    tried(cx, &o, &id, 2);
}

/// US5.4: the agent ended its turn, and nothing was pushed.
#[gpui_kit::test]
fn a_try_without_a_commit_ends_it(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, None);
    stand.pull(Some(failed(&stand, "2", "left: a")));
    pass(cx, 310);
    row(cx, &o);
    click(cx, o.window, SWITCH);
    press(cx, &o, "escape");
    tried(cx, &o, &id, 1);
    pass(cx, 30);
    let ended = "Fix failing checks went off for #128: the agent pushed no new commit";
    wait_until(cx, "the line", |cx| lines(cx, &o, &id) == [ended]);
    assert!(present(cx, o.window, "sessions-needs-you"));
}

/// US5.5, US5.8: the mode asks for the push, and the user stops the turn.
#[gpui_kit::test]
fn a_stopped_try_ends_it(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::ask_command("t1", "git push")]);
    let (o, id, stand) = open_script(cx, script, None);
    stand.pull(Some(failed(&stand, "2", "left: a")));
    pass(cx, 310);
    row(cx, &o);
    click(cx, o.window, SWITCH);
    press(cx, &o, "escape");
    pass(cx, 5);
    // It allows nothing: the push asks.
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    let list = agents(cx, &o);
    cx.update(|cx| list.read(cx).cancel(&id));
    wait_idle(cx, &o, &id);
    pass(cx, 10);
    let ended = "Fix failing checks went off for #128: you stopped it";
    wait_until(cx, "the line", |cx| lines(cx, &o, &id) == [ended]);
    assert!(!present(cx, o.window, "sessions-needs-you"));
    assert_eq!(row(cx, &o), OFF);
}

/// US5.6, US5.7, US7.13, and one session of a branch.
#[gpui_kit::test]
fn it_is_for_one_session_and_ends_with_the_pull_request(cx: &mut TestAppContext) {
    let running = || pull(vec![required("test", "running")]);
    let (o, id, stand) = open(cx, Some(running()));
    row(cx, &o);
    click(cx, o.window, SWITCH);
    press(cx, &o, "escape");
    let other = start(cx, &o, "");
    wait_idle(cx, &o, &other);
    pass(cx, 5);
    assert_eq!(
        row(cx, &o),
        "Fix failing checks. On in another session of this branch"
    );
    click(cx, o.window, SWITCH);
    let has = |cx: &mut TestAppContext, id: &SessionId| {
        let list = agents(cx, &o);
        cx.update(|cx| list.read(cx).session(id).unwrap().fixing.is_some())
    };
    assert!(!has(cx, &other));
    press(cx, &o, "escape");

    // Closed, then opened again: off.
    let closed = json!({ "state": "CLOSED", "closedAt": "2026-12-26T12:00:00Z" });
    stand.pull(Some(with_fields(running(), closed)));
    pass(cx, 40);
    assert!(!has(cx, &id));
    stand.pull(Some(running()));
    pass(cx, 310);
    assert_eq!(row(cx, &o), OFF);

    // After a start too.
    click(cx, o.window, SWITCH);
    assert!(has(cx, &other));
    press(cx, &o, "escape");
    forget_sessions(cx, &o);
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    stand.pull(Some(failed(&stand, "2", "left: a")));
    pass(cx, 310);
    assert!(!has(cx, &id) && !has(cx, &other));
    assert_eq!(sent(cx, &o, &other), 0);
}

const BOTH: &str = "pr-both-on";

/// US8.1, US8.2: the second switch asks, whichever it is.
#[gpui_kit::test]
fn the_second_switch_asks(cx: &mut TestAppContext) {
    let waiting = || pull(vec![required("test", "running")]);
    let (o, _, stand) = open(cx, Some(turned_on(waiting())));
    accept(&stand);
    row(cx, &o);
    click(cx, o.window, SWITCH);
    let says = label(cx, o.window, "dialog-box");
    assert!(says.is_empty() || says.contains("Fix failing checks"));
    // Cancel has the focus.
    press(cx, &o, "enter");
    a_moment(cx);
    assert_eq!(row(cx, &o), OFF);
    assert!(!present(cx, o.window, BOTH));
    click(cx, o.window, SWITCH);
    click(cx, o.window, "dialog-confirm");
    a_moment(cx);
    assert!(row(cx, &o).contains("On for #128"));
    assert!(label(cx, o.window, BOTH).contains("without you looking at it"));

    // Merge when ready goes off, and the yellow line with it.
    click(cx, o.window, "pr-merge-switch");
    stand.pull(Some(waiting()));
    pass(cx, 40);
    assert!(!present(cx, o.window, BOTH));
    stand.changes();
    click(cx, o.window, "pr-merge-switch");
    assert_eq!(
        label(cx, o.window, "merge-unseen"),
        "The agent\u{2019}s fix can then be merged into trunk without you looking at it."
    );
    a_moment(cx);
    press(cx, &o, "enter");
    a_moment(cx);
    assert!(stand.changes().is_empty());
    assert!(row(cx, &o).contains("On for #128"));
    click(cx, o.window, "pr-merge-switch");
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    assert_eq!(stand.changes().len(), 1);
}

/// US8.3: failed and sent, checks, merged, in that order.
#[gpui_kit::test]
fn a_fix_that_github_merges_reads_in_order(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(turned_on(pull(vec![required("test", "running")]))));
    row(cx, &o);
    click(cx, o.window, SWITCH);
    click(cx, o.window, "dialog-confirm");
    a_moment(cx);
    press(cx, &o, "escape");
    stand.pull(Some(turned_on(failed(&stand, "2", "left: a"))));
    tried(cx, &o, &id, 1);
    stand.pull(Some(at(merged(), "3")));
    pass(cx, 40);
    wait_until(cx, "the lines", |cx| lines(cx, &o, &id).len() == 2);
    assert_eq!(
        lines(cx, &o, &id),
        [
            "Checks run again \u{b7} 1 passed",
            "GitHub merged #128 into trunk"
        ]
    );
    let list = agents(cx, &o);
    let on = cx.update(|cx| list.read(cx).session(&id).unwrap().fixing.is_some());
    assert!(!on);
    assert!(!present(cx, o.window, "sessions-needs-you"));
}
