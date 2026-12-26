//! Window tests of what the pull request status draws and does (`074`).

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use coris_agent::testing::{Script, Step};
use coris_agent::{AttachmentSource, Entry, SessionId, SessionState};
use coris_settings::Scope;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use super::tests::{Stand, begin, check, open, open_script, pass, pull, pushed, with_fields};
use crate::agent_sessions::window_tests::{
    agents, entries, forget_sessions, git, open_with, send, start, state, wait_idle, wait_until,
};
use crate::files::tests::{Opened, write};
use crate::general_view::Notice;
use crate::git_panel::tests::{click, label, present, with};

pub(super) const CHIP: &str = "pr-chip";

pub(super) fn press(cx: &mut TestAppContext, o: &Opened, key: &'static str) {
    with(cx, o.window, |w, cx| w.press(key, cx));
    cx.run_until_parked();
}

pub(super) fn draft(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let composer = agents.read(cx).session(id).unwrap().composer.clone();
        composer.read(cx).value().to_string()
    })
}

/// The names and texts attached to the draft.
pub(super) fn attached(
    cx: &mut TestAppContext,
    o: &Opened,
    id: &SessionId,
) -> Vec<(String, String)> {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let session = agents.read(cx).session(id).unwrap();
        let text = |source: &AttachmentSource| match source {
            AttachmentSource::Text { content } => content.clone(),
            other => panic!("a text: {other:?}"),
        };
        let all = session.attachments.iter();
        all.map(|a| (a.name.clone(), text(&a.source))).collect()
    })
}

pub(super) fn sent(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
    let entries = entries(cx, o, id);
    let user = |e: &&Entry| matches!(e, Entry::User { .. });
    entries.iter().filter(user).count()
}

pub(super) fn merged() -> Value {
    with_fields(
        pull(vec![check("test", "passed")]),
        json!({ "state": "MERGED", "mergedAt": "2026-12-26T12:00:00Z",
            "closedAt": "2026-12-26T12:00:00Z" }),
    )
}

/// US1.1, US1.2, US1.5: each mark, in the header and in the row.
#[gpui_kit::test]
fn the_chip_says_how_it_stands(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, None);
    let row = format!("pr-chip-{}", id.0);
    assert!(!present(cx, o.window, CHIP));
    assert!(!present(cx, o.window, &row));

    let threads = json!({ "nodes": [{ "isResolved": false }] });
    let one = |state| pull(vec![check("lint", "passed"), check("test", state)]);
    let conflict = json!({ "mergeStateStatus": "DIRTY", "mergeable": "CONFLICTING" });
    for (pr, says) in [
        (one("failed"), "Pull request 128, a check failed"),
        (
            with_fields(one("failed"), conflict.clone()),
            "Pull request 128, a check failed",
        ),
        (
            with_fields(one("running"), conflict),
            "Pull request 128, conflicts with the base branch",
        ),
        (
            with_fields(one("running"), json!({ "reviewThreads": threads })),
            "Pull request 128, changes requested or open comments",
        ),
        (one("running"), "Pull request 128, checks running"),
        (one("passed"), "Pull request 128, checks passed"),
        (pull(vec![]), "Pull request 128"),
        (
            with_fields(one("passed"), json!({ "isDraft": true })),
            "Pull request 128, draft, checks passed",
        ),
        (
            with_fields(one("failed"), json!({ "state": "CLOSED" })),
            "Pull request 128, closed",
        ),
        (merged(), "Pull request 128, merged"),
    ] {
        stand.pull(Some(pr));
        pass(cx, 300);
        assert_eq!(label(cx, o.window, CHIP), says);
        assert_eq!(label(cx, o.window, &row), says);
    }
}

/// US1.3, US1.4, and the independent test of US1.
#[gpui_kit::test]
fn the_popover_lists_the_failed_check_first(cx: &mut TestAppContext) {
    let mut checks: Vec<Value> = ["lint", "build", "typos", "docs", "audit", "msrv", "fmt"]
        .map(|n| check(n, "passed"))
        .into();
    checks.push(check("test (macos)", "running"));
    checks.push(check("test (linux)", "failed"));
    let (o, _, stand) = open(cx, Some(pull(checks)));
    click(cx, o.window, CHIP);
    let says = |cx: &mut TestAppContext, id: &str| label(cx, o.window, id);
    assert_eq!(says(cx, "pr-branches"), "main into trunk");
    let title = says(cx, "pr-title");
    assert!(
        title.starts_with("Add the refund endpoint. 2 files \u{b7} +51 \u{2212}3 \u{b7} open"),
        "{title}"
    );
    assert_eq!(
        says(cx, "pr-check-test (linux)"),
        "test (linux). Failed after 3m 12s"
    );
    assert!(says(cx, "pr-check-test (macos)").contains("Running"));
    let top = |cx: &mut TestAppContext, id: &str| {
        let id = id.to_owned();
        with(cx, o.window, |w, _| w.find(id).bounds().origin.y)
    };
    assert!(top(cx, "pr-check-test (linux)") < top(cx, "pr-check-test (macos)"));
    assert!(top(cx, "pr-check-test (macos)") < top(cx, "pr-passed"));
    assert!(says(cx, "pr-passed").starts_with("7 passed. "));
    assert!(says(cx, "pr-passed").ends_with(" and 4 more"));
    assert!(!present(cx, o.window, "pr-passed-names"));
    click(cx, o.window, "pr-passed");
    assert!(says(cx, "pr-passed-names").contains("msrv"));
    assert_eq!(says(cx, "pr-review"), "No review yet");

    stand.runs();
    click(cx, o.window, "pr-check-now");
    assert_eq!(stand.runs(), ["Find", "Read"]);
    click(cx, o.window, "pr-open");
    let url = "https://github.com/o/r/pull/128";
    assert_eq!(cx.opened_url().as_deref(), Some(url));
}

#[gpui_kit::test]
fn an_address_that_is_no_web_page_is_not_offered(cx: &mut TestAppContext) {
    let pr = with_fields(pull(vec![]), json!({ "url": "file:///etc/passwd" }));
    let (o, _, _stand) = open(cx, Some(pr));
    click(cx, o.window, CHIP);
    assert!(present(cx, o.window, "pr-popover"));
    assert!(!present(cx, o.window, "pr-open"));
}

/// The popover by keys: Tab through it, Esc gives them back to the chip.
#[gpui_kit::test]
fn the_keys_go_through_the_popover_and_back_to_the_chip(cx: &mut TestAppContext) {
    let (o, id, _stand) = open(cx, Some(pull(vec![check("lint", "passed")])));
    let chip = agents(cx, &o);
    let chip = cx.update(|cx| chip.read(cx).pull_chip.clone().unwrap());
    with(cx, o.window, |w, cx| w.focus(&chip, cx));
    press(cx, &o, "enter");
    assert!(present(cx, o.window, "pr-popover"));
    // ×, then the passed checks.
    press(cx, &o, "tab");
    press(cx, &o, "tab");
    press(cx, &o, "enter");
    assert!(present(cx, o.window, "pr-passed-names"));
    press(cx, &o, "escape");
    assert!(!present(cx, o.window, "pr-popover"));
    assert!(with(cx, o.window, |w, _| chip.is_focused(w)));

    // From the sidebar, and a press beside it closes it.
    click(cx, o.window, &format!("pr-chip-{}", id.0));
    assert!(present(cx, o.window, "pr-popover"));
    click(cx, o.window, "pr-backdrop");
    assert!(!present(cx, o.window, "pr-popover"));
}

/// Enter in the popover never answers what the agent asks beside it.
#[gpui_kit::test]
fn a_press_in_the_popover_is_no_answer_to_the_agent(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::ask_command("t1", "ls")]);
    let (o, id, _stand) = open_script(cx, script, Some(pull(vec![check("lint", "passed")])));
    send(cx, &o, &id, "go");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    click(cx, o.window, CHIP);
    for key in ["tab", "tab", "enter", "1"] {
        press(cx, &o, key);
    }
    assert!(present(cx, o.window, "pr-passed-names"));
    assert_eq!(state(cx, &o, &id), SessionState::NeedsApproval);
}

/// US6.1, US6.3: once, for a branch on GitHub, and closed for good.
#[gpui_kit::test]
fn without_gh_a_hint_shows_until_it_is_closed(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, None);
    assert!(!present(cx, o.window, "github-hint"));
    stand.uninstall();
    pass(cx, 60);
    pass(cx, 300);
    let says = label(cx, o.window, "github-hint");
    assert!(says.starts_with("See checks and reviews here"), "{says}");
    click(cx, o.window, "github-hint-action");
    assert_eq!(cx.opened_url().as_deref(), Some("https://cli.github.com"));
    click(cx, o.window, "github-hint-close");
    assert!(!present(cx, o.window, "github-hint"));
    let kept = cx.update(|cx| {
        let state = &o.shell.read(cx).state;
        state.is_hint_closed(super::bars::HINT).unwrap()
    });
    assert!(kept);
}

/// US6.2, US6.3, US6.4.
#[gpui_kit::test]
fn signed_out_offline_and_switched_off(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(pull(vec![check("test", "passed")])));
    stand.fail("error connecting to api.github.com\n");
    pass(cx, 300);
    // The chip stays, and says when it was read.
    let says = label(cx, o.window, CHIP);
    assert!(says.contains("checks passed. Last read"), "{says}");
    click(cx, o.window, CHIP);
    let says = label(cx, o.window, "pr-trouble");
    assert!(says.starts_with("GitHub could not be reached"), "{says}");
    press(cx, &o, "escape");

    let login = "To get started with GitHub CLI, please run:  gh auth login\n";
    stand.fail(login);
    fs::write(stand.path("Find.exit"), "4").unwrap();
    fs::write(stand.path("Read.exit"), "4").unwrap();
    pass(cx, 600);
    click(cx, o.window, CHIP);
    let says = label(cx, o.window, "pr-trouble");
    assert_eq!(says, "gh is not signed in. Run gh auth login in a terminal");
    press(cx, &o, "escape");

    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            let key = "git.pull_request.status";
            s.settings.write(Scope::User, key, false.into()).unwrap();
        })
    });
    pass(cx, 5);
    assert!(!present(cx, o.window, CHIP));
    assert!(!present(cx, o.window, "github-hint"));
}

pub(super) fn with_log(stand: &Stand) {
    stand.answer(
        "job",
        &json!({ "steps": [{ "name": "Run tests", "conclusion": "failure",
            "started_at": "2026-12-26T10:00:00Z", "completed_at": "2026-12-26T10:00:09Z" }] })
        .to_string(),
    );
    stand.answer(
        "logs",
        "2026-12-26T09:59:59.1Z before\n2026-12-26T10:00:05.1Z left: 400\n\
         2026-12-26T10:00:05.2Z right: 422\n",
    );
}

/// The independent test of US2, and US2.2, US2.3.
#[gpui_kit::test]
fn a_failed_check_goes_into_the_message_and_nothing_is_sent(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![check("test (linux)", "failed")])));
    with_log(&stand);
    crate::agent_sessions::window_tests::focus_composer(cx, &o, &id);
    with(cx, o.window, |w, cx| w.input("Look at this", cx));
    click(cx, o.window, CHIP);
    click(cx, o.window, "pr-add-test (linux)");
    wait_until(cx, "the text", |cx| !present(cx, o.window, "pr-popover"));
    let says = "The check \u{201c}test (linux)\u{201d} of #128 failed. Find out why and fix it.";
    assert_eq!(draft(cx, &o, &id), format!("Look at this\n\n{says}"));
    let list = attached(cx, &o, &id);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, "test (linux) \u{b7} last 2 lines");
    assert!(
        list[0].1.ends_with("\n\nleft: 400\nright: 422"),
        "{}",
        list[0].1
    );
    assert_eq!(sent(cx, &o, &id), 0);

    let agents = agents(cx, &o);
    let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
    let has_keys = |cx: &mut TestAppContext| {
        with(cx, o.window, |w, cx| {
            composer.read(cx).focus_handle(cx).is_focused(w)
        })
    };
    assert!(has_keys(cx));

    // The chip shows exactly that text, and × takes it away.
    assert!(!present(cx, o.window, "attachment-text"));
    click(cx, o.window, "attachment-0");
    assert_eq!(label(cx, o.window, "attachment-text"), list[0].1);
    click(cx, o.window, "attachment-remove-0");
    assert!(attached(cx, &o, &id).is_empty());
    assert!(!present(cx, o.window, "attachment-text"));
    assert!(has_keys(cx));
    press(cx, &o, "enter");
    wait_until(cx, "the message", |cx| sent(cx, &o, &id) == 1);
}

/// US2.4, US2.5.
#[gpui_kit::test]
fn without_a_log_the_message_holds_the_link(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::WaitCancel]);
    let pr = pull(vec![check("test", "failed")]);
    let (o, id, stand) = open_script(cx, script, Some(pr));
    stand.answer("logs.err", "gh: Not Found (HTTP 404)");
    stand.answer("logs.exit", "1");
    send(cx, &o, &id, "go");
    wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
    click(cx, o.window, CHIP);
    click(cx, o.window, "pr-add-test");
    wait_until(cx, "the text", |cx| !present(cx, o.window, "pr-popover"));
    let text = draft(cx, &o, &id);
    assert!(
        text.starts_with("The check \u{201c}test\u{201d} of #128"),
        "{text}"
    );
    assert!(
        text.ends_with("https://github.com/o/r/actions/runs/1/job/7"),
        "{text}"
    );
    assert!(attached(cx, &o, &id).is_empty());
    press(cx, &o, "enter");
    let agents = agents(cx, &o);
    let queued = cx.update(|cx| {
        let info = &agents.read(cx).session(&id).unwrap().info;
        info.queue.rows().len()
    });
    assert_eq!(queued, 1);
}

fn threads() -> String {
    let thread = |id: &str, path: &str, line: Value, code: &str, author: &str, text: &str| {
        json!({ "id": id, "isResolved": false, "isOutdated": line.is_null(), "path": path,
            "line": line, "originalLine": 2, "comments": { "nodes": [{
                "author": { "login": author, "__typename": "User" }, "body": text,
                "url": "https://github.com/o/r/pull/128", "diffHunk": format!("@@ -1 +1 @@\n+{code}")
            }] } })
    };
    let note = |id: &str, author: &str, kind: &str, text: &str| json!({ "id": id, "author": { "login": author, "__typename": kind }, "body": text });
    json!({ "data": { "node": {
        "reviewThreads": { "nodes": [
            thread("T1", "orders.rs", json!(2), "let b = 2;", "ann", "Return 422 here."),
            thread("T2", "orders.rs", json!(9), "let gone = 9;", "ann", "And this?"),
            thread("T3", "x/../../outside.rs", json!(1), "x", "bob", "Could this be a const?"),
        ] },
        "reviews": { "nodes": [] },
        "comments": { "nodes": [
            note("C1", "bob", "User", "Thanks for this."),
            note("C2", "coverage", "Bot", "Coverage: 81%"),
        ] },
    } } })
    .to_string()
}

/// The independent test of US3, and US3.3, US3.6.
#[gpui_kit::test]
fn only_the_ticked_comments_go_into_the_message(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![])));
    stand.answer("Threads", &threads());
    click(cx, o.window, CHIP);
    click(cx, o.window, "pr-comments-show");
    wait_until(cx, "the comments", |cx| {
        present(cx, o.window, "pr-comment-0")
    });
    assert_eq!(label(cx, o.window, "pr-comments-title"), "3 open comments");
    assert!(label(cx, o.window, "pr-comments-warning").contains("other people\u{2019}s words"));
    assert_eq!(label(cx, o.window, "pr-comment-3"), "bob: Thanks for this.");
    assert!(!present(cx, o.window, "pr-comment-4"));
    click(cx, o.window, "pr-comments-bots");
    assert_eq!(
        label(cx, o.window, "pr-comment-4"),
        "coverage: Coverage: 81%"
    );
    assert_eq!(label(cx, o.window, "pr-comments-add"), "Add to message");

    for tick in [
        "pr-comment-1",
        "pr-comment-3",
        "pr-comment-0",
        "pr-comment-1",
    ] {
        click(cx, o.window, tick);
    }
    assert_eq!(label(cx, o.window, "pr-comments-add"), "Add 2 to message");
    click(cx, o.window, "pr-comments-add");
    assert!(!present(cx, o.window, "pr-popover"));
    let text = draft(cx, &o, &id);
    assert!(text.contains("> Comment of ann on #128 \u{b7} orders.rs:2\n>\n> Return 422 here."));
    assert!(text.contains("> Thanks for this."));
    assert!(
        !text.contains("And this?") && !text.contains("Coverage"),
        "{text}"
    );
    assert_eq!(sent(cx, &o, &id), 0);

    // The ticks went with the list.
    click(cx, o.window, CHIP);
    assert!(!present(cx, o.window, "pr-comment-0"));
    click(cx, o.window, "pr-comments-show");
    wait_until(cx, "the comments", |cx| {
        present(cx, o.window, "pr-comment-0")
    });
    assert_eq!(label(cx, o.window, "pr-comments-add"), "Add to message");
    click(cx, o.window, "pr-comments-back");
    assert!(present(cx, o.window, "pr-review"));
}

/// US3.4: a line that is there, moved, gone, and a path that leads outside.
#[gpui_kit::test]
fn the_place_of_a_comment_opens_or_says_it_is_gone(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(pull(vec![])));
    stand.answer("Threads", &threads());
    write(
        &o.proj(),
        "orders.rs",
        "// new\n// new\nlet a = 1;\nlet b = 2;\n",
    );
    fs::write(o.proj().parent().unwrap().join("outside.rs"), "x\n").unwrap();
    let show = |cx: &mut TestAppContext| {
        click(cx, o.window, CHIP);
        click(cx, o.window, "pr-comments-show");
        wait_until(cx, "the comments", |cx| {
            present(cx, o.window, "pr-comment-0")
        });
    };
    show(cx);
    click(cx, o.window, "pr-place-1");
    assert_eq!(
        label(cx, o.window, "pr-place-gone"),
        "This line is no longer there"
    );
    click(cx, o.window, "pr-place-2");
    assert_eq!(
        label(cx, o.window, "pr-place-gone"),
        "This file is no longer there"
    );
    click(cx, o.window, "pr-place-0");
    let front = crate::terminal_commands::tests::in_front(cx, &o);
    assert_eq!(front, Some(("orders.rs".into(), 3, 0)));
}

pub(super) fn notices(cx: &mut TestAppContext, o: &Opened) -> Rc<RefCell<Vec<Notice>>> {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let log = sent.clone();
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.general.notifier = Rc::new(move |n| log.borrow_mut().push(n));
        })
    });
    sent
}

/// The independent test of US4, and US4.1, US4.2.
#[gpui_kit::test]
fn the_background_is_told_once_of_a_failed_check(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![check("test", "running")])));
    let told = notices(cx, &o);
    VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    stand.pull(Some(pull(vec![check("test", "failed")])));
    pass(cx, 600);
    {
        let told = told.borrow();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].title, "A check failed");
        assert!(told[0].body.starts_with("#128 \u{b7} "), "{}", told[0].body);
        assert_eq!(told[0].session, id);
    }
    // A new commit starts anew; merged is told too, with its line.
    let next = json!({ "headRefOid": "2222222222222222222222222222222222222222" });
    stand.pull(Some(with_fields(pull(vec![check("test", "failed")]), next)));
    pass(cx, 600);
    assert_eq!(told.borrow().len(), 2);
    stand.pull(Some(merged()));
    pass(cx, 600);
    assert_eq!(told.borrow().len(), 3);
    assert_eq!(told.borrow()[2].title, "Merged into trunk");
    let lines = |cx: &mut TestAppContext| {
        let entries = entries(cx, &o, &id);
        let line = |e: &Entry| match e {
            Entry::PullRequest(line) => Some(line.text()),
            _ => None,
        };
        entries.iter().filter_map(line).collect::<Vec<_>>()
    };
    wait_until(cx, "the line", |cx| !lines(cx).is_empty());
    assert_eq!(lines(cx), ["#128 was merged into trunk"]);
    // Nothing ends by itself (US4.6).
    assert_eq!(state(cx, &o, &id), SessionState::Idle);
    assert!(present(cx, o.window, "pr-over"));
    click(cx, o.window, "pr-bar-close");
    assert!(!present(cx, o.window, "pr-over"));
    pass(cx, 600);
    assert!(!present(cx, o.window, "pr-over"));
    assert_eq!(lines(cx).len(), 1);
}

/// US4.3, and the setting.
#[gpui_kit::test]
fn what_stood_there_at_the_start_and_what_is_seen_calls_nobody(cx: &mut TestAppContext) {
    let o = open_with(cx, Script::new(), "", |proj| {
        crate::agent_sessions::window_tests::repo(proj);
        git(proj, &["remote", "add", "origin", "git@github.com:o/r.git"]);
        pushed(proj);
    });
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    let told = notices(cx, &o);
    VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    let stand = begin(cx, &o, Some(pull(vec![check("test", "failed")])));
    pass(cx, 300);
    assert!(present(cx, o.window, CHIP));
    assert!(told.borrow().is_empty());

    let next = |id: &str, state| {
        with_fields(
            pull(vec![check("test", state)]),
            json!({ "headRefOid": id }),
        )
    };
    with(cx, o.window, |w, _| w.activate_window());
    cx.run_until_parked();
    stand.pull(Some(next("22", "failed")));
    pass(cx, 300);
    assert!(told.borrow().is_empty(), "Coris is in front");
    // With the setting on Never, not in the background either.
    VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            let key = "notifications.pull_request";
            s.settings.write(Scope::User, key, "never".into()).unwrap();
        })
    });
    stand.pull(Some(next("33", "failed")));
    pass(cx, 300);
    assert!(told.borrow().is_empty());
}

pub(super) fn commit(dir: &std::path::Path, name: &str) {
    write(dir, name, "x\n");
    git(dir, &["add", "-A"]);
    let who = ["-c", "user.name=T", "-c", "user.email=t@e"];
    git(dir, &[&who[..], &["commit", "-q", "-m", name]].concat());
}

/// US4.4, US4.5, US4.6: squashed on GitHub, so git does not see it merged.
#[gpui_kit::test]
fn a_squashed_branch_is_archived_whole_and_one_with_more_is_kept(cx: &mut TestAppContext) {
    use crate::worktree_run::tests as trees;
    let place = tempfile::tempdir().unwrap();
    let place = fs::canonicalize(place.path()).unwrap();
    let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let o = open_with(cx, script, &trees::settings(&place), |proj| {
        trees::project(proj, "");
        git(proj, &["remote", "add", "origin", "git@github.com:o/r.git"]);
    });
    let id = trees::start_on_worktree(cx, &o, "work");
    wait_idle(cx, &o, &id);
    let tree = trees::worktree_of(cx, &o, &id);
    commit(&tree, "done.txt");
    let agents = agents(cx, &o);
    let branch = cx.update(|cx| {
        let info = &agents.read(cx).session(&id).unwrap().info;
        info.workdir.branch().unwrap().to_owned()
    });
    let remote = format!("refs/remotes/origin/{branch}");
    git(&tree, &["update-ref", &remote, "HEAD"]);
    let head = coris_git::github::place(&tree).unwrap().tip;
    let pr = with_fields(
        merged(),
        json!({ "headRefOid": head, "headRefName": branch }),
    );
    let _stand = begin(cx, &o, Some(pr));
    assert_eq!(label(cx, o.window, "pr-over"), "#128 was merged into trunk");
    assert!(!present(cx, o.window, "pr-left-over"));

    // A commit that GitHub did not get.
    commit(&tree, "more.txt");
    pass(cx, 30);
    assert_eq!(label(cx, o.window, "pr-left-over"), "1 commit is only here");
    click(cx, o.window, "pr-archive");
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-archive-not-merged")
    });
    assert!(!present(cx, o.window, "dialog-archive-branch"));
    press(cx, &o, "escape");
    click(cx, o.window, "pr-left-show");
    assert!(cx.update(|cx| o.shell.read(cx).center == crate::CenterTab::Graph));

    git(&tree, &["reset", "-q", "--hard", "HEAD~1"]);
    let shell = o.shell.clone();
    let of = id.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.select_session(&of, w, cx))
    });
    pass(cx, 30);
    assert!(!present(cx, o.window, "pr-left-over"));
    assert!(tree.exists(), "nothing is removed by itself");
    click(cx, o.window, "pr-archive");
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-archive-merged")
    });
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "done", |cx| {
        cx.update(|cx| agents.read(cx).session(&id).unwrap().info.done)
    });
    assert!(!tree.exists());
    let repo = git2_branches(&o);
    assert!(!repo.contains(&branch), "{repo:?}");
}

fn git2_branches(o: &Opened) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .current_dir(o.proj())
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines().map(str::to_owned).collect()
}

/// What was told is saved with the session.
#[gpui_kit::test]
fn a_restart_does_not_tell_again(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![check("test", "passed")])));
    stand.pull(Some(merged()));
    pass(cx, 300);
    let count = |cx: &mut TestAppContext| {
        let entries = entries(cx, &o, &id);
        let line = |e: &&Entry| matches!(e, Entry::PullRequest(_));
        entries.iter().filter(line).count()
    };
    wait_until(cx, "the line", |cx| count(cx) == 1);
    forget_sessions(cx, &o);
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    pass(cx, 300);
    assert_eq!(count(cx), 1);
}
