//! Messages between sessions in the window (`089`).

use std::rc::Rc;
use std::time::Duration;

use coris_agent::between::{KeptWhy, SessionCall, StepState, TaskState};
use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionId, SessionState};
use gpui_kit::TestAppContext;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

use super::Starter;
use super::window_tests::{
    agents, entries, focus_composer, index_of, open_with, pick, repo, selected, send, send_draft,
    state, trust_blocks, type_task, wait_idle, wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};
use crate::menus::tests::dispatch;

/// The sender's agent and the other session's: each has its own script.
pub(super) const TWO: &str = r#""agents": {
    "fake": { "name": "Fake", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } },
    "other": { "name": "Other", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } }"#;

struct Two {
    o: Opened,
    /// Where its worktrees go.
    _trees: tempfile::TempDir,
    /// Runs "Fake", whose script calls Coris's tools.
    a: SessionId,
    /// Runs "Other".
    b: SessionId,
    script: Script,
    other: Script,
}

pub(super) fn start_as(
    cx: &mut TestAppContext,
    o: &Opened,
    agent: &str,
    place: &str,
    task: &str,
) -> SessionId {
    click(cx, o.window, "new-session");
    pick(cx, o, "draft-agent", &format!("draft-agent-{agent}"));
    pick(cx, o, "draft-where", &format!("draft-where-{place}"));
    type_task(cx, o.window, task);
    send_draft(cx, o);
    wait_until(cx, "the draft to become a session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    selected(cx, o)
}

/// "Orders" of the other agent, then "Refunds" of the agent whose script
/// `steps` gives for the id of "Orders". "Refunds" is on screen.
fn two(
    cx: &mut TestAppContext,
    other: Script,
    place: &str,
    setup: impl FnOnce(&std::path::Path),
    steps: impl FnOnce(Script, &str) -> Script,
) -> Two {
    let trees = tempfile::tempdir().unwrap();
    let place_of = std::fs::canonicalize(trees.path()).unwrap();
    let place_of = json!({ "worktree_location": place_of });
    let settings = format!("{TWO}, \"sessions\": {place_of}");
    let o = open_with(cx, other.clone(), &settings, setup);
    trust_blocks(cx, &o, true);
    // A draft warms the first agent up: "Fake" comes once its script knows
    // the other session.
    let agents = agents(cx, &o);
    let both = cx.update(|cx| o.shell.read(cx).settings.agents());
    let mut one = both.clone();
    one.remove("fake");
    cx.update(|cx| agents.update(cx, |a, _| a.set_user_agents(one)));
    let b = start_as(cx, &o, "other", place, "Orders");
    wait_idle(cx, &o, &b);
    let mut script = Script::new().on_prompt("Refunds", vec![Step::say("m", &["Refunds done."])]);
    script.mcp_acp = true;
    let script = steps(script, &b.0);
    let (mine, theirs) = (script.clone(), other.clone());
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.set_user_agents(both);
            a.starter = Starter::Fake(Rc::new(move |def| match def.id.as_str() {
                "fake" => mine.clone(),
                _ => theirs.clone(),
            }))
        })
    });
    let a = start_as(cx, &o, "fake", "folder", "Refunds");
    wait_idle(cx, &o, &a);
    Two {
        o,
        _trees: trees,
        a,
        b,
        script,
        other,
    }
}

fn orders() -> Script {
    Script::new().on_prompt("*", vec![Step::say("m", &["Orders done."])])
}

fn call(tool: &str, arguments: Value) -> Vec<Step> {
    Step::own_tool(&format!("call-{tool}"), tool, arguments, None)
}

fn message(id: &str, to: &str, text: &str) -> Vec<Step> {
    let arguments = json!({ "session": to, "text": text });
    Step::own_tool(id, "send_message", arguments, None)
}

pub(super) fn told(script: &Script) -> Vec<String> {
    let calls = script.calls();
    calls
        .iter()
        .filter_map(|c| c.strip_prefix("told:").map(str::to_owned))
        .collect()
}

/// The messages of other sessions `id` got.
fn got(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
    entries(cx, o, id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::User { message, .. } if message.from.is_some() => Some(message.text),
            _ => None,
        })
        .collect()
}

fn text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let composer = agents.read(cx).session(id).unwrap().composer.clone();
        composer.read(cx).value().to_string()
    })
}

pub(super) fn step_ix(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
    index_of(cx, o, id, |e| matches!(e, Entry::Session(_)))
}

pub(super) fn step_state(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> StepState {
    let all = entries(cx, o, id);
    let step = all.iter().rev().find_map(|e| match e {
        Entry::Session(step) => Some(step.state.clone()),
        _ => None,
    });
    step.expect("a step")
}

pub(super) fn waits(cx: &mut TestAppContext, o: &Opened, what: &str) {
    wait_until(cx, what, |cx| present(cx, o.window, what));
}

/// After this Enter counts on a card that came up.
pub(super) fn a_moment(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
}

pub(super) fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    let key = key.to_owned();
    with(cx, o.window, |w, cx| w.press(&key, cx));
    cx.run_until_parked();
}

pub(super) fn show(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
    click(cx, o.window, &format!("session-{}", id.0));
}

pub(super) fn turns(script: &Script) -> usize {
    let calls = script.calls();
    calls
        .iter()
        .filter(|c| c.starts_with("session/prompt:"))
        .count()
}

/// US1: the text stands in the other message box behind its draft, with the
/// source; nothing goes out.
#[gpui_kit::test]
fn an_answer_goes_into_the_box_of_another_session_and_is_not_sent(cx: &mut TestAppContext) {
    let t = two(cx, orders(), "folder", |_| {}, |s, _| s);
    let o = &t.o;
    show(cx, o, &t.b);
    focus_composer(cx, o, &t.b);
    type_task(cx, o.window, "My draft");
    show(cx, o, &t.a);
    let before = turns(&t.other);
    let ix = index_of(cx, o, &t.a, |e| matches!(e, Entry::Agent { .. }));
    click(cx, o.window, &format!("send-message-{ix}"));
    assert!(present(cx, o.window, "send-picker"));
    let row = label(cx, o.window, "send-row-0");
    assert!(row.starts_with("Orders, "), "{row}");
    assert!(!present(cx, o.window, "send-row-1"), "not to itself");
    click(cx, o.window, "send-row-0");
    assert!(!present(cx, o.window, "send-picker"));
    let box_text = text(cx, o, &t.b);
    assert!(box_text.starts_with("My draft"), "{box_text}");
    assert!(box_text.contains("Refunds done."), "{box_text}");
    assert!(box_text.contains("Refunds\u{201d}"), "{box_text}");
    assert_eq!(turns(&t.other), before, "nothing is sent");
    assert_eq!(selected(cx, o), t.a, "this session stays on screen");
    let draft = format!("session-handed-{}", t.b.0);
    assert!(present(cx, o.window, &draft));

    // Sent with its source; "Draft" goes.
    show(cx, o, &t.b);
    focus_composer(cx, o, &t.b);
    press(cx, o, "enter");
    wait_idle(cx, o, &t.b);
    assert_eq!(turns(&t.other), before + 1);
    assert!(!present(cx, o.window, &draft));
}

/// US1.2, US1.5: the keys do it all, the session's menu takes the last
/// answer, and "New session" opens a draft.
#[gpui_kit::test]
fn the_picker_takes_the_keys_and_opens_a_draft(cx: &mut TestAppContext) {
    let t = two(cx, orders(), "folder", |_| {}, |s, _| s);
    let o = &t.o;
    click(cx, o.window, "session-more");
    click(cx, o.window, "session-menu-send");
    press(cx, o, "escape");
    assert!(!present(cx, o.window, "send-picker"));
    assert!(text(cx, o, &t.b).is_empty());

    click(cx, o.window, "session-more");
    click(cx, o.window, "session-menu-send");
    type_task(cx, o.window, "zzz");
    assert!(present(cx, o.window, "send-none"));
    press(cx, o, "escape");
    click(cx, o.window, "session-more");
    click(cx, o.window, "session-menu-send");
    type_task(cx, o.window, "ord");
    press(cx, o, "enter");
    assert!(text(cx, o, &t.b).contains("Refunds done."));

    click(cx, o.window, "session-more");
    click(cx, o.window, "session-menu-send");
    click(cx, o.window, "send-new");
    assert!(present(cx, o.window, "new-session-draft"));
    let task = cx.update(|cx| {
        let draft = o.shell.read(cx).draft.clone().unwrap();
        draft.read(cx).task.read(cx).value().to_string()
    });
    assert!(task.contains("Refunds done."), "{task}");
}

/// US2: the card, whole, and Allow once: a turn there, a message that is no
/// bubble, a step that says what came of it.
#[gpui_kit::test]
fn a_message_asks_and_then_starts_a_turn_there(cx: &mut TestAppContext) {
    let long = (1..=9).map(|n| format!("line {n}")).collect::<Vec<_>>();
    let long = long.join("\n");
    let said = long.clone();
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        move |s, b| s.on_prompt("tell", message("c1", b, &said)),
    );
    let o = &t.o;
    send(cx, o, &t.a, "tell");
    let ix = {
        wait_until(cx, "the step", |cx| {
            entries(cx, o, &t.a)
                .iter()
                .any(|e| matches!(e, Entry::Session(_)))
        });
        step_ix(cx, o, &t.a)
    };
    let card = format!("call-card-{ix}");
    waits(cx, o, &card);
    assert_eq!(
        label(cx, o.window, &card),
        "Fake wants to send a message to another session"
    );
    assert_eq!(label(cx, o.window, "call-text"), long);
    assert!(got(cx, o, &t.b).is_empty(), "nothing before the answer");
    // The agent's own report of the call is not drawn beside the step.
    let tool = index_of(cx, o, &t.a, |e| matches!(e, Entry::Tool(_)));
    assert!(!present(cx, o.window, &format!("entry-{tool}")));

    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    wait_until(cx, "the message", |cx| !got(cx, o, &t.b).is_empty());
    wait_idle(cx, o, &t.b);
    assert_eq!(got(cx, o, &t.b), std::slice::from_ref(&long));
    assert!(!present(cx, o.window, &card));
    let step = label(cx, o.window, &format!("step-{ix}"));
    assert!(
        step.starts_with("Sent a message to \u{201c}Orders\u{201d}"),
        "{step}"
    );
    let told = told(&t.script);
    assert!(
        told[0].starts_with("send_message:ok:Delivered."),
        "{told:?}"
    );
    // The text behind a click.
    assert!(!present(cx, o.window, &format!("step-text-{ix}")));
    click(cx, o.window, &format!("step-{ix}"));
    assert_eq!(label(cx, o.window, &format!("step-text-{ix}")), long);

    // In the other session: not the user's words, folded, and it leads back.
    show(cx, o, &t.b);
    let at = index_of(
        cx,
        o,
        &t.b,
        |e| matches!(e, Entry::User { message, .. } if message.from.is_some()),
    );
    assert!(present(cx, o.window, &format!("received-{at}")));
    assert!(!present(cx, o.window, &format!("user-bubble-{at}")));
    assert!(!present(cx, o.window, &format!("edit-message-{at}")));
    let more = format!("received-more-{at}");
    assert_eq!(label(cx, o.window, &more), "Show 3 more lines");
    click(cx, o.window, &more);
    assert_eq!(label(cx, o.window, &more), "Show less");
    click(cx, o.window, &format!("received-from-{at}"));
    assert_eq!(selected(cx, o), t.a);
}

/// US2.3, FR-021: Deny tells the agent, the same text is not asked twice, and
/// Enter meant for something else decides nothing.
#[gpui_kit::test]
fn deny_is_told_and_an_early_enter_decides_nothing(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            let mut steps = message("c1", b, "hello");
            steps.extend(message("c2", b, "hello"));
            s.on_prompt("tell", steps)
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-deny");
    with(cx, o.window, |w, cx| {
        let focus = o.shell.read(cx).agents.read(cx).waiting_call(&t.a).unwrap();
        let focus = focus.focus.clone();
        w.focus(&focus, cx);
    });
    press(cx, o, "enter");
    assert!(present(cx, o.window, "call-deny"), "too soon");
    click(cx, o.window, "call-deny");
    wait_idle(cx, o, &t.a);
    let told = told(&t.script);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].starts_with("send_message:error:Not sent:"),
        "{told:?}"
    );
    assert!(told[1].contains("already denied"), "{told:?}");
    assert!(got(cx, o, &t.b).is_empty());

    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
    with(cx, o.window, |w, cx| {
        let focus = o.shell.read(cx).agents.read(cx).waiting_call(&t.a).unwrap();
        let focus = focus.focus.clone();
        w.focus(&focus, cx);
    });
    a_moment(cx);
    press(cx, o, "enter");
    wait_until(cx, "the message", |cx| !got(cx, o, &t.b).is_empty());
}

/// US2.4: a dialog over another session says that it waits, not what.
#[gpui_kit::test]
fn a_card_in_another_session_is_named_by_a_dialog_without_its_text(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            let mut steps = vec![Step::WaitFor("go".into())];
            steps.extend(message("c1", b, "a secret text"));
            s.on_prompt("tell", steps)
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "tell");
    show(cx, o, &t.b);
    t.script.release("go");
    wait_until(cx, "the dialog", |cx| {
        with(cx, o.window, |w, cx| w.has_active_dialog(cx))
    });
    assert!(!present(cx, o.window, "dialog-allow"));
    assert!(!present(cx, o.window, "call-once"));
    assert_eq!(state(cx, o, &t.a), SessionState::NeedsApproval);
    assert!(got(cx, o, &t.b).is_empty());
}

/// US3.1, US3.2: a message behind a running turn is a row that is not the
/// user's to edit; removed, the sender is told.
#[gpui_kit::test]
fn a_busy_session_queues_it_and_removing_the_row_is_told(cx: &mut TestAppContext) {
    let other = Script::new()
        .on_prompt("work", vec![Step::WaitFor("work".into())])
        .on_prompt("*", vec![Step::say("m", &["Orders done."])]);
    let t = two(
        cx,
        other,
        "folder",
        |_| {},
        |s, b| s.on_prompt("tell", message("c1", b, "hello")),
    );
    let o = &t.o;
    show(cx, o, &t.b);
    send(cx, o, &t.b, "work");
    show(cx, o, &t.a);
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    let ix = step_ix(cx, o, &t.a);
    let note = format!("step-{ix}");
    assert!(label(cx, o.window, &note).contains("Queued behind the turn"));
    show(cx, o, &t.b);
    assert!(present(cx, o.window, "queue-row-0"));
    click(cx, o.window, "queue-text-0");
    assert!(text(cx, o, &t.b).is_empty(), "no Edit");
    click(cx, o.window, "queue-remove-0");
    show(cx, o, &t.a);
    assert!(label(cx, o.window, &note).contains("You removed it from the queue"));
    t.other.release("work");
    wait_idle(cx, o, &t.b);
    assert!(got(cx, o, &t.b).is_empty());
}

/// US4: "for these two sessions" ends after ten messages; the pause stands in
/// both, and Continue in the other one lets it go.
#[gpui_kit::test]
fn ten_messages_pause_and_the_other_session_can_continue(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            let steps = (1..=11).flat_map(|n| message(&format!("c{n}"), b, &format!("m{n}")));
            s.on_prompt("tell", steps.collect())
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-pair");
    click(cx, o.window, "call-pair");
    waits(cx, o, "call-paused");
    assert_eq!(told(&t.script).len(), 10);
    let line = format!("exchange-{}", t.b.0);
    assert!(label(cx, o.window, &line).ends_with("10 of 10"));
    assert_eq!(label(cx, o.window, "call-text"), "m11");

    show(cx, o, &t.b);
    waits(cx, o, "call-paused");
    click(cx, o.window, "call-continue");
    wait_idle(cx, o, &t.a);
    assert_eq!(told(&t.script).len(), 11);
    assert!(told(&t.script)[10].starts_with("send_message:ok:"));
    assert!(!present(cx, o.window, "call-paused"));
    assert!(label(cx, o.window, &format!("exchange-{}", t.a.0)).ends_with("1 of 10"));

    // Stop Messages: the next one asks again.
    click(cx, o.window, "exchange-stop");
    assert!(!present(cx, o.window, &format!("exchange-{}", t.a.0)));
    wait_idle(cx, o, &t.b);
    show(cx, o, &t.a);
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
}

/// US4.3, US4.4: Stop Messages refuses the one that waits; the user's own
/// word lets it go.
#[gpui_kit::test]
fn the_pause_ends_by_stop_or_by_the_users_word(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            let steps = (1..=11).flat_map(|n| message(&format!("c{n}"), b, &format!("m{n}")));
            s.on_prompt("tell", steps.collect())
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-pair");
    click(cx, o.window, "call-pair");
    waits(cx, o, "call-paused");
    wait_idle(cx, o, &t.b);
    show(cx, o, &t.b);
    send(cx, o, &t.b, "My own word");
    wait_idle(cx, o, &t.a);
    assert!(told(&t.script)[10].starts_with("send_message:ok:"));

    show(cx, o, &t.a);
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-paused");
    click(cx, o.window, "call-stop");
    wait_until(cx, "the rest to ask", |cx| {
        present(cx, o.window, "call-once") || state(cx, o, &t.a) == SessionState::Idle
    });
    assert!(
        told(&t.script)
            .iter()
            .any(|t| t.contains("the user stopped the messages")),
        "{:?}",
        told(&t.script)
    );
}

/// US5.1 to US5.4: listing and reading ask, "for this session" holds for both,
/// a new name can be undone, and "Always" goes to the user's settings.
#[gpui_kit::test]
fn reading_and_renaming_ask_and_a_name_can_be_undone(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            let mut look = call("list_sessions", json!({}));
            look.extend(call("read_session", json!({ "session": b })));
            let name = json!({ "session": b, "name": "Order fields" });
            s.on_prompt("look", look)
                .on_prompt("name", call("rename_session", name.clone()))
                .on_prompt("again", call("rename_session", name))
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "look");
    waits(cx, o, "call-session");
    click(cx, o.window, "call-session");
    wait_idle(cx, o, &t.a);
    let told_now = told(&t.script);
    assert!(told_now[0].contains("Orders"), "{told_now:?}");
    assert!(told_now[1].contains("Orders done."), "{told_now:?}");

    let title = |cx: &mut TestAppContext| {
        let agents = agents(cx, o);
        cx.update(|cx| agents.read(cx).session(&t.b).unwrap().info.title.clone())
    };
    send(cx, o, &t.a, "name");
    waits(cx, o, "call-once");
    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    assert_eq!(title(cx), "Order fields");
    let ix = entries(cx, o, &t.a).len() - 1;
    let ix = (0..=ix)
        .rev()
        .find(|i| present(cx, o.window, &format!("step-offer-{i}")))
        .expect("Undo");
    click(cx, o.window, &format!("step-offer-{ix}"));
    assert_eq!(title(cx), "Orders");
    assert!(!present(cx, o.window, &format!("step-offer-{ix}")));

    send(cx, o, &t.a, "again");
    waits(cx, o, "call-always");
    click(cx, o.window, "call-always");
    wait_idle(cx, o, &t.a);
    assert_eq!(title(cx), "Order fields");
    let user = o.dir.path().join("user/settings.json");
    let saved = std::fs::read_to_string(user).unwrap();
    assert!(saved.contains("\"session_rename\": \"allow\""), "{saved}");
}

/// US5.5 to US5.7: the card says what is lost, asks again when that changed,
/// and archives with the worktree.
#[gpui_kit::test]
fn archiving_shows_what_is_lost_and_asks_again_when_it_changed(cx: &mut TestAppContext) {
    let t = two(cx, orders(), "worktree", repo, |s, b| {
        s.on_prompt("archive", call("archive_session", json!({ "session": b })))
    });
    let o = &t.o;
    let agents = agents(cx, o);
    let dir = cx.update(|cx| {
        let s = agents.read(cx).session(&t.b).unwrap();
        s.info.workdir.dir().to_path_buf()
    });
    assert_ne!(dir, o.proj());
    std::fs::write(dir.join("new.txt"), "work").unwrap();
    send(cx, o, &t.a, "archive");
    waits(cx, o, "call-worktree");
    let tick = label(cx, o.window, "call-worktree");
    assert!(tick.starts_with("Also remove the worktree."), "{tick}");
    click(cx, o.window, "call-worktree");
    assert_eq!(
        label(cx, o.window, "call-archive"),
        "Archive and Remove Worktree"
    );

    std::fs::write(dir.join("more.txt"), "work").unwrap();
    click(cx, o.window, "call-archive");
    waits(cx, o, "call-changed");
    let done =
        |cx: &mut TestAppContext| cx.update(|cx| agents.read(cx).session(&t.b).unwrap().info.done);
    assert!(!done(cx), "not without another press");

    click(cx, o.window, "call-archive");
    wait_idle(cx, o, &t.a);
    assert!(done(cx));
    assert!(!dir.exists());
    let told = told(&t.script);
    assert!(
        told[0].starts_with("archive_session:ok:Archived."),
        "{told:?}"
    );
    let ix = step_ix(cx, o, &t.a);
    click(cx, o.window, &format!("step-offer-{ix}"));
    assert!(!done(cx), "Reopen");
    wait_until(cx, "the worktree again", |_| dir.is_dir());
}

/// FR-021: the keys stand on Deny, and Deny archives nothing.
#[gpui_kit::test]
fn enter_on_the_archive_card_denies(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| s.on_prompt("archive", call("archive_session", json!({ "session": b }))),
    );
    let o = &t.o;
    send(cx, o, &t.a, "archive");
    waits(cx, o, "call-archive");
    a_moment(cx);
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.focus_question(&t.a, w, cx));
    });
    press(cx, o, "enter");
    wait_idle(cx, o, &t.a);
    assert!(told(&t.script)[0].starts_with("archive_session:error:"));
    let agents = agents(cx, o);
    assert!(!cx.update(|cx| agents.read(cx).session(&t.b).unwrap().info.done));
}

/// US6.1: a closed session keeps the message until the user starts it.
#[gpui_kit::test]
fn a_closed_session_keeps_the_message_until_start_turn(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| s.on_prompt("tell", message("c1", b, "hello")),
    );
    let o = &t.o;
    let agents = agents(cx, o);
    cx.update(|cx| agents.update(cx, |a, cx| a.close(&t.b, cx)));
    let before = turns(&t.other);
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    let told = told(&t.script);
    assert!(told[0].contains("Kept, not read yet"), "{told:?}");
    assert!(matches!(
        step_state(cx, o, &t.a),
        StepState::Done {
            how: coris_agent::between::How::Kept(KeptWhy::Closed),
            ..
        }
    ));
    assert_eq!(turns(&t.other), before);
    let ix = step_ix(cx, o, &t.a);
    click(cx, o.window, &format!("step-offer-{ix}"));
    assert_eq!(selected(cx, o), t.b, "Open");
    assert!(label(cx, o.window, "kept-0").contains("It came while this session was closed."),);
    assert!(!present(cx, o.window, "queue-resume"));
    click(cx, o.window, "kept-start-0");
    wait_until(cx, "the message", |cx| !got(cx, o, &t.b).is_empty());
    wait_idle(cx, o, &t.b);
    assert!(!present(cx, o.window, "kept-0"));
    show(cx, o, &t.a);
    assert!(
        label(cx, o.window, &format!("step-{ix}")).starts_with("Sent a message to"),
        "the step says so"
    );
}

/// US7: the tasks of a turn are one card; one opens a draft that is not sent,
/// one goes into this box, one goes with Undo.
#[gpui_kit::test]
fn suggested_tasks_are_one_card_and_start_nothing(cx: &mut TestAppContext) {
    let task = |n: usize, folder: Option<&str>| {
        let mut arguments = json!({
            "title": format!("Task {n}"),
            "reason": format!("Reason {n}"),
            "prompt": format!("Do task {n}"),
        });
        if let Some(folder) = folder {
            arguments["folder"] = folder.into();
        }
        Step::own_tool(&format!("c{n}"), "suggest_task", arguments, None)
    };
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, _| {
            let steps = [task(1, Some("/nowhere")), task(2, None), task(3, None)];
            s.on_prompt("suggest", steps.concat())
        },
    );
    let o = &t.o;
    send(cx, o, &t.a, "suggest");
    wait_idle(cx, o, &t.a);
    let agents = agents(cx, o);
    let sessions = |cx: &mut TestAppContext| cx.update(|cx| agents.read(cx).sessions().len());
    assert_eq!(sessions(cx), 2);
    let at: Vec<usize> = entries(cx, o, &t.a)
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Entry::Session(_)))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(at.len(), 3);
    assert_eq!(
        label(cx, o.window, &format!("tasks-{}", at[0])),
        "3 suggested tasks, Fake"
    );
    assert!(!present(cx, o.window, &format!("entry-{}", at[1])));

    click(cx, o.window, &format!("task-row-{}", at[1]));
    assert_eq!(
        label(cx, o.window, &format!("task-prompt-{}", at[1])),
        "Do task 2"
    );
    click(cx, o.window, &format!("task-here-{}", at[1]));
    assert_eq!(text(cx, o, &t.a), "Do task 2");

    // One is left beside the other: a card of its own look.
    let task_state = |cx: &mut TestAppContext, ix: usize| match &entries(cx, o, &t.a)[ix] {
        Entry::Session(step) => match &step.call {
            SessionCall::Suggest(task) => task.state,
            call => panic!("{call:?}"),
        },
        e => panic!("{e:?}"),
    };
    assert!(matches!(task_state(cx, at[1]), TaskState::Here(_)));
    click(cx, o.window, "tasks-dismiss-all");
    assert_eq!(task_state(cx, at[0]), TaskState::Dismissed);
    assert!(!present(cx, o.window, &format!("tasks-{}", at[0])));
    click(cx, o.window, &format!("task-undo-{}", at[0]));
    assert!(present(cx, o.window, &format!("task-{}", at[0])));

    click(cx, o.window, &format!("task-start-{}", at[0]));
    assert!(present(cx, o.window, "new-session-draft"));
    let line = label(cx, o.window, "draft-suggested");
    assert!(
        line.starts_with("Suggested by Fake in \u{201c}Refunds\u{201d} \u{b7} not sent"),
        "{line}"
    );
    assert!(line.contains("not in this workspace"), "{line}");
    assert_eq!(sessions(cx), 2, "nothing is sent");
    let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
    let field =
        |cx: &mut TestAppContext| cx.update(|cx| draft.read(cx).task.read(cx).value().to_string());
    assert_eq!(field(cx), "Do task 1");
    click(cx, o.window, "draft-suggested-clear");
    assert_eq!(field(cx), "");
    assert!(!present(cx, o.window, "draft-suggested"));
}

/// Card 11: an agent that takes no tools of Coris says so in its menu.
#[gpui_kit::test]
fn an_agent_without_the_tools_says_so_in_the_menu(cx: &mut TestAppContext) {
    let t = two(cx, orders(), "folder", |_| {}, |s, _| s);
    let o = &t.o;
    click(cx, o.window, "session-more");
    assert!(!present(cx, o.window, "session-menu-no-tools"));
    press(cx, o, "escape");
    show(cx, o, &t.b);
    if !present(cx, o.window, "session-menu") {
        click(cx, o.window, "session-more");
    }
    assert!(present(cx, o.window, "session-menu-no-tools"));
}

/// US1.1: the command is on a selection and in the Session menu, and the
/// mark in the list goes when the box is emptied.
#[gpui_kit::test]
fn a_selection_and_the_session_menu_send_too(cx: &mut TestAppContext) {
    let t = two(cx, orders(), "folder", |_| {}, |s, _| s);
    let o = &t.o;
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let menu = super::SelectionMenu {
                text: "only this".into(),
                at: gpui_kit::point(gpui_kit::px(40.), gpui_kit::px(40.)),
                quotable: false,
            };
            a.open_selection_menu(&t.a, menu, cx)
        })
    });
    cx.run_until_parked();
    click(cx, o.window, "selection-send");
    with(cx, o.window, |w, cx| w.press("secondary-enter", cx));
    cx.run_until_parked();
    assert_eq!(selected(cx, o), t.b, "put in and opened");
    let quoted = text(cx, o, &t.b);
    assert!(quoted.contains("only this"), "{quoted}");
    assert!(!quoted.contains("Refunds done."), "{quoted}");

    let draft = format!("session-handed-{}", t.b.0);
    assert!(present(cx, o.window, &draft));
    focus_composer(cx, o, &t.b);
    press(cx, o, "secondary-a");
    press(cx, o, "backspace");
    assert!(text(cx, o, &t.b).is_empty());
    assert!(!present(cx, o.window, &draft));

    show(cx, o, &t.a);
    dispatch(cx, o, crate::menus::SendToSession);
    assert!(present(cx, o.window, "send-picker"));
}

/// US6.1: the agent there does not start: the message is kept with the
/// reason, and "Try again" sends it once it does.
#[gpui_kit::test]
fn a_message_waits_for_an_agent_that_does_not_start(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| s.on_prompt("tell", message("c1", b, "hello")),
    );
    let o = &t.o;
    let agents = agents(cx, o);
    let all = cx.update(|cx| o.shell.read(cx).settings.agents());
    let mut without = all.clone();
    without.remove("other");
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.end(&t.b, cx);
            a.processes.remove("other");
            a.set_user_agents(without);
        })
    });
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    let told = told(&t.script);
    assert!(told[0].contains("does not start"), "{told:?}");
    let ix = step_ix(cx, o, &t.a);
    let step = format!("step-{ix}");
    assert!(label(cx, o.window, &step).contains("Its agent does not start"));

    cx.update(|cx| agents.update(cx, |a, _| a.set_user_agents(all)));
    click(cx, o.window, &format!("step-offer-{ix}"));
    wait_until(cx, "the message", |cx| !got(cx, o, &t.b).is_empty());
    wait_idle(cx, o, &t.b);
    assert_eq!(got(cx, o, &t.b), ["hello"]);
    assert!(label(cx, o.window, &step).starts_with("Sent a message to"));
}

/// US6.1, US6.2: an archived session gets nothing; what was kept for a
/// closed one is still there after a restart, and starts nothing.
#[gpui_kit::test]
fn what_was_kept_is_there_after_a_restart(cx: &mut TestAppContext) {
    let t = two(
        cx,
        orders(),
        "folder",
        |_| {},
        |s, b| {
            s.on_prompt("tell", message("c1", b, "hello"))
                .on_prompt("more", message("c2", b, "more"))
        },
    );
    let o = &t.o;
    let list = agents(cx, o);
    cx.update(|cx| list.update(cx, |a, cx| a.close(&t.b, cx)));
    send(cx, o, &t.a, "tell");
    waits(cx, o, "call-once");
    click(cx, o.window, "call-once");
    wait_idle(cx, o, &t.a);
    let before = turns(&t.other);
    super::window_tests::forget_sessions(cx, o);
    let shell = o.shell.clone();
    with(cx, o.window, move |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    cx.run_until_parked();
    let shell = o.shell.clone();
    let b = t.b.clone();
    with(cx, o.window, move |w, cx| {
        shell.update(cx, |s, cx| s.select_session(&b, w, cx))
    });
    cx.run_until_parked();
    assert!(present(cx, o.window, "kept-0"));
    assert_eq!(turns(&t.other), before, "no turn by itself");
    // Removed: the sender's step says so.
    click(cx, o.window, "queue-remove-0");
    assert!(!present(cx, o.window, "kept-0"));
    show(cx, o, &t.a);
    let ix = step_ix(cx, o, &t.a);
    let step = label(cx, o.window, &format!("step-{ix}"));
    assert!(step.contains("You removed it"), "{step}");

    cx.update(|cx| list.update(cx, |a, cx| a.mark_done(&t.b, cx)));
    send(cx, o, &t.a, "more");
    wait_idle(cx, o, &t.a);
    assert!(!present(cx, o.window, "call-once"), "nothing to ask");
    let last = told(&t.script).pop().unwrap();
    assert!(last.contains("the session is archived"), "{last}");
}
