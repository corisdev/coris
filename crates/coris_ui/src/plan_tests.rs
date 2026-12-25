//! Window tests of plan review (`069`): the card, the answers, what leads to
//! it, asking for changes, the tab and its comments.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use coris_agent::testing::{Script, Step, claude_plan_options, codex_plan_options};
use coris_agent::{
    Entry, OutgoingMessage, PermissionOptionKind, PermissionState, PlanState, SessionId, ToolKind,
    ToolStatus,
};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use crate::agent_sessions::window_tests::{
    agents, entries, focus_composer, forget_sessions, index_of, open_with, selected, send, start,
    type_task, wait_idle, wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};
use crate::theme;

const PLAN: &str = "# Partial refunds\n\nSteps\n\n1. Add an amount\n2. Check the amount against what is left to refund\n3. Call the payment provider in a new module\n";
const PLAN_2: &str = "# Partial refunds\n\nSteps\n\n1. Add an amount\n2. Check the amount against the rest; answer 422 above what is left\n";

/// After "keep planning" the turn ends as Claude Code's does.
fn ask(tool_call: &str, plan: &str) -> Step {
    use PermissionOptionKind::{AllowAlways, AllowOnce, RejectOnce};
    Step::ask_plan(tool_call, plan, &claude_plan_options())
        .then_on(Some(AllowOnce), vec![Step::say("ok", &["Starting."])])
        .then_on(Some(AllowAlways), vec![Step::say("ok", &["Starting."])])
        .then_on(Some(RejectOnce), vec![Step::EndCancelled])
}

fn script() -> Script {
    Script::new()
        .on_prompt("go", vec![ask("p1", PLAN)])
        .on_prompt("again", vec![ask("p2", PLAN_2)])
        .on_prompt("*", vec![Step::say("", &["ok"])])
}

fn waiting(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Option<usize> {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let s = agents.read(cx).session(id)?;
        s.conversation.waiting_plan().map(|(ix, _)| ix)
    })
}

fn wait_plan(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
    wait_until(cx, "the plan", |cx| waiting(cx, o, id).is_some());
    waiting(cx, o, id).unwrap()
}

/// The plan that waits after the one at `last` was answered.
fn wait_next(cx: &mut TestAppContext, o: &Opened, id: &SessionId, last: usize) -> usize {
    wait_until(cx, "the next plan", |cx| {
        waiting(cx, o, id).is_some_and(|ix| ix > last)
    });
    waiting(cx, o, id).unwrap()
}

/// A session whose plan waits, and the plan's place in the chat.
fn asked(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId, usize) {
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "go");
    let ix = wait_plan(cx, &o, &id);
    (o, id, ix)
}

fn plan_state(cx: &mut TestAppContext, o: &Opened, id: &SessionId, ix: usize) -> PlanState {
    match &entries(cx, o, id)[ix] {
        Entry::PlanReview(p) => p.state(),
        other => panic!("no plan: {other:?}"),
    }
}

/// The option the plan was answered with.
fn answer(cx: &mut TestAppContext, o: &Opened, id: &SessionId, ix: usize) -> Option<String> {
    match &entries(cx, o, id)[ix] {
        Entry::PlanReview(p) => match &p.request.as_ref()?.state {
            PermissionState::Decided { option, .. } => Some(option.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn prompts(log: &Script) -> Vec<String> {
    log.calls()
        .iter()
        .filter_map(|c| c.strip_prefix("session/prompt:").map(str::to_owned))
        .collect()
}

fn answers(log: &Script) -> usize {
    let calls = log.calls();
    calls
        .iter()
        .filter(|c| c.starts_with("permission:"))
        .count()
}

fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    with(cx, o.window, |w, cx| w.press(key, cx));
    cx.run_until_parked();
}

/// Waits for a dialog that closed to be gone.
fn settle(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

fn long_plan(steps: usize) -> String {
    let steps: Vec<String> = (1..=steps).map(|n| format!("{n}. Step {n}")).collect();
    format!("# Long plan\n\n{}\n", steps.join("\n"))
}

// User Story 1

#[gpui_kit::test]
fn a_plan_is_one_card_with_its_title_and_text(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "go",
        vec![
            Step::tool("r", ToolKind::Read, "Read a.txt", ToolStatus::Completed),
            Step::tool("p1", ToolKind::Other, "Approve Plan", ToolStatus::Running),
            ask("p1", PLAN),
        ],
    );
    let (o, id, ix) = asked(cx, script);
    assert_eq!(
        label(cx, o.window, &format!("plan-title-{ix}")),
        "Partial refunds"
    );
    assert_eq!(label(cx, o.window, &format!("plan-number-{ix}")), "Plan");
    for name in [
        "plan",
        "plan-open",
        "plan-copy",
        "plan-box",
        "plan-approve",
        "plan-menu",
        "plan-keep",
    ] {
        assert!(present(cx, o.window, &format!("{name}-{ix}")), "{name}");
    }
    // Short: nothing to open. No second plan to compare with.
    for name in ["plan-all", "plan-changes", "plan-drafts", "permission"] {
        assert!(!present(cx, o.window, &format!("{name}-{ix}")), "{name}");
    }
    // The plan's own call is not drawn, also when its group is opened.
    let read = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(t) if t.id == "r"));
    let call = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(t) if t.id == "p1"));
    click(cx, o.window, &format!("tool-group-{read}"));
    assert!(present(cx, o.window, &format!("tool-{read}")));
    assert!(!present(cx, o.window, &format!("tool-{call}")));
    click(cx, o.window, &format!("plan-copy-{ix}"));
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref().map(str::trim), Some(PLAN.trim()));
}

/// `016` R17: the chat follows its width, documents do not.
#[gpui_kit::test]
fn the_chat_column_has_the_chosen_width(cx: &mut TestAppContext) {
    let o = open_with(cx, script(), "", |proj| {
        crate::files::tests::write(proj, "README.md", "# Title\n");
    });
    cx.simulate_window_resize(
        o.window.into(),
        gpui_kit::size(gpui_kit::px(1600.), gpui_kit::px(1000.)),
    );
    let id = start(cx, &o, "go");
    let ix = wait_plan(cx, &o, &id);
    let plan = format!("plan-{ix}");
    let width = |cx: &mut TestAppContext, name: &str| {
        let name = name.to_owned();
        with(cx, o.window, |w, _| {
            w.find(name).bounds().size.width.as_f32()
        })
    };
    let choose = |cx: &mut TestAppContext, value: serde_json::Value| {
        set(cx, &o, "appearance.chat_width", value)
    };
    let sides = 2. * theme::SPACE_24;
    let room = width(cx, "chat-view");
    assert!(room > theme::CHAT_MAX_WIDTH, "{room}");
    for (value, column) in [
        (serde_json::json!(960), 960.),
        (serde_json::json!(640), 640.),
        (serde_json::json!("full"), room),
    ] {
        choose(cx, value.clone());
        assert_eq!(width(cx, "composer"), column, "{value}");
        // The timeline is beside the card.
        let card = width(cx, &plan);
        let inner = column - sides;
        assert!(card <= inner && card > inner - 40., "{value}: {card}");
    }
    choose(cx, serde_json::json!(640));
    click(cx, o.window, &format!("plan-open-{ix}"));
    let part = width(cx, "plan-part-0");
    assert!(part > 640., "the plan tab: {part}");
    choose(cx, serde_json::json!("full"));
    assert_eq!(width(cx, "plan-part-0"), part);
    click(cx, o.window, "files-row-proj-README.md");
    for value in [serde_json::json!(640), serde_json::json!("full")] {
        choose(cx, value);
        assert_eq!(width(cx, "markdown-column"), theme::CHAT_MAX_WIDTH);
    }
}

/// `016` R17: where long texts are cut follows the column and the text.
#[gpui_kit::test]
fn wrapped_lines_are_counted_for_the_width_and_the_text(cx: &mut TestAppContext) {
    // One paragraph: about 120 characters fit on a line at 960 and 14.
    let words = "word ".repeat(440);
    let plan = format!("# Long plan\n\n{}\n", words.trim());
    let (o, _, ix) = asked(cx, Script::new().on_prompt("go", vec![ask("p1", &plan)]));
    let all = format!("plan-all-{ix}");
    let lines =
        |cx: &mut TestAppContext| present(cx, o.window, &all).then(|| label(cx, o.window, &all));
    let first = lines(cx);
    set(cx, &o, "appearance.chat_width", 640.into());
    let narrow = lines(cx);
    assert_ne!(narrow, first);
    set(cx, &o, "appearance.chat_width", "full".into());
    assert_eq!(lines(cx), first, "the full width counts as 960");
    set(cx, &o, "chat.font_size", 21.into());
    assert_ne!(lines(cx), first);
}

/// Writes a setting of the user's, as the page does.
fn set(cx: &mut TestAppContext, o: &Opened, key: &str, value: serde_json::Value) {
    crate::edit_commands::tests::act(cx, o, |s, _, cx| {
        s.settings
            .write(coris_settings::Scope::User, key, value)
            .unwrap();
        s.apply_settings_change(cx);
    });
}

#[gpui_kit::test]
fn a_long_plan_is_cut_and_opens_in_place(cx: &mut TestAppContext) {
    let plan = long_plan(46);
    let (o, _, ix) = asked(cx, Script::new().on_prompt("go", vec![ask("p1", &plan)]));
    let all = format!("plan-all-{ix}");
    let height = |cx: &mut TestAppContext| {
        with(cx, o.window, |w, _| {
            w.find(format!("plan-box-{ix}")).bounds().size.height
        })
    };
    assert_eq!(label(cx, o.window, &all), "Show all \u{b7} 46 lines");
    let cut = height(cx);
    // The chat follows its end: the link may be under the composer's edge.
    click(cx, o.window, &all);
    assert_eq!(label(cx, o.window, &all), "Show less");
    assert!(height(cx) > cut * 2.);
    click(cx, o.window, &all);
    assert_eq!(height(cx), cut);
}

#[gpui_kit::test]
fn the_menu_lists_every_choice_from_most_to_least_careful(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    assert_eq!(
        label(cx, o.window, &format!("plan-approve-{ix}")),
        "Approve, ask for edits"
    );
    assert_eq!(
        label(cx, o.window, &format!("plan-keep-{ix}")),
        "Keep planning"
    );
    click(cx, o.window, &format!("plan-menu-{ix}"));
    let shown: Vec<String> = (0..3)
        .map(|n| label(cx, o.window, &format!("plan-choice-{ix}-{n}")))
        .collect();
    assert_eq!(
        shown,
        [
            "Approve, ask for edits",
            "Approve and use Auto",
            "Approve and bypass permissions\u{2026}"
        ]
    );
    assert!(!present(cx, o.window, &format!("plan-choice-{ix}-3")));
    click(cx, o.window, &format!("plan-choice-{ix}-1"));
    wait_idle(cx, &o, &id);
    assert_eq!(answer(cx, &o, &id, ix).as_deref(), Some("exit-plan-auto"));
}

#[gpui_kit::test]
fn the_main_button_gives_the_most_careful_choice(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-approve-{ix}"));
    wait_idle(cx, &o, &id);
    assert_eq!(
        answer(cx, &o, &id, ix).as_deref(),
        Some("exit-plan-default")
    );
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Approved);
}

#[gpui_kit::test]
fn one_way_to_approve_has_no_menu(cx: &mut TestAppContext) {
    let step = Step::ask_plan("p1", PLAN, &codex_plan_options());
    let (o, id, ix) = asked(cx, Script::new().on_prompt("go", vec![step]));
    assert_eq!(
        label(cx, o.window, &format!("plan-approve-{ix}")),
        "Approve"
    );
    assert!(!present(cx, o.window, &format!("plan-menu-{ix}")));
    click(cx, o.window, &format!("plan-approve-{ix}"));
    wait_idle(cx, &o, &id);
    assert_eq!(answer(cx, &o, &id, ix).as_deref(), Some("implement_plan"));
}

#[gpui_kit::test]
fn bypassing_is_confirmed_every_time(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    let pick = |cx: &mut TestAppContext| {
        click(cx, o.window, &format!("plan-menu-{ix}"));
        click(cx, o.window, &format!("plan-choice-{ix}-2"));
        assert!(present(cx, o.window, "dialog-confirm"));
    };
    pick(cx);
    click(cx, o.window, "dialog-cancel");
    settle(cx);
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Waiting);
    // Enter is Cancel here.
    pick(cx);
    press(cx, &o, "enter");
    settle(cx);
    assert!(!present(cx, o.window, "dialog-confirm"));
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Waiting);
    pick(cx);
    click(cx, o.window, "dialog-confirm");
    wait_idle(cx, &o, &id);
    assert_eq!(answer(cx, &o, &id, ix).as_deref(), Some("exit-plan-bypass"));
}

#[gpui_kit::test]
fn a_confirmation_closes_when_the_request_waits_no_more(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-menu-{ix}"));
    click(cx, o.window, &format!("plan-choice-{ix}-2"));
    assert!(present(cx, o.window, "dialog-confirm"));
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.end(&id, cx)));
    wait_until(cx, "the request to end", |cx| {
        waiting(cx, &o, &id).is_none()
    });
    with(cx, o.window, |_, _| ());
    settle(cx);
    assert!(!present(cx, o.window, "dialog-confirm"));
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::NotAnswered);
}

#[gpui_kit::test]
fn an_unknown_choice_keeps_the_agents_words_and_is_never_the_main_button(cx: &mut TestAppContext) {
    use PermissionOptionKind::{AllowAlways, AllowOnce, RejectOnce};
    let options = [
        ("moon", "Yes, by moonlight", AllowOnce),
        ("exit-plan-auto", "Yes, and use auto mode", AllowAlways),
        ("reject", "No", RejectOnce),
    ];
    let step = Step::ask_plan("p1", PLAN, &options);
    let (o, _, ix) = asked(cx, Script::new().on_prompt("go", vec![step]));
    assert_eq!(
        label(cx, o.window, &format!("plan-approve-{ix}")),
        "Approve and use Auto"
    );
    click(cx, o.window, &format!("plan-menu-{ix}"));
    assert_eq!(
        label(cx, o.window, &format!("plan-choice-{ix}-1")),
        "Yes, by moonlight"
    );
}

#[gpui_kit::test]
fn only_ctrl_enter_and_esc_answer_from_the_empty_composer(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    focus_composer(cx, &o, &id);
    press(cx, &o, "enter");
    for key in ["1", "2", "3", "4", "9"] {
        press(cx, &o, key);
        press(cx, &o, "backspace");
    }
    assert_eq!(answers(&log), 0);
    // With text it sends: here it is only typed.
    press(cx, &o, "ctrl-enter");
    wait_idle(cx, &o, &id);
    assert_eq!(
        answer(cx, &o, &id, ix).as_deref(),
        Some("exit-plan-default")
    );
    let agents = agents(cx, &o);
    assert!(!cx.update(|cx| agents.read(cx).session(&id).unwrap().info.follow));

    send(cx, &o, &id, "again");
    let next = wait_next(cx, &o, &id, ix);
    press(cx, &o, "escape");
    wait_idle(cx, &o, &id);
    assert_eq!(plan_state(cx, &o, &id, next), PlanState::ChangesAsked);
    assert_eq!(prompts(&log), ["go", "again"]);
}

#[gpui_kit::test]
fn a_request_without_a_plan_has_the_careful_button_and_keys(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("go", vec![ask("p1", "  ")])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "go");
    let agents = agents(cx, &o);
    wait_until(cx, "the request", |cx| {
        cx.update(|cx| !agents.read(cx).waiting().is_empty())
    });
    let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
    assert!(present(cx, o.window, &format!("permission-{ix}")));
    assert!(!present(cx, o.window, &format!("permission-{ix}-0")));
    assert_eq!(
        label(cx, o.window, &format!("plan-approve-{ix}")),
        "Approve, ask for edits"
    );
    assert_eq!(
        label(cx, o.window, &format!("plan-keep-{ix}")),
        "No, keep planning"
    );
    // The row says it needs approval: there is no plan to read.
    assert!(present(cx, o.window, &format!("session-approve-{}", id.0)));
    focus_composer(cx, &o, &id);
    press(cx, &o, "enter");
    press(cx, &o, "1");
    press(cx, &o, "backspace");
    assert_eq!(answers(&log), 0);
    press(cx, &o, "ctrl-enter");
    wait_idle(cx, &o, &id);
    assert!(log.calls().iter().any(|c| c == "permission:AllowOnce"));
}

#[gpui_kit::test]
fn a_sub_agents_plan_is_answered_with_care_in_its_block(cx: &mut TestAppContext) {
    let call = Step::tool("a1", ToolKind::Other, "Explore", ToolStatus::Running)
        .subagent("Explore", "look around");
    let inner = Step::tool("p1", ToolKind::Other, "Approve Plan", ToolStatus::Running).parent("a1");
    let script = Script::new().on_prompt("go", vec![call, inner, ask("p1", PLAN)]);
    let log = script.clone();
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "go");
    let row = |cx: &mut TestAppContext| {
        index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(t) if t.id == "a1"))
    };
    let agents = agents(cx, &o);
    wait_until(cx, "the request", |cx| {
        cx.update(|cx| !agents.read(cx).waiting().is_empty())
    });
    let ix = row(cx);
    assert_eq!(
        label(cx, o.window, &format!("plan-approve-{ix}")),
        "Approve, ask for edits"
    );
    focus_composer(cx, &o, &id);
    press(cx, &o, "enter");
    press(cx, &o, "1");
    press(cx, &o, "backspace");
    assert_eq!(answers(&log), 0);
    click(cx, o.window, &format!("plan-menu-{ix}"));
    assert!(present(cx, o.window, &format!("plan-choice-{ix}-2")));
    click(cx, o.window, &format!("plan-choice-{ix}-0"));
    wait_until(cx, "the answer", |_| answers(&log) == 1);
    assert!(log.calls().iter().any(|c| c == "permission:AllowOnce"));
}

#[gpui_kit::test]
fn pictures_and_html_of_a_plan_stay_text(cx: &mut TestAppContext) {
    let plan = "# P\n\n![a chart](https://example.invalid/x.png)\n\n<img src=\"https://example.invalid/y.png\">\n\n<b>bold</b>\n";
    let (o, id, ix) = asked(cx, Script::new().on_prompt("go", vec![ask("p1", plan)]));
    // Drawn, and nothing in it answered or changed the request.
    assert!(present(cx, o.window, &format!("plan-box-{ix}")));
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Waiting);
}

#[gpui_kit::test]
fn a_narrow_chat_wraps_the_buttons(cx: &mut TestAppContext) {
    let (o, _, ix) = asked(cx, script());
    // The split's pane beside the other tab is about half as wide.
    click(cx, o.window, &format!("plan-open-{ix}"));
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| {
            let tab = s.center;
            s.split_tab(tab, coris_workspace::groups::Side::Right, w, cx);
        })
    });
    cx.run_until_parked();
    let (card, keep) = with(cx, o.window, |w, _| {
        (
            w.find(format!("plan-{ix}")).bounds(),
            w.find(format!("plan-keep-{ix}")).bounds(),
        )
    });
    assert!(keep.right() <= card.right(), "{keep:?} in {card:?}");
}

// User Story 2

fn elsewhere(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId) {
    let script = script.on_prompt("quiet", vec![Step::say("q", &["ok"])]);
    let o = open_with(cx, script, "", |_| {});
    let first = start(cx, &o, "quiet");
    wait_idle(cx, &o, &first);
    let second = start(cx, &o, "");
    wait_idle(cx, &o, &second);
    click(cx, o.window, &format!("session-{}", first.0));
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.send(&second, "go".into(), cx).unwrap()));
    (o, second)
}

#[gpui_kit::test]
fn a_plan_in_another_session_only_offers_to_read_it(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, second) = elsewhere(cx, script);
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-read-plan")
    });
    assert_eq!(label(cx, o.window, "dialog-plan-title"), "Partial refunds");
    for name in ["dialog-allow", "dialog-deny"] {
        assert!(!present(cx, o.window, name), "{name}");
    }
    assert!(present(cx, o.window, &format!("session-plan-{}", second.0)));
    // Enter opens the session once the dialog has been there a moment.
    press(cx, &o, "enter");
    assert!(present(cx, o.window, "dialog-read-plan"));
    cx.executor().advance_clock(Duration::from_millis(600));
    press(cx, &o, "enter");
    assert_eq!(selected(cx, &o), second);
    settle(cx);
    let ix = waiting(cx, &o, &second).expect("it still waits");
    assert!(present(cx, o.window, &format!("plan-{ix}")));
    assert_eq!(answers(&log), 0);
}

#[gpui_kit::test]
fn a_request_without_a_plan_offers_to_open_the_session(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("go", vec![ask("p1", "")]);
    let log = script.clone();
    let (o, second) = elsewhere(cx, script);
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-read-plan")
    });
    assert!(!present(cx, o.window, "dialog-plan-title"));
    assert!(!present(cx, o.window, "dialog-allow"));
    click(cx, o.window, "dialog-read-plan");
    assert_eq!(selected(cx, &o), second);
    assert_eq!(answers(&log), 0);
}

#[gpui_kit::test]
fn a_notification_never_offers_to_approve_a_plan(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let o = open_with(cx, script, "", |_| {});
    let notices = Rc::new(RefCell::new(Vec::new()));
    let sink = notices.clone();
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.general.notifier = Rc::new(move |n| sink.borrow_mut().push(n))
        })
    });
    gpui_kit::VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
    let id = start(cx, &o, "go");
    wait_plan(cx, &o, &id);
    wait_until(cx, "the notification", |_| !notices.borrow().is_empty());
    {
        let notices = notices.borrow();
        assert_eq!(notices[0].title, "Fake has a plan");
        assert_eq!(notices[0].body, "go");
        assert_eq!(notices[0].allow_once, None);
    }
    // Refused also when something asks for it all the same.
    let agents = agents(cx, &o);
    let request = cx.update(|cx| {
        let a = agents.read(cx);
        a.session(&id).unwrap().pending_request().unwrap().id
    });
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| {
            let action = crate::general_view::NoticeAction::AllowOnce(id.clone(), request);
            s.notice_action(action, w, cx)
        })
    });
    cx.run_until_parked();
    assert_eq!(answers(&log), 0);
}

// User Story 3

#[gpui_kit::test]
fn keep_planning_sends_nothing_and_focuses_the_composer(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    click(cx, o.window, &format!("plan-keep-{ix}"));
    wait_idle(cx, &o, &id);
    assert_eq!(answer(cx, &o, &id, ix).as_deref(), Some("reject"));
    assert_eq!(prompts(&log), ["go"]);
    assert_eq!(
        label(cx, o.window, &format!("plan-line-{ix}"))
            .split(',')
            .next(),
        Some("Plan 1 \u{b7} changes asked")
    );
    // The keys go to the composer.
    type_task(cx, o.window, "again");
    press(cx, &o, "enter");
    wait_plan(cx, &o, &id);
    assert_eq!(prompts(&log), ["go", "again"]);
}

fn queue_message(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.send_message(id, OutgoingMessage::text(text), false, cx)
                .unwrap()
        })
    });
}

#[gpui_kit::test]
fn a_message_refuses_the_plan_and_goes_before_the_queue(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    queue_message(cx, &o, &id, "later");
    send(cx, &o, &id, "again");
    let next = wait_next(cx, &o, &id, ix);
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::ChangesAsked);
    assert_eq!(prompts(&log), ["go", "again"]);
    let notices = entries(cx, &o, &id);
    assert!(
        !notices
            .iter()
            .any(|e| matches!(e, Entry::Notice(coris_agent::Notice::Stopped)))
    );
    // US3.4, US3.5: the next card says what changed.
    assert_eq!(
        label(cx, o.window, &format!("plan-number-{next}")),
        "Plan 2"
    );
    assert_eq!(
        label(cx, o.window, &format!("plan-change-line-{next}")),
        "1 changed, 1 removed since plan 1"
    );
    let changes = format!("plan-changes-{next}");
    assert!(!present(cx, o.window, &format!("plan-marked-{next}")));
    click(cx, o.window, &changes);
    assert_eq!(label(cx, o.window, &changes), "Hide changes");
    assert!(present(cx, o.window, &format!("plan-changed-{next}-2")));
    assert!(present(cx, o.window, &format!("plan-removed-{next}-3")));
    click(cx, o.window, &changes);
    assert!(!present(cx, o.window, &format!("plan-marked-{next}")));
    // The refused turn ended as cancelled, which pauses the queue (`028`).
    click(cx, o.window, &format!("plan-approve-{next}"));
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&log), ["go", "again"]);
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.resume_queue(&id, cx)));
    wait_until(cx, "the queued message", |_| {
        prompts(&log) == ["go", "again", "later"]
    });
}

#[gpui_kit::test]
fn a_turn_that_ends_normally_after_the_refusal_sends_the_message_next(cx: &mut TestAppContext) {
    let step = Step::ask_plan("p1", PLAN, &codex_plan_options());
    let script = Script::new()
        .on_prompt("go", vec![step])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let (o, id, _) = asked(cx, script);
    queue_message(cx, &o, &id, "later");
    send(cx, &o, &id, "first this");
    wait_until(cx, "both messages", |_| prompts(&log).len() == 3);
    assert_eq!(prompts(&log), ["go", "first this", "later"]);
    wait_idle(cx, &o, &id);
}

#[gpui_kit::test]
fn changes_are_sent_when_the_agent_offers_no_way_to_refuse(cx: &mut TestAppContext) {
    let options = [("yes", "Yes", PermissionOptionKind::AllowOnce)];
    let script = Script::new()
        .on_prompt("go", vec![Step::ask_plan("p1", PLAN, &options)])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    send(cx, &o, &id, "another way");
    wait_until(cx, "the message", |_| prompts(&log).len() == 2);
    wait_idle(cx, &o, &id);
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::ChangesAsked);
    assert_eq!(prompts(&log), ["go", "another way"]);
}

/// SC-004.
#[gpui_kit::test]
fn a_hundred_rounds_send_each_message_once_and_before_the_queue(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("queued one", vec![Step::say("", &["ok"])])
        .on_prompt("queued two", vec![Step::say("", &["ok"])])
        .on_prompt("*", vec![ask("p", PLAN)]);
    let log = script.clone();
    let (o, id, _) = asked(cx, script);
    queue_message(cx, &o, &id, "queued one");
    queue_message(cx, &o, &id, "queued two");
    let agents = agents(cx, &o);
    let mut expected = vec!["go".to_owned()];
    for n in 0..100 {
        let text = format!("round {n}");
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.ask_for_changes(&id, OutgoingMessage::text(&text), false, cx)
                    .unwrap()
            })
        });
        expected.push(text);
        wait_until(cx, "the next round", |cx| {
            prompts(&log).len() == expected.len() && waiting(cx, &o, &id).is_some()
        });
    }
    assert_eq!(prompts(&log), expected);
    let ix = waiting(cx, &o, &id).unwrap();
    assert_eq!(
        label(cx, o.window, &format!("plan-number-{ix}")),
        "Plan 101"
    );
    click(cx, o.window, &format!("plan-approve-{ix}"));
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&log), expected);
    cx.update(|cx| agents.update(cx, |a, cx| a.resume_queue(&id, cx)));
    expected.extend(["queued one".to_owned(), "queued two".to_owned()]);
    wait_until(cx, "the queue", |_| prompts(&log).len() == expected.len());
    assert_eq!(prompts(&log), expected);
}

/// The agent refuses the message: it is sent once, and waits in the paused
/// queue with its comments and every word.
#[gpui_kit::test]
fn a_message_the_agent_refuses_waits_in_the_queue(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("go", vec![ask("p1", PLAN)])
        .on_prompt("*", vec![Step::RefusePrompt("busy".into())]);
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    click(cx, o.window, "center-tab-Chat");
    queue_message(cx, &o, &id, "later");
    send(cx, &o, &id, "no way");
    let agents = agents(cx, &o);
    let queue = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let queue = &agents.read(cx).session(&id).unwrap().info.queue;
            let texts = queue.rows().iter().map(|r| r.message.text.clone());
            (texts.collect::<Vec<_>>(), queue.paused())
        })
    };
    wait_until(cx, "the refusal", |cx| {
        prompts(&log).len() == 2 && !entries(cx, &o, &id).is_empty() && queue(cx).0.len() == 2
    });
    wait_idle(cx, &o, &id);
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    let whole = "> Add an amount\n\none\n\nno way".to_owned();
    assert_eq!(queue(cx), (vec![whole.clone(), "later".to_owned()], true));
    assert_eq!(prompts(&log), ["go".to_owned(), whole]);
}

/// Coris does not take the message: the drafts stay and nothing is answered.
#[gpui_kit::test]
fn comments_that_coris_cannot_send_stay_drafts(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    let agents = agents(cx, &o);
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.session_mut(&id).unwrap().info.in_terminal = true;
        })
    });
    click(cx, o.window, "plan-bar-send");
    assert_eq!(label(cx, o.window, "plan-note-who-1"), "You \u{b7} draft");
    assert_eq!(answers(&log), 0);
    assert_eq!(prompts(&log), ["go"]);
}

#[gpui_kit::test]
fn attachments_go_with_the_changes(cx: &mut TestAppContext) {
    let script = script().caps(true, true, false, false, false);
    let log = script.clone();
    let o = open_with(cx, script, "", |dir| {
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
    });
    let id = start(cx, &o, "go");
    wait_plan(cx, &o, &id);
    let agents = agents(cx, &o);
    let file = o.dir.path().join("proj").join("notes.txt");
    cx.update(|cx| agents.update(cx, |a, cx| a.attach_paths(&id, &[file], cx)));
    wait_until(cx, "the attachment", |cx| {
        present(cx, o.window, "attachment-0")
    });
    send(cx, &o, &id, "see the notes");
    wait_until(cx, "the message", |_| prompts(&log).len() == 2);
    wait_idle(cx, &o, &id);
    let calls = log.calls();
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("prompt/part:[embedded file://")),
        "{calls:?}"
    );
}

// User Story 5

#[gpui_kit::test]
fn answered_plans_are_lines_and_are_there_after_a_restart(cx: &mut TestAppContext) {
    let (o, id, first) = asked(cx, script());
    send(cx, &o, &id, "again");
    let second = wait_next(cx, &o, &id, first);
    click(cx, o.window, &format!("plan-approve-{second}"));
    wait_idle(cx, &o, &id);
    send(cx, &o, &id, "go");
    let third = wait_next(cx, &o, &id, second);
    // US3.6: another round after the approval.
    assert_eq!(label(cx, o.window, &format!("plan-number-{third}")), "Plan");
    assert!(!present(cx, o.window, &format!("plan-changes-{third}")));

    forget_sessions(cx, &o);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    click(cx, o.window, &format!("session-{}", id.0));
    let approved = label(cx, o.window, &format!("plan-line-{second}"));
    assert!(
        approved.starts_with("Plan approved \u{b7} Partial refunds, ")
            && approved.ends_with(" \u{b7} asks for edits"),
        "{approved}"
    );
    assert!(
        label(cx, o.window, &format!("plan-line-{first}"))
            .starts_with("Plan 1 \u{b7} changes asked, ")
    );
    assert!(label(cx, o.window, &format!("plan-line-{third}")).starts_with("Plan not answered, "));
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| agents.read(cx).waiting().is_empty()));
    click(cx, o.window, &format!("plan-open-{second}"));
    assert_eq!(label(cx, o.window, "plan-tab-title"), "Partial refunds");
    assert!(!present(cx, o.window, "plan-comment-1"));
}

#[gpui_kit::test]
fn a_plans_tab_is_selected_again_moves_splits_and_closes(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    let open = format!("plan-open-{ix}");
    click(cx, o.window, &open);
    assert_eq!(label(cx, o.window, "center-tab-plan-0"), "Partial refunds");
    click(cx, o.window, "center-tab-Chat");
    click(cx, o.window, &open);
    assert!(!present(cx, o.window, "center-tab-plan-1"));
    assert!(present(cx, o.window, "plan-tab-0"));
    // Beside the chat.
    with(cx, o.window, |w, cx| w.right_click("center-tab-plan-0", cx));
    cx.run_until_parked();
    click(cx, o.window, "tab-menu-split-right");
    assert!(present(cx, o.window, "plan-tab-0"));
    assert!(present(cx, o.window, &format!("plan-{ix}")));
    with(cx, o.window, |w, cx| w.right_click("center-tab-plan-0", cx));
    cx.run_until_parked();
    click(cx, o.window, "tab-menu-close");
    assert!(!present(cx, o.window, "plan-tab-0"));

    // Its session is deleted: the tab goes.
    click(cx, o.window, &open);
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.delete(&id, cx)));
    cx.run_until_parked();
    assert!(!present(cx, o.window, "center-tab-plan-1"));
}

/// The copy before Clear keeps the plans with their comments.
#[gpui_kit::test]
fn the_copy_before_clear_keeps_the_comments(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    click(cx, o.window, "plan-bar-send");
    wait_until(cx, "the answer", |cx| waiting(cx, &o, &id).is_none());
    wait_idle(cx, &o, &id);
    let agents = agents(cx, &o);
    click(cx, o.window, "center-tab-Chat");
    send(cx, &o, &id, "/clear");
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "an empty transcript", |cx| {
        entries(cx, &o, &id).is_empty()
    });
    // The open tab can still be read, and nothing more.
    click(cx, o.window, "center-tab-plan-0");
    assert!(present(cx, o.window, "plan-part-1"));
    assert!(!present(cx, o.window, "plan-comment-1"));
    assert!(!present(cx, o.window, "plan-bar"));
    cx.update(|cx| {
        let sessions = agents.read(cx);
        assert_eq!(sessions.session(&id).unwrap().plan_comments.get(1), None);
        let copy = sessions.sessions().iter().find(|s| s.info.read_only);
        assert_eq!(copy.unwrap().plan_comments.get(1).unwrap().text, "one");
    });
}

// User Story 4

/// Opens the plan's tab and leaves `text` on part `part`.
fn comment(cx: &mut TestAppContext, o: &Opened, part: usize, text: &str) {
    write_comment(cx, o, part, text);
    click(cx, o.window, "plan-field-save");
    assert!(!present(cx, o.window, "plan-field"));
}

fn write_comment(cx: &mut TestAppContext, o: &Opened, part: usize, text: &str) {
    let row = format!("plan-part-{part}");
    with(cx, o.window, |w, cx| w.hover(row, cx));
    click(cx, o.window, &format!("plan-comment-{part}"));
    type_task(cx, o.window, text);
}

#[gpui_kit::test]
fn comments_are_sent_as_one_message_in_the_order_of_the_plan(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    click(cx, o.window, &format!("plan-open-{ix}"));
    assert!(!present(cx, o.window, "plan-bar"));
    comment(cx, &o, 3, "Keep it in orders.rs");
    comment(cx, &o, 2, "Return 42");
    assert_eq!(label(cx, o.window, "plan-note-who-2"), "You \u{b7} draft");
    // Cancel writes nothing; Edit changes a draft; Delete removes one.
    write_comment(cx, &o, 1, "never");
    click(cx, o.window, "plan-field-cancel");
    click(cx, o.window, "plan-note-edit-2");
    type_task(cx, o.window, "2, not 400.");
    click(cx, o.window, "plan-field-save");
    comment(cx, &o, 1, "gone");
    assert_eq!(label(cx, o.window, "plan-bar-count"), "3 comments");
    click(cx, o.window, "plan-note-delete-3");
    assert_eq!(label(cx, o.window, "plan-bar-count"), "2 comments");
    assert_eq!(
        label(cx, o.window, "plan-bar-send"),
        "Send and keep planning"
    );
    click(cx, o.window, "plan-bar-send");
    wait_until(cx, "the comments", |_| prompts(&log).len() == 2);
    wait_idle(cx, &o, &id);
    assert_eq!(
        prompts(&log)[1],
        "> Check the amount against what is left to refund\n\nReturn 422, not 400.\n\n> Call the payment provider in a new module\n\nKeep it in orders.rs"
    );
    // US5.2: read-only, with what was sent.
    assert!(!present(cx, o.window, "plan-bar"));
    assert_eq!(label(cx, o.window, "plan-note-who-2"), "You");
    assert!(!present(cx, o.window, "plan-note-delete-2"));
    assert!(!present(cx, o.window, "plan-comment-1"));
    click(cx, o.window, "center-tab-Chat");
    assert!(label(cx, o.window, &format!("plan-line-{ix}")).ends_with(" \u{b7} 2 comments"));
}

#[gpui_kit::test]
fn a_comment_quotes_the_words_selected_in_its_part(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    // A double click selects the word under the pointer.
    let row = with(cx, o.window, |w, _| w.find("plan-part-2").bounds());
    let at = gpui_kit::point(gpui_kit::px(40.), row.size.height / 2.);
    with(cx, o.window, |w, cx| {
        let options = gpui_kit::test::ClickOptions::new()
            .with_offset(at)
            .with_count(2);
        w.click_with_options("plan-part-2", options, cx)
    });
    cx.run_until_parked();
    comment(cx, &o, 2, "why?");
    // Dragging over a few words of another part.
    with(cx, o.window, |w, cx| {
        let part = w.find("plan-part-1").bounds();
        let y = part.center().y;
        let from = gpui_kit::point(part.left() + gpui_kit::px(30.), y);
        let to = gpui_kit::point(part.left() + gpui_kit::px(75.), y);
        w.drag(from, to, cx)
    });
    cx.run_until_parked();
    comment(cx, &o, 1, "how?");
    let agents = agents(cx, &o);
    let quote = cx.update(|cx| {
        let s = agents.read(cx).session(&id).unwrap();
        s.plan_comments.get(1).unwrap().quote.clone()
    });
    assert_eq!(quote, "Check");
    let dragged = cx.update(|cx| {
        let s = agents.read(cx).session(&id).unwrap();
        s.plan_comments.get(2).unwrap().quote.clone()
    });
    assert!(
        !dragged.is_empty() && dragged != "Add an amount" && "Add an amount".contains(&dragged),
        "{dragged}"
    );
}

#[gpui_kit::test]
fn approving_with_drafts_asks_first(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    click(cx, o.window, "center-tab-Chat");
    assert_eq!(
        label(cx, o.window, &format!("plan-drafts-{ix}")),
        "1 comment not sent"
    );
    let cancelled = |cx: &mut TestAppContext| {
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-cancel");
        settle(cx);
        assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Waiting);
    };
    click(cx, o.window, &format!("plan-approve-{ix}"));
    cancelled(cx);
    for n in [1, 2] {
        click(cx, o.window, &format!("plan-menu-{ix}"));
        click(cx, o.window, &format!("plan-choice-{ix}-{n}"));
        cancelled(cx);
    }
    focus_composer(cx, &o, &id);
    press(cx, &o, "ctrl-enter");
    assert!(present(cx, o.window, "dialog-confirm"));
    click(cx, o.window, "dialog-confirm");
    wait_idle(cx, &o, &id);
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Approved);
    // The draft is kept, can only be deleted, and goes with no message.
    let agents = agents(cx, &o);
    let sendable = cx.update(|cx| agents.read(cx).session(&id).unwrap().plan_with_drafts());
    assert_eq!(sendable, None);
    click(cx, o.window, "center-tab-plan-0");
    assert!(!present(cx, o.window, "plan-bar"));
    assert!(present(cx, o.window, "plan-note-delete-1"));
    assert!(!present(cx, o.window, "plan-note-edit-1"));
}

#[gpui_kit::test]
fn a_typed_message_takes_the_drafts_with_it_once(cx: &mut TestAppContext) {
    let script = script();
    let log = script.clone();
    let (o, id, ix) = asked(cx, script);
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    click(cx, o.window, "center-tab-Chat");
    // Refused first: the drafts stay, and "Send" is offered in the tab.
    click(cx, o.window, &format!("plan-keep-{ix}"));
    wait_idle(cx, &o, &id);
    click(cx, o.window, "center-tab-plan-0");
    assert_eq!(label(cx, o.window, "plan-bar-send"), "Send");
    click(cx, o.window, "center-tab-Chat");
    send(cx, &o, &id, "and faster");
    send(cx, &o, &id, "please");
    wait_until(cx, "the messages", |_| prompts(&log).len() == 3);
    assert_eq!(
        prompts(&log),
        ["go", "> Add an amount\n\none\n\nand faster", "please"]
    );
}

#[gpui_kit::test]
fn discard_asks_first(cx: &mut TestAppContext) {
    let (o, _, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    comment(cx, &o, 1, "one");
    click(cx, o.window, "plan-bar-discard");
    click(cx, o.window, "dialog-cancel");
    settle(cx);
    assert!(present(cx, o.window, "plan-note-1"));
    click(cx, o.window, "plan-bar-discard");
    click(cx, o.window, "dialog-confirm");
    settle(cx);
    assert!(!present(cx, o.window, "plan-note-1"));
    assert!(!present(cx, o.window, "plan-bar"));
}

/// US4.8, FR-010.
#[gpui_kit::test]
fn an_open_tab_goes_on_to_the_next_plan_and_loses_no_text(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    write_comment(cx, &o, 2, "half a thought");
    let agents_entity = agents(cx, &o);
    cx.update(|cx| {
        agents_entity.update(cx, |a, cx| {
            a.ask_for_changes(&id, OutgoingMessage::text("again"), false, cx)
                .unwrap()
        })
    });
    let next = wait_next(cx, &o, &id, ix);
    assert!(present(cx, o.window, "plan-tab-0"));
    assert!(present(cx, o.window, "plan-part-2"));
    // Plan 2 has one part less, and none of plan 1's comments.
    assert!(!present(cx, o.window, "plan-part-3"));
    assert!(!present(cx, o.window, "plan-field"));
    assert!(!present(cx, o.window, "plan-note-1"));
    // Plan 1 is read from its line, with the draft that was being typed.
    click(cx, o.window, "center-tab-Chat");
    click(cx, o.window, &format!("plan-open-{ix}"));
    assert_eq!(label(cx, o.window, "plan-note-text-1"), "half a thought");
    assert!(!present(cx, o.window, "plan-note-edit-1"));
    assert!(present(cx, o.window, "plan-note-delete-1"));
    assert!(!present(cx, o.window, "plan-bar"));
    assert_ne!(next, ix);

    // Drafts are there after a restart.
    forget_sessions(cx, &o);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    let kept = cx.update(|cx| {
        let s = agents_entity.read(cx).session(&id).unwrap();
        s.plan_comments.get(1).map(|c| c.text.clone())
    });
    assert_eq!(kept.as_deref(), Some("half a thought"));
}

#[gpui_kit::test]
fn a_withdrawn_request_keeps_the_comment_being_typed(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    click(cx, o.window, &format!("plan-open-{ix}"));
    write_comment(cx, &o, 1, "typing");
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.end(&id, cx)));
    wait_until(cx, "the request to end", |cx| {
        waiting(cx, &o, &id).is_none()
    });
    assert!(!present(cx, o.window, "plan-field"));
    assert_eq!(label(cx, o.window, "plan-note-text-1"), "typing");
    assert_eq!(label(cx, o.window, "plan-bar-send"), "Send");
}

// User Story 6

#[gpui_kit::test]
fn a_plan_sent_as_text_is_a_folded_grey_card(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt(
            "go",
            vec![Step::plan_text("a", PLAN), Step::plan_text("a", PLAN_2)],
        )
        .on_prompt("ask", vec![Step::plan_text("b", PLAN), ask("p1", PLAN)]);
    let o = open_with(cx, script, "", |_| {});
    let id = start(cx, &o, "go");
    wait_idle(cx, &o, &id);
    let plans = |cx: &mut TestAppContext| {
        let all = entries(cx, &o, &id);
        let is = |(ix, e): (usize, &Entry)| matches!(e, Entry::PlanReview(_)).then_some(ix);
        all.iter().enumerate().filter_map(is).collect::<Vec<_>>()
    };
    // US6.3: rewritten in place.
    assert_eq!(plans(cx).len(), 1);
    let ix = plans(cx)[0];
    assert_eq!(plan_state(cx, &o, &id, ix), PlanState::Shown);
    let all = format!("plan-all-{ix}");
    assert!(label(cx, o.window, &all).starts_with("Show all \u{b7} "));
    for name in ["plan-box", "plan-approve", "plan-keep"] {
        assert!(!present(cx, o.window, &format!("{name}-{ix}")), "{name}");
    }
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| agents.read(cx).waiting().is_empty()));
    click(cx, o.window, &all);
    assert!(present(cx, o.window, &format!("plan-box-{ix}")));
    click(cx, o.window, &format!("plan-open-{ix}"));
    assert!(present(cx, o.window, "plan-tab-0"));
    assert!(!present(cx, o.window, "plan-comment-1"));
    click(cx, o.window, "center-tab-Chat");
    // US6.2: as text and as a request, once.
    send(cx, &o, &id, "ask");
    let asked = wait_plan(cx, &o, &id);
    assert_eq!(plans(cx), [ix, asked]);
    assert!(present(cx, o.window, &format!("plan-approve-{asked}")));
}

/// A nested step is drawn further in, in the tab as in the card.
#[gpui_kit::test]
fn a_nested_step_is_indented_in_the_tab(cx: &mut TestAppContext) {
    let plan = "# P\n\n1. one\n   - inner\n";
    let (o, _, ix) = asked(cx, Script::new().on_prompt("go", vec![ask("p1", plan)]));
    click(cx, o.window, &format!("plan-open-{ix}"));
    let left = |cx: &mut TestAppContext, part: usize| {
        with(cx, o.window, |w, _| {
            w.find(format!("plan-words-{part}")).bounds().left()
        })
    };
    assert!(left(cx, 1) > left(cx, 0));
}

/// Two windows of one session: the split shows it in two places.
#[gpui_kit::test]
fn an_answer_in_a_pane_is_seen_in_the_chat(cx: &mut TestAppContext) {
    let (o, id, ix) = asked(cx, script());
    // The tab beside the chat reads the same session.
    click(cx, o.window, &format!("plan-open-{ix}"));
    with(cx, o.window, |w, cx| w.right_click("center-tab-plan-0", cx));
    cx.run_until_parked();
    click(cx, o.window, "tab-menu-split-right");
    with(cx, o.window, |w, cx| w.hover("plan-part-1", cx));
    assert!(present(cx, o.window, "plan-comment-1"));
    click(cx, o.window, &format!("plan-approve-{ix}"));
    wait_idle(cx, &o, &id);
    assert!(present(cx, o.window, &format!("plan-line-{ix}")));
    assert!(!present(cx, o.window, "plan-comment-1"));
}

/// A plan of `lines` lines of every kind.
fn mixed_plan(lines: usize) -> String {
    let mut plan = "# Long plan\n\n".to_owned();
    for n in 1.. {
        plan += &match n % 10 {
            0 => format!("\n## Part {n}\n\n"),
            5 => format!("\nA paragraph about `file_{n}.rs` and **why** it changes.\n\n"),
            _ => format!("{n}. Change `file_{n}.rs` so that it does what step {n} says\n"),
        };
        if plan.lines().count() >= lines {
            break;
        }
    }
    plan
}

/// SC-006; run with `cargo test --release -p coris_ui plan_time -- --ignored
/// --nocapture`. The same text as a message of the agent is measured beside
/// the plan.
#[gpui_kit::test]
#[ignore = "a measurement, for a release build"]
fn plan_time(cx: &mut TestAppContext) {
    // One drawn frame.
    fn frame(cx: &mut TestAppContext, o: &Opened) -> Duration {
        with(cx, o.window, |w, _| w.refresh());
        let from = Instant::now();
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
        from.elapsed()
    }
    /// The middle and the slowest frame of a scroll up and down.
    fn scroll(cx: &mut TestAppContext, o: &Opened, target: &str) -> (Duration, Duration) {
        let mut frames: Vec<Duration> = (0..40)
            .map(|n| {
                let target = target.to_owned();
                with(cx, o.window, |w, cx| {
                    let y = if n < 20 { 300. } else { -300. };
                    let delta = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(y));
                    w.scroll(target, gpui_kit::ScrollDelta::Pixels(delta), cx)
                });
                frame(cx, o)
            })
            .collect();
        frames.sort();
        (frames[20], frames[39])
    }
    for lines in [50, 200, 500, 2000] {
        let plan = mixed_plan(lines);
        println!("\n{} lines", plan.lines().count());
        let script = Script::new()
            .on_prompt("go", vec![Step::say("", &["ok"])])
            .on_prompt("say", vec![Step::say("long", &[&plan])])
            .on_prompt("plan", vec![ask("p1", &plan)]);
        let o = open_with(cx, script, "", |_| {});
        let said = start(cx, &o, "go");
        wait_idle(cx, &o, &said);
        println!("  an empty chat: {:?}", frame(cx, &o));
        send(cx, &o, &said, "say");
        wait_idle(cx, &o, &said);
        frame(cx, &o);
        println!(
            "  scrolling, as a message: {:?}",
            scroll(cx, &o, "chat-view")
        );

        let id = start(cx, &o, "go");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.send(&id, "plan".into(), cx).unwrap()));
        // Taken in and drawn, in the slowest step of the wait.
        let mut arrival = Duration::ZERO;
        let begun = Instant::now();
        while waiting(cx, &o, &id).is_none() {
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
            let from = Instant::now();
            cx.run_until_parked();
            with(cx, o.window, |_, _| ());
            arrival = arrival.max(from.elapsed());
        }
        let ix = waiting(cx, &o, &id).unwrap();
        println!("  arrival, card cut: {arrival:?}, then {:?}", frame(cx, &o));
        println!("  scrolling, card cut: {:?}", scroll(cx, &o, "chat-view"));
        let from = Instant::now();
        click(cx, o.window, &format!("plan-all-{ix}"));
        println!("  Show all: {:?}", from.elapsed());
        println!("  scrolling, card whole: {:?}", scroll(cx, &o, "chat-view"));
        let from = Instant::now();
        cx.update(|cx| {
            let s = agents.read(cx).session(&id).unwrap();
            let at = s.conversation.waiting_plan().unwrap().1.at;
            o.shell.update(cx, |s, cx| s.open_plan(&id, at, cx))
        });
        frame(cx, &o);
        println!("  tab opened: {:?}", from.elapsed());
        println!("  scrolling, tab: {:?}", scroll(cx, &o, "plan-tab-0"));
    }
}
