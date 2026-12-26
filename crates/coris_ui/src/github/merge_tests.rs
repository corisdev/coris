//! Window tests of "Merge when ready" and "Merge Now" (`074` US7): with the
//! stand-in for `gh`, so nothing is ever merged.

use std::fs;

use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionId, SessionState};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::tests::{Stand, begin, check, open, pass, pull, with_fields};
use super::view_tests::{CHIP, commit, draft, merged, notices, press};
use crate::agent_sessions::window_tests::{
    agents, entries, git, open_second_with, open_with, repo, send, start, state, wait_idle,
    wait_until,
};
use crate::files::tests::{Opened, write};
use crate::git_panel::tests::{click, label, present, with};

const SWITCH: &str = "pr-merge-switch";

/// A check the base branch asks for.
pub(super) fn required(name: &str, state: &str) -> Value {
    with_fields(check(name, state), json!({ "isRequired": true }))
}

/// GitHub waits for two checks.
fn waiting() -> Value {
    pull(vec![
        required("test (linux)", "running"),
        required("test (macos)", "running"),
    ])
}

pub(super) fn turned_on(pr: Value) -> Value {
    let on = json!({ "mergeMethod": "SQUASH", "enabledBy": { "login": "me" } });
    with_fields(pr, json!({ "autoMergeRequest": on }))
}

fn ready(checks: Vec<Value>) -> Value {
    with_fields(pull(checks), json!({ "mergeStateStatus": "CLEAN" }))
}

/// GitHub takes every change.
pub(super) fn accept(stand: &Stand) {
    for (name, field) in [
        ("TurnOn", "enablePullRequestAutoMerge"),
        ("TurnOff", "disablePullRequestAutoMerge"),
        ("Merge", "mergePullRequest"),
        ("Queue", "enqueuePullRequest"),
    ] {
        let said = json!({ "data": { field: { "clientMutationId": null } } });
        stand.answer(name, &said.to_string());
    }
}

fn says(cx: &mut TestAppContext, o: &Opened, id: &str) -> String {
    label(cx, o.window, id)
}

/// Longer than the dialog ignores a press.
fn a_moment(cx: &mut TestAppContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
}

/// A dialog is there; one that closes is drawn for a moment.
fn dialog(cx: &mut TestAppContext, o: &Opened) -> bool {
    a_moment(cx);
    present(cx, o.window, "dialog-confirm")
}

/// The independent test of US7, by keyboard.
#[gpui_kit::test]
fn it_is_turned_on_in_the_dialog_and_shows_what_github_reports(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    click(cx, o.window, CHIP);
    let off = "Merge when ready. Off \u{b7} GitHub merges it once checks and review pass";
    assert_eq!(says(cx, &o, "pr-merge"), off);
    click(cx, o.window, SWITCH);
    assert!(says(cx, &o, "merge-what").contains("main into trunk"));
    assert_eq!(
        says(cx, &o, "merge-waits"),
        "test (linux), test (macos) \u{b7} running"
    );
    // Cancel has the focus, so Enter closes it.
    a_moment(cx);
    press(cx, &o, "enter");
    assert!(!dialog(cx, &o));
    assert!(present(cx, o.window, "pr-popover"));
    assert!(stand.changes().is_empty());

    // Escape too, and then the popover.
    click(cx, o.window, SWITCH);
    press(cx, &o, "escape");
    assert!(!dialog(cx, &o));
    assert!(present(cx, o.window, "pr-popover"));
    assert!(stand.changes().is_empty());

    // The default of the user comes first; the arrows choose another.
    click(cx, o.window, SWITCH);
    a_moment(cx);
    press(cx, &o, "shift-tab");
    press(cx, &o, "left");
    press(cx, &o, "enter");
    assert!(dialog(cx, &o), "the focus is on the methods");
    press(cx, &o, "tab");
    press(cx, &o, "tab");
    press(cx, &o, "enter");
    assert!(!dialog(cx, &o));
    let changes = stand.changes();
    assert_eq!(changes.len(), 1);
    let (name, input) = &changes[0];
    assert_eq!(name, "TurnOn");
    assert_eq!(input["mergeMethod"], "SQUASH");
    assert_eq!(input["expectedHeadOid"], "1".repeat(40));
    // GitHub does not report it yet.
    assert_eq!(says(cx, &o, "pr-merge"), off);
    stand.pull(Some(turned_on(waiting())));
    pass(cx, 40);
    assert_eq!(
        says(cx, &o, "pr-merge"),
        "Merge when ready. On \u{b7} squash \u{b7} waits for 2 checks"
    );
    assert!(says(cx, &o, "pr-merge-on").ends_with("waits for 2 checks"));
    assert!(stand.changes().is_empty());

    // Off without a question (US7.9).
    click(cx, o.window, SWITCH);
    assert!(!dialog(cx, &o));
    let changes = stand.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, "TurnOff");
}

/// A press that comes with the dialog decides nothing.
#[gpui_kit::test]
fn the_first_half_second_decides_nothing(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    click(cx, o.window, CHIP);
    click(cx, o.window, SWITCH);
    click(cx, o.window, "dialog-confirm");
    assert!(dialog(cx, &o));
    assert!(stand.changes().is_empty());
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    assert_eq!(stand.changes().len(), 1);
}

/// US7.4, FR-017: ready by the time of the press, it asks again.
#[gpui_kit::test]
fn merge_when_ready_never_merges_at_once(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    click(cx, o.window, CHIP);
    click(cx, o.window, SWITCH);
    stand.pull(Some(ready(vec![required("test", "passed")])));
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    assert!(stand.changes().is_empty());
    assert!(says(cx, &o, "merge-changed").contains("has changed"));
    assert_eq!(
        says(cx, &o, "merge-why"),
        "Checks passed, so GitHub does not wait. This cannot be undone here."
    );
    // The focus is on Cancel again.
    a_moment(cx);
    press(cx, &o, "enter");
    assert!(!dialog(cx, &o));
    assert!(stand.changes().is_empty());

    // The row has a button instead now, and that one merges.
    assert!(says(cx, &o, "pr-merge").contains("Ready"));
    assert!(!present(cx, o.window, SWITCH));
    click(cx, o.window, "pr-merge-now");
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    let changes = stand.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, "Merge");
    assert_eq!(changes[0].1["expectedHeadOid"], "1".repeat(40));
}

/// FR-018, US7.7: only the commit that was shown, and what is not waited
/// for is named.
#[gpui_kit::test]
fn merge_now_merges_only_the_shown_commit(cx: &mut TestAppContext) {
    let now = || ready(vec![check("test (linux)", "failed")]);
    let (o, _, stand) = open(cx, Some(now()));
    accept(&stand);
    click(cx, o.window, CHIP);
    click(cx, o.window, "pr-merge-now");
    assert_eq!(
        says(cx, &o, "merge-not-waited-0"),
        "test (linux) failed. GitHub does not require it for trunk, so it will not wait or stop."
    );
    stand.pull(Some(with_fields(
        now(),
        json!({ "headRefOid": "2".repeat(40) }),
    )));
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    assert!(stand.changes().is_empty());
    assert!(present(cx, o.window, "merge-changed"));
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    let changes = stand.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].1["expectedHeadOid"], "2".repeat(40));
    stand.pull(Some(merged()));
    pass(cx, 310);
    assert!(!present(cx, o.window, "pr-merge"));
}

/// US7.3: one method is a line, a queue chooses by itself.
#[gpui_kit::test]
fn one_method_is_a_line_and_a_queue_chooses(cx: &mut TestAppContext) {
    let mut one = waiting();
    one["repository"]["mergeCommitAllowed"] = json!(false);
    one["repository"]["rebaseMergeAllowed"] = json!(false);
    let (o, _, stand) = open(cx, Some(one));
    accept(&stand);
    click(cx, o.window, CHIP);
    click(cx, o.window, SWITCH);
    assert_eq!(says(cx, &o, "merge-method"), "Method: Squash");
    press(cx, &o, "escape");

    let queue = json!({ "isMergeQueueEnabled": true });
    stand.pull(Some(with_fields(ready(vec![]), queue.clone())));
    pass(cx, 40);
    click(cx, o.window, "pr-merge-now");
    assert!(says(cx, &o, "merge-method").contains("adds it to the merge queue"));
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    let changes = stand.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, "Queue");
    assert!(changes[0].1["mergeMethod"].is_null());
    let queued = json!({ "isMergeQueueEnabled": true, "isInMergeQueue": true });
    stand.pull(Some(with_fields(waiting(), queued)));
    pass(cx, 310);
    assert_eq!(
        says(cx, &o, "pr-merge"),
        "Merge when ready. In the merge queue of trunk"
    );
}

/// The read for the press fails: nothing is sent, and the dialog says so.
#[gpui_kit::test]
fn without_a_fresh_read_nothing_is_sent(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    click(cx, o.window, CHIP);
    click(cx, o.window, SWITCH);
    stand.fail("error connecting to api.github.com\n");
    a_moment(cx);
    click(cx, o.window, "dialog-confirm");
    assert_eq!(
        says(cx, &o, "merge-trouble"),
        "GitHub could not be reached. Nothing was changed."
    );
    assert!(stand.changes().is_empty());
}

/// US7.5, FR-019: refused, and an answer that was lost.
#[gpui_kit::test]
fn a_refusal_says_why_and_a_lost_answer_is_not_sent_again(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    click(cx, o.window, CHIP);
    let turn_on = |cx: &mut TestAppContext, with: &str| {
        click(cx, o.window, with);
        a_moment(cx);
        click(cx, o.window, "dialog-confirm");
    };
    let refused = json!({ "data": { "enablePullRequestAutoMerge": null },
        "errors": [{ "type": "UNPROCESSABLE", "message": "Pull request is in clean status" }] });
    stand.answer("TurnOn", &refused.to_string());
    stand.answer("TurnOn.err", "gh: Pull request is in clean status\n");
    stand.answer("TurnOn.exit", "1");
    turn_on(cx, SWITCH);
    let why = says(cx, &o, "pr-merge-refused");
    assert!(why.starts_with("Could not turn it on. "), "{why}");
    assert!(why.contains("Pull request is in clean status"), "{why}");
    assert_eq!(stand.changes().len(), 1);

    // No answer comes, and nothing can be read: it is not known.
    fs::remove_file(stand.path("TurnOn")).unwrap();
    stand.answer("TurnOn.err", "gh: HTTP 502\n");
    click(cx, o.window, "pr-merge-again");
    a_moment(cx);
    stand.answer(
        "TurnOn.then",
        "rm \"$here/Read\"; echo 1 >\"$here/Read.exit\"; echo 'error connecting to x' >\"$here/Read.err\"",
    );
    click(cx, o.window, "dialog-confirm");
    assert_eq!(stand.changes().len(), 1);
    assert_eq!(
        says(cx, &o, "pr-merge"),
        "Merge when ready. Turning on\u{2026}"
    );
    // It was done all the same.
    stand.work_again();
    stand.pull(Some(turned_on(waiting())));
    pass(cx, 70);
    assert!(says(cx, &o, "pr-merge").contains("On \u{b7} squash"));
    assert!(!present(cx, o.window, "pr-merge-refused"));
    assert!(stand.changes().is_empty(), "it is not sent again");
}

/// US7.11: dimmed, reached with Tab, and it says why.
#[gpui_kit::test]
fn where_it_is_not_possible_the_row_says_why(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    click(cx, o.window, CHIP);
    let with_repo = |key: &str, value: Value| {
        let mut pr = waiting();
        pr["repository"][key] = value;
        pr
    };
    for (pr, why, help) in [
        (
            with_repo("autoMergeAllowed", json!(false)),
            "Auto-merge is off in this repository",
            Some("https://github.com/o/r/settings"),
        ),
        (
            with_repo("viewerPermission", json!("READ")),
            "You can\u{2019}t merge in this repository",
            None,
        ),
        (
            with_fields(waiting(), json!({ "isDraft": true })),
            "This is a draft",
            Some("https://github.com/o/r/pull/128"),
        ),
        (
            with_fields(waiting(), json!({ "mergeStateStatus": "UNKNOWN" })),
            "GitHub is still working out",
            None,
        ),
    ] {
        stand.pull(Some(pr));
        pass(cx, 70);
        let row = says(cx, &o, "pr-merge");
        assert!(row.contains(why), "{row}");
        click(cx, o.window, SWITCH);
        assert!(!dialog(cx, &o), "{why}");
        assert_eq!(present(cx, o.window, "pr-merge-help"), help.is_some());
        if let Some(url) = help {
            click(cx, o.window, "pr-merge-help");
            assert_eq!(cx.opened_url().as_deref(), Some(url));
        }
    }
    // Tab goes from "Show" over the first switch to the dimmed one.
    let chip = agents(cx, &o);
    let chip = cx.update(|cx| chip.read(cx).pull_chip.clone().unwrap());
    press(cx, &o, "escape");
    with(cx, o.window, |w, cx| w.focus(&chip, cx));
    press(cx, &o, "enter");
    for _ in 0..4 {
        press(cx, &o, "tab");
    }
    press(cx, &o, "space");
    assert!(!dialog(cx, &o));

    stand.fail("error connecting to api.github.com\n");
    pass(cx, 70);
    assert!(says(cx, &o, "pr-merge").contains("Offline. Last read"));
    assert!(stand.changes().is_empty());
}

/// Card 10, US7.8: it stays on, and the line says what holds it.
#[gpui_kit::test]
fn what_holds_the_merge_can_be_worked_on(cx: &mut TestAppContext) {
    let pr = turned_on(pull(vec![required("test (linux)", "failed")]));
    let (o, id, stand) = open(cx, Some(pr));
    accept(&stand);
    click(cx, o.window, CHIP);
    assert_eq!(
        says(cx, &o, "pr-hold-0"),
        "On \u{b7} test (linux) failed. Stays on. Merges once the check passes"
    );
    click(cx, o.window, "pr-hold-0-help");
    wait_until(cx, "the text", |cx| !present(cx, o.window, "pr-popover"));
    assert!(draft(cx, &o, &id).contains("test (linux)"));

    let changes = json!({ "reviewDecision": "CHANGES_REQUESTED" });
    stand.pull(Some(with_fields(turned_on(waiting()), changes)));
    pass(cx, 310);
    click(cx, o.window, CHIP);
    let i = (0..3)
        .find(|i| present(cx, o.window, &format!("pr-hold-{i}")))
        .unwrap();
    let row = says(cx, &o, &format!("pr-hold-{i}"));
    assert!(row.contains("changes requested"), "{row}");
    assert!(stand.changes().is_empty());
}

/// US7.10: by a person, by GitHub, and what the session shows then.
#[gpui_kit::test]
fn turned_off_by_github_needs_the_user(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(turned_on(waiting())));
    accept(&stand);
    let told = notices(cx, &o);
    VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    let off =
        |event: Value| with_fields(waiting(), json!({ "timelineItems": { "nodes": [event] } }));
    let github = json!({ "createdAt": "2026-12-26T11:00:00Z",
        "reasonCode": "push_from_non_writer", "reason": "Head branch was pushed to" });
    stand.pull(Some(off(github)));
    pass(cx, 600);
    assert_eq!(told.borrow().len(), 1);
    assert_eq!(told.borrow()[0].title, "Merge when ready went off");
    assert!(says(cx, &o, "pr-turned-off").contains("Head branch was pushed to"));
    let pill = says(cx, &o, "sessions-needs-you");
    assert!(pill.contains("its pull request"), "{pill}");
    assert!(stand.changes().is_empty(), "it is not turned on again");
    with(cx, o.window, |w, _| w.activate_window());

    // "Turn on…" asks as the switch does. Looking at it ends "needs you".
    click(cx, o.window, "pr-turned-off-on");
    assert!(dialog(cx, &o));
    press(cx, &o, "escape");
    click(cx, o.window, CHIP);
    assert!(!present(cx, o.window, "sessions-needs-you"));
    assert!(says(cx, &o, "pr-merge-went-off").starts_with("GitHub turned it off"));
    press(cx, &o, "escape");
    click(cx, o.window, "pr-turned-off-close");
    assert!(!present(cx, o.window, "pr-turned-off"));

    // By a person: the row names them, and nobody is called.
    stand.pull(Some(turned_on(waiting())));
    pass(cx, 70);
    let ann = json!({ "createdAt": "2026-12-26T12:00:00Z",
        "reasonCode": "manually_disabled", "disabler": { "login": "ann" } });
    stand.pull(Some(off(ann)));
    pass(cx, 70);
    assert_eq!(told.borrow().len(), 1);
    assert!(!present(cx, o.window, "pr-turned-off"));
    click(cx, o.window, CHIP);
    assert_eq!(
        says(cx, &o, "pr-merge-went-off"),
        "Turned off. By ann on GitHub"
    );
}

/// US7.12: GitHub merged it, also while Coris was closed.
#[gpui_kit::test]
fn a_merge_by_github_is_a_line_in_the_chat_after_a_start_too(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(turned_on(waiting())));
    crate::agent_sessions::window_tests::forget_sessions(cx, &o);
    stand.pull(Some(merged()));
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    pass(cx, 310);
    let entries = entries(cx, &o, &id);
    let lines: Vec<String> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::PullRequest(line) => Some(line.text()),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["GitHub merged #128 into trunk"]);
}

/// "One dialog for a pull request, in one window."
#[gpui_kit::test]
fn two_windows_ask_once(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(waiting()));
    accept(&stand);
    let other = open_second_with(cx, &o, Script::new());
    repo(&other.proj());
    let url = ["remote", "add", "origin", "git@github.com:o/r.git"];
    git(&other.proj(), &url);
    super::tests::pushed(&other.proj());
    let id = start(cx, &other, "");
    wait_idle(cx, &other, &id);
    pass(cx, 70);
    click(cx, o.window, CHIP);
    click(cx, o.window, SWITCH);
    assert!(dialog(cx, &o));
    click(cx, other.window, CHIP);
    click(cx, other.window, SWITCH);
    assert!(!dialog(cx, &other));
    assert!(dialog(cx, &o));
    press(cx, &o, "escape");
    click(cx, other.window, SWITCH);
    assert!(dialog(cx, &other));
}

/// US7.8, R14: it asks, then the conflicts stay for the merge editor.
#[gpui_kit::test]
fn the_merge_editor_opens_after_a_question(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("wait", vec![Step::WaitCancel]);
    let o = open_with(cx, script, "", |proj| {
        repo(proj);
        write(proj, "a.txt", "one\n");
        commit(proj, "base.txt");
        // The base goes on beside the branch, and both change a line.
        let away = proj.parent().unwrap().join("remote.git");
        let away = away.to_str().unwrap();
        git(proj, &["init", "-q", "--bare", away]);
        git(proj, &["switch", "-q", "-c", "trunk"]);
        write(proj, "a.txt", "theirs\n");
        commit(proj, "theirs.txt");
        git(proj, &["push", "-q", away, "trunk"]);
        git(proj, &["switch", "-q", "main"]);
        write(proj, "a.txt", "ours\n");
        commit(proj, "ours.txt");
        git(proj, &["remote", "add", "origin", "git@github.com:o/r.git"]);
        // What answers for GitHub is the folder beside it.
        let ssh = format!("git upload-pack '{away}' #");
        git(proj, &["config", "core.sshCommand", &ssh]);
        super::tests::pushed(proj);
    });
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    let conflict = json!({ "mergeStateStatus": "DIRTY", "mergeable": "CONFLICTING" });
    let stand = begin(cx, &o, Some(with_fields(turned_on(pull(vec![])), conflict)));
    accept(&stand);
    click(cx, o.window, CHIP);
    let row = says(cx, &o, "pr-hold-0");
    assert!(row.starts_with("On \u{b7} conflicts with trunk"), "{row}");

    // Not while the agent works.
    send(cx, &o, &id, "wait");
    wait_until(cx, "the turn", |cx| {
        state(cx, &o, &id) == SessionState::Running
    });
    assert!(!present(cx, o.window, "pr-hold-0-help"));
    let list = agents(cx, &o);
    cx.update(|cx| list.read(cx).cancel(&id));
    wait_idle(cx, &o, &id);

    click(cx, o.window, "pr-hold-0-help");
    assert!(dialog(cx, &o));
    let clean = |o: &Opened| {
        !fs::read_to_string(o.proj().join("a.txt"))
            .unwrap()
            .contains("<<<")
    };
    a_moment(cx);
    press(cx, &o, "enter");
    assert!(!dialog(cx, &o));
    assert!(clean(&o), "Cancel merges nothing");
    click(cx, o.window, CHIP);
    click(cx, o.window, "pr-hold-0-help");
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the merge editor", |cx| {
        cx.update(|cx| !o.shell.read(cx).merge_tabs(cx).is_empty())
    });
    assert!(!clean(&o));
    assert!(stand.changes().is_empty());
}

/// The archive dialog says that GitHub goes on (US7, edge cases).
#[gpui_kit::test]
fn the_archive_dialog_says_that_it_stays_on(cx: &mut TestAppContext) {
    use crate::worktree_run::tests as trees;
    let place = tempfile::tempdir().unwrap();
    let place = fs::canonicalize(place.path()).unwrap();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let o = open_with(cx, script, &trees::settings(&place), |proj| {
        trees::project(proj, "");
        git(proj, &["remote", "add", "origin", "git@github.com:o/r.git"]);
    });
    let id: SessionId = trees::start_on_worktree(cx, &o, "work");
    wait_idle(cx, &o, &id);
    let tree = trees::worktree_of(cx, &o, &id);
    let branch = coris_git::github::place(&tree).map(|p| p.branch);
    assert!(branch.is_none(), "it was never pushed");
    let list = agents(cx, &o);
    let branch = cx.update(|cx| {
        let info = &list.read(cx).session(&id).unwrap().info;
        info.workdir.branch().unwrap().to_owned()
    });
    git(
        &tree,
        &[
            "update-ref",
            &format!("refs/remotes/origin/{branch}"),
            "HEAD",
        ],
    );
    let pr = with_fields(turned_on(waiting()), json!({ "headRefName": branch }));
    let _stand = begin(cx, &o, Some(pr));
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.archive_session(&id, w, cx))
    });
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-archive-awaited")
    });
    assert_eq!(
        says(cx, &o, "dialog-archive-awaited"),
        "Merge when ready stays on: GitHub merges #128 without this session."
    );
}
