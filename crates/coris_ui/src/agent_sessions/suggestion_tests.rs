//! The suggested next message in the composer (`059`).

use coris_agent::testing::{Script, Step};
use gpui_kit::component::input::TextareaState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, TestAppContext};

use super::window_tests::{
    agents, focus_composer, open_with, send, start, type_task, wait_idle, wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, present, with};
use coris_agent::SessionId;

const NEXT: &str = "Add a test for a refund larger than the order total";

/// Every turn ends with the suggestion `NEXT`.
fn suggesting() -> Script {
    Script::new().on_prompt(
        "*",
        vec![Step::say("m", &["Done."]), Step::suggest(&[NEXT])],
    )
}

fn composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Entity<TextareaState> {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).session(id).unwrap().composer.clone())
}

fn text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let composer = composer(cx, o, id);
    cx.update(|cx| composer.read(cx).value().to_string())
}

fn shown(cx: &mut TestAppContext, o: &Opened) -> bool {
    present(cx, o.window, "composer-suggestion")
}

fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    let key = key.to_owned();
    with(cx, o.window, |w, cx| w.press(&key, cx));
    cx.run_until_parked();
}

fn prompts(script: &Script) -> usize {
    script
        .calls()
        .iter()
        .filter(|c| c.starts_with("session/prompt:"))
        .count()
}

/// A session whose first turn ended with the suggestion shown.
fn after_a_turn(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId) {
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "Add the refund endpoint");
    wait_idle(cx, &o, &id);
    wait_until(cx, "the suggestion", |cx| shown(cx, &o));
    focus_composer(cx, &o, &id);
    (o, id)
}

/// US1.1, US1.2, US1.5, US1.6, US2.1–2.3, SC-005: Tab puts it in as typed
/// text, Enter alone sends nothing, undo brings it back, typing hides it
/// and Esc dismisses it; the composer keeps its height throughout.
#[gpui_kit::test]
fn tab_puts_it_in_and_typing_or_esc_hides_it(cx: &mut TestAppContext) {
    let script = suggesting();
    let (o, id) = after_a_turn(cx, script.clone());
    let height = |cx: &mut TestAppContext| {
        with(cx, o.window, |w, _| w.find("composer").bounds().size.height)
    };
    let with_line = height(cx);
    let sent = prompts(&script);

    // Enter on the empty composer sends nothing (SC-003).
    press(cx, &o, "enter");
    assert_eq!(prompts(&script), sent);
    assert!(shown(cx, &o));

    press(cx, &o, "tab");
    assert_eq!(text(cx, &o, &id), NEXT);
    assert!(!shown(cx, &o));
    assert_eq!(prompts(&script), sent);
    let composer = composer(cx, &o, &id);
    let cursor = cx.update(|cx| composer.read(cx).cursor());
    assert_eq!(cursor, NEXT.len());

    // Undo empties the composer, and the suggestion is back.
    with(cx, o.window, |w, cx| {
        w.dispatch_action(Box::new(gpui_kit::base::input::Undo), cx)
    });
    cx.run_until_parked();
    assert_eq!(text(cx, &o, &id), "");
    assert!(shown(cx, &o));

    // Typing hides it; deleting what was typed brings it back.
    type_task(cx, o.window, "N");
    assert!(!shown(cx, &o));
    assert_eq!(text(cx, &o, &id), "N");
    press(cx, &o, "backspace");
    assert!(shown(cx, &o));

    // Esc dismisses it, and the height did not change.
    press(cx, &o, "escape");
    assert!(!shown(cx, &o));
    assert_eq!(height(cx), with_line);
    // Tab does what it did before: no suggestion goes in.
    press(cx, &o, "tab");
    assert_ne!(text(cx, &o, &id), NEXT);
}

/// US1.3, US1.4, FR-005: a click on the key puts it in and focuses the
/// composer; what the composer holds is sent, and the suggestion is spent.
#[gpui_kit::test]
fn the_key_puts_it_in_and_the_edited_text_is_sent(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("Add the refund endpoint", vec![Step::suggest(&[NEXT])])
        .on_prompt("*", vec![Step::say("m", &["Ok."])]);
    let (o, id) = after_a_turn(cx, script.clone());
    click(cx, o.window, "composer-suggestion-tab");
    assert_eq!(text(cx, &o, &id), NEXT);
    let focused = {
        let composer = composer(cx, &o, &id);
        with(cx, o.window, |w, cx| {
            gpui_kit::Focusable::focus_handle(composer.read(cx), cx).is_focused(w)
        })
    };
    assert!(focused);
    type_task(cx, o.window, ", in the same file");
    press(cx, &o, "enter");
    wait_idle(cx, &o, &id);
    let expected = format!("session/prompt:{NEXT}, in the same file");
    assert!(script.calls().contains(&expected), "{:?}", script.calls());
    // Spent: the next turn suggested nothing, and the old one is not back.
    assert_eq!(text(cx, &o, &id), "");
    assert!(!shown(cx, &o));
}

/// US1.7, edge case: a long suggestion with line breaks is drawn on one
/// line and goes in whole, line breaks included.
#[gpui_kit::test]
fn a_long_suggestion_goes_in_whole(cx: &mut TestAppContext) {
    let long = "Move the refund rules into their own module\nand add tests for partial refunds, \
                currency rounding and refunds after 30 days";
    let script = Script::new().on_prompt("*", vec![Step::suggest(&[long])]);
    let (o, id) = after_a_turn(cx, script);
    let line = with(cx, o.window, |w, _| {
        w.find("composer-suggestion").bounds().size.height
    });
    let key = with(cx, o.window, |w, _| {
        w.find("composer-suggestion-tab").bounds().size.height
    });
    assert!(line < key * 2., "one line: {line:?}");
    press(cx, &o, "tab");
    assert_eq!(text(cx, &o, &id), long);
}

/// US3.1–3.5: nothing shows while a request waits, after a withdrawal, or
/// once a new message is sent.
#[gpui_kit::test]
fn none_while_a_request_waits_or_after_a_withdrawal(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt(
            "ask",
            vec![
                Step::suggest(&["early"]),
                Step::ask_command("t1", "ls"),
                Step::WaitCancel,
            ],
        )
        .on_prompt(
            "withdraw",
            vec![Step::suggest(&["gone"]), Step::suggest(&[])],
        )
        .on_prompt("*", vec![Step::suggest(&[NEXT])]);
    let (o, id) = after_a_turn(cx, script);
    send(cx, &o, &id, "ask");
    wait_until(cx, "the request", |cx| {
        present(cx, o.window, "permission-card") || {
            let agents = agents(cx, &o);
            cx.update(|cx| {
                agents
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .pending_request()
                    .is_some()
            })
        }
    });
    assert!(!shown(cx, &o));
    click(cx, o.window, "composer-send");
    wait_idle(cx, &o, &id);

    send(cx, &o, &id, "withdraw");
    wait_idle(cx, &o, &id);
    assert!(!shown(cx, &o));
}

/// US3.4: a draft is untouched; the suggestion shows once it is emptied.
#[gpui_kit::test]
fn a_draft_wins(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "Add the refund endpoint",
        vec![
            Step::say("m", &["Done."]),
            Step::Sleep(500),
            Step::suggest(&[NEXT]),
        ],
    );
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "Add the refund endpoint");
    // Typed once the agent answers, before its suggestion arrives.
    wait_until(cx, "the answer", |cx| {
        super::window_tests::entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, coris_agent::Entry::Agent { .. }))
    });
    focus_composer(cx, &o, &id);
    type_task(cx, o.window, "my own");
    wait_idle(cx, &o, &id);
    wait_until(cx, "the suggestion to arrive", |cx| {
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents
                .read(cx)
                .session(&id)
                .unwrap()
                .suggestion
                .text()
                .is_some()
        })
    });
    assert_eq!(text(cx, &o, &id), "my own");
    assert!(!shown(cx, &o));
    for _ in 0.."my own".len() {
        press(cx, &o, "backspace");
    }
    assert!(shown(cx, &o));
}

/// US4.2: turning the setting off hides the suggestion at once.
#[gpui_kit::test]
fn turning_the_setting_off_hides_it(cx: &mut TestAppContext) {
    let (o, _) = after_a_turn(cx, suggesting());
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.set_suggestions(false, cx)));
    cx.run_until_parked();
    assert!(!shown(cx, &o));
    cx.update(|cx| agents.update(cx, |a, cx| a.set_suggestions(true, cx)));
    cx.run_until_parked();
    assert!(!shown(cx, &o), "spent, not only hidden");
}

/// US4.3: with the setting off, the process does not declare the
/// capability, each session asks Claude Code for none, and a suggestion
/// an agent sends anyway is not shown.
#[gpui_kit::test]
fn a_session_started_while_off_asks_for_none(cx: &mut TestAppContext) {
    let script = suggesting();
    let o = open_with(
        cx,
        script.clone(),
        r#""chat": { "suggest_next": false }"#,
        |_| {},
    );
    let id = start(cx, &o, "Add the refund endpoint");
    wait_idle(cx, &o, &id);
    let calls = script.calls();
    assert!(!calls.contains(&"init:promptSuggestions".to_owned()));
    let new = calls
        .iter()
        .find(|c| c.starts_with("mcp:new:"))
        .expect("session/new");
    assert!(new.contains(r#""promptSuggestions":false"#), "{new}");
    assert!(!shown(cx, &o));
}

/// US3.8: each session keeps its own suggestion.
#[gpui_kit::test]
fn each_session_keeps_its_own(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("one", vec![Step::suggest(&["first"])])
        .on_prompt("two", vec![Step::suggest(&["second"])]);
    let o = open_with(cx, script, "", |_| {});
    let one = start(cx, &o, "one");
    wait_idle(cx, &o, &one);
    let two = start(cx, &o, "two");
    wait_idle(cx, &o, &two);
    let agents = agents(cx, &o);
    let held = |cx: &mut TestAppContext, id: &SessionId| {
        cx.update(|cx| agents.read(cx).suggestion(id, true).map(str::to_owned))
    };
    wait_until(cx, "both suggestions", |cx| {
        held(cx, &one).is_some() && held(cx, &two).is_some()
    });
    assert_eq!(held(cx, &one).as_deref(), Some("first"));
    assert_eq!(held(cx, &two).as_deref(), Some("second"));
    click(cx, o.window, &format!("session-{}", one.0));
    assert!(shown(cx, &o));
    focus_composer(cx, &o, &one);
    press(cx, &o, "tab");
    assert_eq!(text(cx, &o, &one), "first");
}

/// US3.2: a suggestion that arrives while a message is queued is dropped,
/// and does not come back once the queue has sent it.
#[gpui_kit::test]
fn a_suggestion_arriving_with_a_queue_is_dropped(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt(
            "slow",
            vec![
                Step::say("s", &["Working"]),
                Step::Sleep(300),
                Step::suggest(&["late"]),
            ],
        )
        .on_prompt("next", vec![Step::say("n", &["Ok"])]);
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "slow");
    wait_until(cx, "the turn", |cx| {
        super::window_tests::state(cx, &o, &id).is_live_turn()
    });
    send(cx, &o, &id, "next");
    wait_until(cx, "the queued message to go", |_| {
        script.calls().contains(&"session/prompt:next".to_owned())
    });
    wait_idle(cx, &o, &id);
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| {
        agents
            .read(cx)
            .session(&id)
            .unwrap()
            .suggestion
            .text()
            .is_none()
    }));
    assert!(!shown(cx, &o));
}

/// FR-009: a side chat's fork asks for no suggestion and shows none.
#[gpui_kit::test]
fn a_side_chat_has_no_suggestion(cx: &mut TestAppContext) {
    let mut script = Script::new()
        .on_prompt("hello", vec![Step::say("h", &["Hi"])])
        .on_prompt(
            "why",
            vec![Step::say("a", &["Because"]), Step::suggest(&["aside"])],
        )
        .caps(false, false, true, true, false);
    script.delete = true;
    let o = open_with(cx, script.clone(), "", |_| {});
    let main = start(cx, &o, "hello");
    wait_idle(cx, &o, &main);
    click(cx, o.window, "side-chat-button");
    let agents = agents(cx, &o);
    let side = cx.update(|cx| {
        agents
            .read(cx)
            .side_chat(&main)
            .unwrap()
            .view
            .info
            .id
            .clone()
    });
    send(cx, &o, &side, "why");
    wait_until(cx, "the answer", |cx| {
        cx.update(|cx| {
            agents
                .read(cx)
                .side_chat(&main)
                .unwrap()
                .view
                .conversation
                .entries()
                .iter()
                .any(|e| matches!(e, coris_agent::Entry::Agent { .. }))
        })
    });
    wait_until(cx, "the side turn to end", |cx| {
        cx.update(|cx| {
            !agents
                .read(cx)
                .side_chat(&main)
                .unwrap()
                .view
                .info
                .state
                .is_live_turn()
        })
    });
    let fork = script
        .calls()
        .into_iter()
        .find(|c| c.starts_with("mcp:fork:"));
    assert!(fork.unwrap().contains(r#""promptSuggestions":false"#));
    let side_held = cx.update(|cx| {
        agents
            .read(cx)
            .side_chat(&main)
            .unwrap()
            .view
            .suggestion
            .text()
            .map(str::to_owned)
    });
    assert_eq!(side_held, None);
    assert!(!shown(cx, &o));
}

/// SC-005: the line sits exactly where the composer's first line of text
/// is drawn.
#[gpui_kit::test]
fn the_line_sits_on_the_composers_first_line(cx: &mut TestAppContext) {
    let (o, id) = after_a_turn(cx, suggesting());
    let composer = composer(cx, &o, &id);
    let line = with(cx, o.window, |w, _| w.find("composer-suggestion").bounds());
    let row = cx
        .update(|cx| composer.read(cx).row_bounds(0))
        .expect("a first row");
    assert_eq!(line.origin, row.origin);
    assert_eq!(line.size.height, row.size.height);
}
