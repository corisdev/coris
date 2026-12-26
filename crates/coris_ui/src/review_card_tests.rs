//! Window tests of the card of a code review (`087`): what it shows, handing
//! findings back, what became of them, the diffs and the walk.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_agent::findings::State;
use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, FindingRef, SessionId};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

use crate::agent_sessions::findings::EDIT_REST;
use crate::agent_sessions::window_tests::{
    agents, entries, focus_composer, forget_sessions, index_of, open_with, repo, selected, send,
    start, type_task, wait_idle, wait_until,
};
use crate::files::tests::{Opened, write};
use crate::git_panel::tests::{click, label, present, with};
use crate::theme;

/// Twenty different lines.
fn code() -> String {
    (1..=20).map(|n| format!("line {n}\n")).collect()
}

fn finding(file: &str, line: u32, severity: &str, title: &str) -> Value {
    json!({
        "file": file, "line": line, "severity": severity, "short_summary": title,
        "summary": format!("{title}. More of it."),
        "failure_scenario": "Called twice",
    })
}

/// Of each level one, the most severe last, and one without.
fn four() -> Value {
    json!([
        { "file": "b.txt", "summary": "No level" },
        finding("b.txt", 7, "pre_existing", "Was there"),
        finding("src/a.txt", 9, "nit", "Unclear name"),
        finding("src/a.txt", 5, "important", "Counts twice"),
    ])
}

fn many(n: usize) -> Value {
    let one = |i: usize| {
        let severity = if i < 2 { "important" } else { "nit" };
        finding(
            "src/a.txt",
            1 + (i % 20) as u32,
            severity,
            &format!("Number {i}"),
        )
    };
    Value::Array((0..n).map(one).collect())
}

fn files(proj: &Path) {
    write(proj, "src/a.txt", &code());
    write(proj, "b.txt", &code());
    write(proj, "c.txt", &code());
}

/// Answers every message that is not the review's own with `then`.
fn review_of(list: Value, then: Vec<Step>) -> Script {
    Script::new()
        .on_prompt("/code-review", vec![Step::findings("r1", list)])
        .on_prompt("hold", vec![Step::WaitFor("hold".into())])
        .on_prompt("*", then)
}

/// A session whose review handed `list` over, and the card's place.
fn reviewed_with(cx: &mut TestAppContext, script: Script) -> (Opened, SessionId, usize) {
    let o = open_with(cx, script, "", files);
    let id = start(cx, &o, "/code-review");
    wait_idle(cx, &o, &id);
    let ix = card_ix(cx, &o, &id);
    (o, id, ix)
}

fn card_ix(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
    index_of(cx, o, id, |e| matches!(e, Entry::CodeReview(_)))
}

fn reviewed(cx: &mut TestAppContext, list: Value) -> (Opened, SessionId, usize) {
    reviewed_with(cx, review_of(list, vec![Step::say("", &["I could not."])]))
}

fn prompts(log: &Script) -> Vec<String> {
    log.calls()
        .iter()
        .filter_map(|c| c.strip_prefix("session/prompt:").map(str::to_owned))
        .collect()
}

/// `secondary-` is Cmd on macOS and Ctrl elsewhere.
fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    let main = if cfg!(target_os = "macos") {
        "cmd-"
    } else {
        "ctrl-"
    };
    let key = &key.replace("secondary-", main);
    with(cx, o.window, |w, cx| w.press(key, cx));
    cx.run_until_parked();
}

/// The states in the review's order.
fn states(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Rc<Vec<State>> {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let s = agents.read(cx).session(id).unwrap();
        let (_, review) = s.reviews().next_back().unwrap();
        s.finding_states(review)
    })
}

fn draft(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let s = agents.read(cx).session(id).unwrap();
        s.composer.read(cx).value().to_string()
    })
}

fn users(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
    let entries = entries(cx, o, id);
    entries
        .iter()
        .filter(|e| matches!(e, Entry::User { .. }))
        .count()
}

/// The part of the card's finding `id`.
fn part(name: &str, ix: usize, id: u32) -> String {
    format!("finding-{name}-{ix}-{id}")
}

/// A row's box shows while the mouse is over the row.
fn tick(cx: &mut TestAppContext, o: &Opened, ix: usize, id: u32) {
    let head = part("head", ix, id);
    with(cx, o.window, |w, cx| w.hover(head, cx));
    cx.run_until_parked();
    click(cx, o.window, &part("tick", ix, id));
}

/// Scrolls the chat to the card's first row.
fn to_card(cx: &mut TestAppContext, o: &Opened, id: &SessionId, ix: usize) {
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let list = &a.session(id).unwrap().list;
            list.pause_following_tail();
            list.scroll_to(gpui_kit::ListOffset {
                item_ix: ix,
                offset_in_item: gpui_kit::px(0.),
            });
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn edit(call: &str, path: &Path, text: &str) -> Step {
    Step::EditBehindBack {
        tool_call: call.into(),
        path: path.into(),
        text: text.into(),
    }
}

/// Serves the sessions started from now on with `script`.
fn serve(cx: &mut TestAppContext, o: &Opened, script: Script) {
    crate::agent_sessions::window_tests::fake_agent(cx, o, script);
}

fn chat(cx: &mut TestAppContext, o: &Opened) {
    let shell = o.shell.clone();
    cx.update(|cx| shell.update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx)));
    cx.run_until_parked();
}

// User Story 1

#[gpui_kit::test]
fn a_review_is_one_card_by_severity(cx: &mut TestAppContext) {
    let (o, id, ix) = reviewed(cx, four());
    let entries = entries(cx, &o, &id);
    let cards = entries.iter().filter(|e| matches!(e, Entry::CodeReview(_)));
    assert_eq!(cards.count(), 1);
    assert!(!entries.iter().any(|e| matches!(e, Entry::Tool(_))));
    assert_eq!(
        label(cx, o.window, &format!("review-counts-{ix}")),
        "4 findings \u{b7} 1 important, 1 minor, 1 older, 1 without a level"
    );
    // The names say the level and the state in words; the order is by level.
    let names = [
        (3, "Counts twice, Important, src/a.txt:5, Open"),
        (2, "Unclear name, Minor, src/a.txt:9, Open"),
        (1, "Was there, Older, b.txt:7, Open"),
        (0, "No level, b.txt, Open"),
    ];
    let mut above = None;
    for (one, name) in names {
        let row = format!("finding-{ix}-{one}");
        assert_eq!(label(cx, o.window, &row), name);
        let top = with(cx, o.window, |w, _| w.find(row).bounds().top());
        assert!(above.is_none_or(|a| a < top), "{name}");
        above = Some(top);
    }
    // A row opens and closes with a click.
    assert!(!present(cx, o.window, &part("body", ix, 3)));
    click(cx, o.window, &part("head", ix, 3));
    assert!(present(cx, o.window, &part("body", ix, 3)));
    click(cx, o.window, &part("head", ix, 3));
    assert!(!present(cx, o.window, &part("body", ix, 3)));
    // The place opens the file at its line, and not the row.
    click(cx, o.window, &part("place", ix, 3));
    let active = cx.update(|cx| {
        let shell = o.shell.read(cx);
        let crate::CenterTab::File(doc) = shell.center else {
            return None;
        };
        Some(shell.editors.read(cx).doc(doc)?.key.clone())
    });
    assert_eq!(active, Some(o.proj().join("src/a.txt")));
    chat(cx, &o);
    assert!(!present(cx, o.window, &part("body", ix, 3)));
}

#[gpui_kit::test]
fn a_place_outside_the_folders_is_no_link(cx: &mut TestAppContext) {
    let (o, _, ix) = reviewed(cx, json!([finding("../out.txt", 1, "nit", "Out")]));
    click(cx, o.window, &part("place", ix, 0));
    // The click is the row's.
    assert!(present(cx, o.window, &part("body", ix, 0)));
    assert!(!present(cx, o.window, &part("show", ix, 0)));
}

#[gpui_kit::test]
fn no_findings_and_what_could_not_be_read_are_said(cx: &mut TestAppContext) {
    let (o, _, ix) = reviewed(cx, json!([]));
    assert_eq!(
        label(cx, o.window, &format!("review-none-{ix}")),
        "No findings."
    );
    let note = label(cx, o.window, &format!("review-none-note-{ix}"));
    assert!(
        note.ends_with("does not prove the code is right."),
        "{note}"
    );
    assert!(!present(cx, o.window, &format!("review-fix-{ix}")));

    let (o, _, ix) = reviewed(cx, json!([finding("b.txt", 1, "nit", "One"), 7, 8]));
    assert_eq!(
        label(cx, o.window, &format!("review-unreadable-{ix}")),
        "2 findings could not be shown"
    );
}

#[gpui_kit::test]
fn show_more_keeps_the_position(cx: &mut TestAppContext) {
    let (o, _, ix) = reviewed(cx, many(30));
    assert!(present(cx, o.window, &format!("finding-{ix}-5")));
    assert!(!present(cx, o.window, &format!("finding-{ix}-6")));
    let more = format!("review-more-{ix}");
    assert_eq!(label(cx, o.window, &more), "Show 24 more");
    let top = |cx: &mut TestAppContext| {
        with(cx, o.window, |w, _| {
            w.find(format!("finding-{ix}-5")).bounds().top()
        })
    };
    let before = top(cx);
    click(cx, o.window, &more);
    assert_eq!(top(cx), before);
    assert!(!present(cx, o.window, &more));
    assert!(present(cx, o.window, &format!("finding-{ix}-6")));
}

#[gpui_kit::test]
fn a_stopped_review_can_be_run_again(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "/code-review high",
        vec![Step::say("", &["Looking"]), Step::WaitCancel],
    );
    let o = open_with(cx, script.clone(), "", files);
    let id = start(cx, &o, "/code-review high");
    wait_until(cx, "the reply", |cx| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::Agent { .. }))
    });
    let agents = agents(cx, &o);
    cx.update(|cx| agents.read(cx).cancel(&id));
    wait_idle(cx, &o, &id);
    let ix = card_ix(cx, &o, &id);
    let said = label(cx, o.window, &format!("review-ended-{ix}"));
    assert!(said.starts_with("Stopped by you after "), "{said}");
    // Said once.
    let stopped = index_of(cx, &o, &id, |e| {
        matches!(e, Entry::Notice(coris_agent::Notice::Stopped))
    });
    let entries = entries(cx, &o, &id);
    assert!(crate::review_card::says_stopped(&entries, stopped));

    let again = format!("review-again-{ix}");
    focus_composer(cx, &o, &id);
    type_task(cx, o.window, "half a thought");
    click(cx, o.window, &again);
    assert_eq!(draft(cx, &o, &id), "half a thought");
    let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
    with(cx, o.window, |w, cx| {
        composer.update(cx, |c, cx| c.set_value("", w, cx))
    });
    cx.run_until_parked();
    click(cx, o.window, &again);
    assert_eq!(draft(cx, &o, &id).trim(), "/code-review high");
    assert_eq!(prompts(&script), ["/code-review high"]);
}

#[gpui_kit::test]
fn a_failed_review_says_why(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "/code-review",
        vec![Step::say("", &["Looking"]), Step::Exit(1)],
    );
    let o = open_with(cx, script, "", files);
    let id = start(cx, &o, "/code-review");
    wait_until(cx, "the card", |cx| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::CodeReview(_)))
    });
    let ix = card_ix(cx, &o, &id);
    assert_eq!(
        label(cx, o.window, &format!("review-ended-{ix}")),
        "Did not finish"
    );
    assert!(!label(cx, o.window, &format!("review-reason-{ix}")).is_empty());
}

#[gpui_kit::test]
fn a_narrow_card_puts_its_buttons_under_each_other(cx: &mut TestAppContext) {
    let long = "src/a/very/long/path/of/folders/that/does/not/fit/in/the/card/file.txt";
    let list = json!([finding(
        long,
        5,
        "important",
        "Counts twice and says so in many words"
    )]);
    let (o, _, ix) = reviewed(cx, list);
    click(cx, o.window, &part("head", ix, 0));
    let bounds =
        |cx: &mut TestAppContext, name: String| with(cx, o.window, |w, _| w.find(name).bounds());
    let wide = bounds(cx, format!("review-{ix}")).size.width;
    let side = |cx: &mut TestAppContext| {
        let fix = bounds(cx, part("fix", ix, 0));
        let dismiss = bounds(cx, part("dismiss", ix, 0));
        fix.top() == dismiss.top()
    };
    assert!(side(cx));
    let window = with(cx, o.window, |w, _| w.viewport_size());
    let less = wide - gpui_kit::px(340.);
    cx.simulate_window_resize(
        o.window.into(),
        gpui_kit::size(window.width - less, window.height),
    );
    cx.run_until_parked();
    let card = bounds(cx, format!("review-{ix}"));
    assert!(
        card.size.width < gpui_kit::px(theme::REVIEW_NARROW),
        "{card:?}"
    );
    assert!(!side(cx));
    for name in [
        part("place", ix, 0),
        part("body", ix, 0),
        part("fix", ix, 0),
    ] {
        let at = bounds(cx, name.clone());
        assert!(
            at.left() >= card.left() && at.right() <= card.right(),
            "{name}"
        );
    }
    // The whole path is still said.
    assert_eq!(
        label(cx, o.window, &part("place", ix, 0)),
        format!("{long}:5")
    );
}

/// US6: what names files in prose is an ordinary message.
#[gpui_kit::test]
fn prose_gives_no_card(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "/review",
        vec![Step::say(
            "",
            &["[P1] Counts twice — src/a.txt:5\n\nb.txt:7 is older."],
        )],
    );
    let o = open_with(cx, script, "", |proj| {
        files(proj);
        repo(proj);
        write(
            proj,
            "src/a.txt",
            &code().replace("line 5\n", "line five\n"),
        );
    });
    let id = start(cx, &o, "/review");
    wait_idle(cx, &o, &id);
    let entries = entries(cx, &o, &id);
    assert!(entries.iter().any(|e| matches!(e, Entry::Agent { .. })));
    assert!(!entries.iter().any(|e| matches!(e, Entry::CodeReview(_))));
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| {
        let s = agents.read(cx).session(&id).unwrap();
        s.reviews().next().is_none()
    }));
}

// User Story 2

#[gpui_kit::test]
fn fix_this_sends_one_finding_and_queues_while_busy(cx: &mut TestAppContext) {
    let script = review_of(four(), vec![Step::say("", &["I could not."])]);
    let (o, id, ix) = reviewed_with(cx, script.clone());
    focus_composer(cx, &o, &id);
    type_task(cx, o.window, "half a thought");
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("fix", ix, 3));
    wait_idle(cx, &o, &id);
    let sent = prompts(&script);
    assert_eq!(
        sent[1..],
        [
            "Fix this finding of the code review.\n\nsrc/a.txt:5 \u{2014} Counts twice\n\n\
          Counts twice. More of it.\n\nWhen it goes wrong: Called twice"
        ]
    );
    assert_eq!(draft(cx, &o, &id), "half a thought");
    assert_eq!(
        label(cx, o.window, &part("state", ix, 3)),
        "Could not fix \u{b7} \u{201c}I could not.\u{201d}"
    );

    // While the agent works it waits; the row leads to it, and taking it
    // out opens the finding again.
    let agents = agents(cx, &o);
    let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
    with(cx, o.window, |w, cx| {
        composer.update(cx, |c, cx| c.set_value("", w, cx))
    });
    send(cx, &o, &id, "hold");
    wait_until(cx, "the turn", |_| {
        prompts(&script).last().is_some_and(|p| p == "hold")
    });
    click(cx, o.window, &part("head", ix, 2));
    click(cx, o.window, &part("fix", ix, 2));
    assert_eq!(label(cx, o.window, &part("state", ix, 2)), "Queued");
    assert!(!present(cx, o.window, &part("fix", ix, 2)));
    assert!(!present(cx, o.window, &part("dismiss", ix, 2)));
    assert!(!present(cx, o.window, &part("tick", ix, 2)));
    click(cx, o.window, &part("queue", ix, 2));
    let shown = |cx: &mut TestAppContext| {
        cx.update(|cx| agents.read(cx).session(&id).unwrap().review_views.shown_row)
    };
    assert!(shown(cx).is_some());
    cx.executor()
        .advance_clock(Duration::from_millis(theme::COPY_CHECK_MS + 1));
    cx.run_until_parked();
    assert_eq!(shown(cx), None);
    // Taken back into the message box it still belongs to the finding.
    click(cx, o.window, "queue-text-0");
    assert_eq!(states(cx, &o, &id)[1], State::Queued);
    focus_composer(cx, &o, &id);
    press(cx, &o, "secondary-a");
    press(cx, &o, "backspace");
    assert_eq!(draft(cx, &o, &id), "");
    assert_eq!(states(cx, &o, &id)[1], State::Open(None));
    click(cx, o.window, &part("fix", ix, 2));
    click(cx, o.window, "queue-remove-0");
    assert_eq!(states(cx, &o, &id)[1], State::Open(None));
    script.release("hold");
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&script).len(), 3);
}

#[gpui_kit::test]
fn ticked_findings_go_out_as_one_message(cx: &mut TestAppContext) {
    let script = review_of(
        four(),
        vec![
            Step::WaitFor("fix".into()),
            Step::say("", &["I could not."]),
        ],
    );
    let (o, id, ix) = reviewed_with(cx, script.clone());
    let selected = format!("review-selected-{ix}");
    assert_eq!(label(cx, o.window, &selected), "None selected");
    click(cx, o.window, &format!("review-fix-{ix}"));
    assert_eq!(prompts(&script).len(), 1);
    click(cx, o.window, &format!("review-important-{ix}"));
    assert_eq!(label(cx, o.window, &selected), "1 selected");
    tick(cx, &o, ix, 1);
    assert_eq!(
        label(cx, o.window, &format!("review-fix-{ix}")),
        "Fix 2 Selected"
    );
    // A tick does not open the row.
    assert!(!present(cx, o.window, &part("body", ix, 1)));
    click(cx, o.window, &format!("review-fix-{ix}"));
    wait_until(cx, "the message", |cx| {
        states(cx, &o, &id)[0] == State::Fixing && prompts(&script).len() == 2
    });
    assert_eq!(users(cx, &o, &id), 2);
    let sent = prompts(&script).remove(1);
    assert!(sent.starts_with("Fix these 2 findings"), "{sent}");
    assert!(
        sent.contains("1. src/a.txt:5") && sent.contains("2. b.txt:7"),
        "{sent}"
    );
    assert!(!sent.contains("Unclear name") && !sent.contains("No level"));
    assert_eq!(label(cx, o.window, &selected), "None selected");
    assert_eq!(label(cx, o.window, &part("state", ix, 3)), "Fixing");
    assert!(!present(cx, o.window, &part("tick", ix, 3)));
    script.release("fix");
    wait_idle(cx, &o, &id);
}

#[gpui_kit::test]
fn dismiss_sends_nothing_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let script = review_of(four(), vec![]);
    let (o, id, ix) = reviewed_with(cx, script.clone());
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("dismiss", ix, 3));
    assert_eq!(label(cx, o.window, &part("state", ix, 3)), "Dismissed");
    assert!(!present(cx, o.window, &part("tick", ix, 3)));
    assert_eq!(
        label(cx, o.window, &format!("review-counts-{ix}")),
        "4 findings \u{b7} 3 open, 1 dismissed"
    );
    let top = |cx: &mut TestAppContext, one: u32| {
        with(cx, o.window, |w, _| {
            w.find(format!("finding-{ix}-{one}")).bounds().top()
        })
    };
    assert!(top(cx, 3) > top(cx, 0), "it goes last");
    click(cx, o.window, &part("undo", ix, 3));
    assert_eq!(states(cx, &o, &id)[0], State::Open(None));
    assert!(top(cx, 3) < top(cx, 0));
    assert_eq!(prompts(&script).len(), 1);
}

#[gpui_kit::test]
fn every_key_of_the_card(cx: &mut TestAppContext) {
    let script = review_of(four(), vec![Step::say("", &["I could not."])]);
    let (o, id, ix) = reviewed_with(cx, script.clone());
    let agents = agents(cx, &o);
    let current = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = agents.read(cx).session(&id).unwrap();
            s.review_views.card("r1").current
        })
    };
    // None of them acts in the message box.
    focus_composer(cx, &o, &id);
    type_task(cx, o.window, "x");
    for key in ["down", "space", "delete", "backspace", "backspace"] {
        press(cx, &o, key);
    }
    assert_eq!(current(cx), None);
    assert!(states(cx, &o, &id).iter().all(|s| *s == State::Open(None)));
    assert_eq!(users(cx, &o, &id), 1);

    let focus = cx.update(|cx| {
        let s = agents.read(cx).session(&id).unwrap();
        s.review_views.focus("r1", cx)
    });
    with(cx, o.window, |w, cx| w.focus(&focus, cx));
    cx.run_until_parked();
    press(cx, &o, "down");
    assert_eq!(current(cx), Some(3));
    press(cx, &o, "down");
    assert_eq!(current(cx), Some(2));
    press(cx, &o, "up");
    press(cx, &o, "up");
    assert_eq!(current(cx), Some(3));
    press(cx, &o, "enter");
    assert!(present(cx, o.window, &part("body", ix, 3)));
    press(cx, &o, "enter");
    assert!(!present(cx, o.window, &part("body", ix, 3)));
    press(cx, &o, "space");
    let selected = format!("review-selected-{ix}");
    assert_eq!(label(cx, o.window, &selected), "1 selected");
    press(cx, &o, "escape");
    assert_eq!(label(cx, o.window, &selected), "None selected");
    // The next row gets the keys once this one is dismissed.
    press(cx, &o, "delete");
    assert_eq!(states(cx, &o, &id)[0], State::Dismissed);
    assert_eq!(current(cx), Some(2));
    press(cx, &o, "backspace");
    assert_eq!(states(cx, &o, &id)[1], State::Dismissed);
    press(cx, &o, "secondary-z");
    press(cx, &o, "secondary-z");
    assert_eq!(
        states(cx, &o, &id)[..2],
        [State::Open(None), State::Open(None)]
    );
    assert_eq!(current(cx), Some(3));
    press(cx, &o, "secondary-enter");
    wait_idle(cx, &o, &id);
    let sent = prompts(&script);
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains("Counts twice"));
}

// Saving (T013, T017)

#[gpui_kit::test]
fn a_card_and_its_states_are_there_after_a_restart(cx: &mut TestAppContext) {
    let (o, id, ix) = reviewed(cx, four());
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("fix", ix, 3));
    wait_idle(cx, &o, &id);
    click(cx, o.window, &part("head", ix, 2));
    click(cx, o.window, &part("dismiss", ix, 2));
    let before = states(cx, &o, &id);
    let names: Vec<String> = (0..4)
        .map(|one| label(cx, o.window, &format!("finding-{ix}-{one}")))
        .collect();
    forget_sessions(cx, &o);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    click(cx, o.window, &format!("session-{}", id.0));
    assert_eq!(states(cx, &o, &id), before);
    for (one, name) in names.iter().enumerate() {
        assert_eq!(&label(cx, o.window, &format!("finding-{ix}-{one}")), name);
    }
    click(cx, o.window, &part("undo", ix, 2));
    assert_eq!(states(cx, &o, &id)[1], State::Open(None));
}

#[gpui_kit::test]
fn a_message_that_did_not_go_out_leaves_the_finding(cx: &mut TestAppContext) {
    let script = review_of(four(), vec![Step::RefusePrompt("no".into())]);
    let (o, id, ix) = reviewed_with(cx, script.clone());
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("fix", ix, 3));
    wait_until(cx, "the refusal", |cx| {
        prompts(&script).len() == 2 && states(cx, &o, &id)[0] != State::Fixing
    });
    wait_idle(cx, &o, &id);
    assert_eq!(states(cx, &o, &id)[0], State::Open(None));
}

/// The copy before Clear keeps the card with its states.
#[gpui_kit::test]
fn clear_moves_the_card_to_the_copy(cx: &mut TestAppContext) {
    let (o, id, ix) = reviewed(cx, four());
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("dismiss", ix, 3));
    send(cx, &o, &id, "/clear");
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "an empty transcript", |cx| {
        entries(cx, &o, &id).is_empty()
    });
    let agents = agents(cx, &o);
    cx.update(|cx| {
        let agents = agents.read(cx);
        assert!(agents.session(&id).unwrap().findings.is_empty());
        let mut all = agents.sessions().iter();
        let copy = all.find(|s| s.info.read_only).unwrap();
        let (_, review) = copy.reviews().next().unwrap();
        assert_eq!(copy.finding_states(review)[0], State::Dismissed);
    });
}

/// A review and a fix of it, by an agent that can fork and rewind; the place
/// of the message that asked for the fix.
fn fixed(cx: &mut TestAppContext, settings: &str) -> (Opened, SessionId, usize) {
    let after = |o: &Opened| {
        let mut script = fix_script(o)
            .caps(false, false, true, true, false)
            .echo_ids(true)
            .supports_load(true, Vec::new());
        script.rewind = true;
        script
    };
    let o = open_with(cx, Script::new(), settings, |proj| {
        files(proj);
        repo(proj);
    });
    let (o, id, ix, _) = review_in(cx, o, after);
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("fix", ix, 3));
    wait_idle(cx, &o, &id);
    assert!(matches!(states(cx, &o, &id)[0], State::Changed { .. }));
    let asked = |e: &Entry| {
        matches!(e, Entry::User { message, checkpoint: Some(_), fork_cursor: Some(_), .. }
            if !message.findings.is_empty())
    };
    wait_until(cx, "the checkpoint", |cx| {
        entries(cx, &o, &id).iter().any(asked)
    });
    let ask = index_of(cx, &o, &id, asked);
    (o, id, ask)
}

#[gpui_kit::test]
fn a_restored_checkpoint_opens_the_finding_again(cx: &mut TestAppContext) {
    let (o, id, ask) = fixed(cx, "");
    click(cx, o.window, &format!("restore-checkpoint-{ask}"));
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-restore-conversation")
    });
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the cut", |cx| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::Restore(_)))
    });
    cx.run_until_parked();
    assert_eq!(states(cx, &o, &id)[0], State::Open(None));
}

#[gpui_kit::test]
fn a_fork_takes_the_card_with_its_states(cx: &mut TestAppContext) {
    let trees = tempfile::tempdir().unwrap();
    let settings = format!(
        r#""sessions": {{ "worktree_location": {} }}"#,
        Value::from(trees.path().display().to_string())
    );
    let (o, id, ask) = fixed(cx, &settings);
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    let more = |e: &Entry| {
        matches!(e, Entry::User { message, checkpoint: Some(_), fork_cursor: Some(_), .. }
            if message.text == "more")
    };
    wait_until(cx, "the cursor", |cx| entries(cx, &o, &id).iter().any(more));
    let at = index_of(cx, &o, &id, more);
    assert!(at > ask);
    let before = states(cx, &o, &id);
    click(cx, o.window, &format!("fork-message-{at}"));
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-fork-name")
    });
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the fork", |cx| selected(cx, &o) != id);
    let fork = selected(cx, &o);
    wait_idle(cx, &o, &fork);
    assert_eq!(states(cx, &o, &fork), before);
}

// User Story 3

/// Finding 3 is in `src/a.txt`, 1 in `b.txt`.
fn fix_script(o: &Opened) -> Script {
    let after = code()
        .replace("line 5\n", "line five\nand more\n")
        .replace("line 18\n", "line eighteen\n");
    review_of(
        four(),
        vec![
            edit("e1", &o.proj().join("src/a.txt"), &after),
            Step::say("", &["Done.\n\nThe other needs a decision."]),
        ],
    )
}

fn reviewed_late(
    cx: &mut TestAppContext,
    script: impl FnOnce(&Opened) -> Script,
    setup: impl FnOnce(&Path),
) -> (Opened, SessionId, usize, Script) {
    let o = open_with(cx, Script::new(), "", |proj| {
        files(proj);
        setup(proj);
    });
    review_in(cx, o, script)
}

/// Starts the review in the folder of `o`.
fn review_in(
    cx: &mut TestAppContext,
    o: Opened,
    script: impl FnOnce(&Opened) -> Script,
) -> (Opened, SessionId, usize, Script) {
    let script = script(&o);
    serve(cx, &o, script.clone());
    let id = start(cx, &o, "/code-review");
    wait_idle(cx, &o, &id);
    let ix = card_ix(cx, &o, &id);
    (o, id, ix, script)
}

#[gpui_kit::test]
fn the_card_says_what_became_of_each(cx: &mut TestAppContext) {
    let (o, id, ix, _) = reviewed_late(cx, fix_script, |_| {});
    tick(cx, &o, ix, 3);
    tick(cx, &o, ix, 1);
    click(cx, o.window, &format!("review-fix-{ix}"));
    wait_idle(cx, &o, &id);
    assert_eq!(
        label(cx, o.window, &part("state", ix, 3)),
        "Changed +3 \u{2212}2"
    );
    assert_eq!(
        label(cx, o.window, &part("state", ix, 1)),
        "No edit to this file"
    );
    assert_eq!(
        label(cx, o.window, &format!("review-counts-{ix}")),
        "4 findings \u{b7} 2 open, 1 changed, 1 no edit"
    );
    // The agent's edit moved another one.
    settle(cx);
    assert_eq!(label(cx, o.window, &part("place", ix, 2)), "src/a.txt:10");
    assert!(!present(cx, o.window, &part("retry", ix, 3)));
    assert!(present(cx, o.window, &part("retry", ix, 1)));

    // Review opens at the change, which names the finding.
    to_card(cx, &o, &id, ix);
    click(cx, o.window, &part("review", ix, 3));
    assert_eq!(label(cx, o.window, "review-for-0"), "For: Counts twice");
    click(cx, o.window, "review-reject-all");
    chat(cx, &o);
    assert_eq!(
        label(cx, o.window, &part("state", ix, 3)),
        "Open \u{b7} its fix was rejected"
    );
    assert!(present(cx, o.window, &part("tick", ix, 3)));
}

#[gpui_kit::test]
fn a_change_coris_did_not_see_is_said_as_such(cx: &mut TestAppContext) {
    let (o, id, ix, script) = reviewed_late(
        cx,
        |_| {
            review_of(
                four(),
                vec![
                    Step::say("", &["Running a command."]),
                    Step::WaitFor("shell".into()),
                ],
            )
        },
        |_| {},
    );
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("fix", ix, 3));
    wait_until(cx, "the turn", |cx| states(cx, &o, &id)[0] == State::Fixing);
    wait_until(cx, "the prompt", |_| prompts(&script).len() == 2);
    write(
        &o.proj(),
        "src/a.txt",
        &code().replace("line 9\n", "nine\n"),
    );
    script.release("shell");
    wait_idle(cx, &o, &id);
    assert_eq!(states(cx, &o, &id)[0], State::FileChanged);
    assert!(!present(cx, o.window, &part("review", ix, 3)));
    assert!(present(cx, o.window, &part("shown", ix, 3)));
    assert!(present(cx, o.window, &part("retry", ix, 3)));
    // It stays fixable, and the message says that the code is not the same.
    click(cx, o.window, &part("retry", ix, 3));
    wait_until(cx, "the second fix", |_| prompts(&script).len() == 3);
    let sent = prompts(&script).pop().unwrap();
    assert!(
        sent.ends_with("The code has changed since the review."),
        "{sent}"
    );
}

/// US3.4: one file, two turns, two findings.
#[gpui_kit::test]
fn review_opens_at_the_turns_change_and_keep_undo_reject_show(cx: &mut TestAppContext) {
    let (o, id, ix, _) = reviewed_late(cx, fix_script, |_| {});
    tick(cx, &o, ix, 3);
    tick(cx, &o, ix, 2);
    click(cx, o.window, &format!("review-fix-{ix}"));
    wait_idle(cx, &o, &id);
    let changed = State::Changed {
        added: 3,
        removed: 2,
    };
    assert_eq!(states(cx, &o, &id)[..2], [changed.clone(), changed.clone()]);
    click(cx, o.window, &part("review", ix, 2));
    assert_eq!(label(cx, o.window, "review-for-0"), "For 2 findings");
    assert!(present(cx, o.window, "review-for-1"));
    click(cx, o.window, "review-reject-0");
    let one = State::Changed {
        added: 1,
        removed: 1,
    };
    assert_eq!(states(cx, &o, &id)[0], one);
    click(cx, o.window, "review-undo-0");
    assert_eq!(states(cx, &o, &id)[0], changed);
    click(cx, o.window, "review-keep-all");
    assert_eq!(states(cx, &o, &id)[0], changed);
}

// User Story 5

fn settle(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(EDIT_REST * 2);
    cx.run_until_parked();
}

/// The files at `paths` changed on disk, as the watcher says it.
fn touched(cx: &mut TestAppContext, o: &Opened, paths: &[&str]) {
    let paths: Vec<PathBuf> = paths.iter().map(|p| o.proj().join(p)).collect();
    let shell = o.shell.clone();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.findings_touched(|p| paths.iter().any(|t| t == p), Duration::ZERO, cx)
        })
    });
    settle(cx);
}

#[gpui_kit::test]
fn findings_follow_their_lines(cx: &mut TestAppContext) {
    let list = json!([
        finding("src/a.txt", 5, "important", "Moves"),
        finding("b.txt", 7, "important", "Goes"),
        finding("c.txt", 7, "important", "File goes"),
    ]);
    let script = review_of(list, vec![Step::say("", &["I could not."])]);
    let (o, id, ix) = reviewed_with(cx, script.clone());
    assert!(!present(cx, o.window, &format!("review-changed-{ix}")));
    write(
        &o.proj(),
        "src/a.txt",
        &format!("{}{}", "new\n".repeat(5), code()),
    );
    write(&o.proj(), "b.txt", &code().replace("line 7\n", ""));
    std::fs::remove_file(o.proj().join("c.txt")).unwrap();
    touched(cx, &o, &["src/a.txt", "b.txt", "c.txt"]);
    let moved = |cx: &mut TestAppContext, one| label(cx, o.window, &part("moved", ix, one));
    assert_eq!(moved(cx, 0), "was line 5");
    assert_eq!(label(cx, o.window, &part("place", ix, 0)), "src/a.txt:10");
    assert_eq!(moved(cx, 1), "these lines are gone");
    assert_eq!(moved(cx, 2), "the file is gone");
    assert!(present(cx, o.window, &format!("review-changed-{ix}")));
    // Without a file there is only Dismiss.
    click(cx, o.window, &part("head", ix, 2));
    for gone in ["fix", "show", "tick"] {
        assert!(!present(cx, o.window, &part(gone, ix, 2)), "{gone}");
    }
    assert!(present(cx, o.window, &part("dismiss", ix, 2)));
    // Review again fills the message box and sends nothing.
    click(cx, o.window, &format!("review-again-{ix}"));
    assert_eq!(draft(cx, &o, &id).trim(), "/code-review");
    assert_eq!(prompts(&script).len(), 1);
    // The fix names the line of now.
    click(cx, o.window, &part("head", ix, 0));
    click(cx, o.window, &part("fix", ix, 0));
    wait_idle(cx, &o, &id);
    let sent = prompts(&script).pop().unwrap();
    assert!(sent.contains("src/a.txt:10 \u{2014} Moves"), "{sent}");
    assert!(sent.ends_with("The code has changed since the review."));
}

#[gpui_kit::test]
fn an_open_editors_text_comes_before_the_disks(cx: &mut TestAppContext) {
    let (o, _, ix) = reviewed(cx, json!([finding("src/a.txt", 15, "nit", "Moves")]));
    click(cx, o.window, &part("place", ix, 0));
    // The cursor is at the finding's line.
    for _ in 0..10 {
        press(cx, &o, "up");
    }
    type_task(cx, o.window, "above\nit\n");
    settle(cx);
    chat(cx, &o);
    assert_eq!(label(cx, o.window, &part("place", ix, 0)), "src/a.txt:17");
    assert_eq!(
        std::fs::read_to_string(o.proj().join("src/a.txt")).unwrap(),
        code()
    );
}

#[gpui_kit::test]
fn a_second_review_folds_the_first(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("/code-review", vec![Step::findings("r1", four())])
        .on_prompt("/code-review low", vec![Step::findings("r2", json!([]))]);
    let (o, id, ix) = reviewed_with(cx, script);
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("dismiss", ix, 3));
    send(cx, &o, &id, "/code-review low");
    wait_idle(cx, &o, &id);
    let folded = format!("review-folded-{ix}");
    let said = label(cx, o.window, &folded);
    assert!(said.starts_with("Code review \u{b7} "), "{said}");
    assert!(
        said.ends_with("4 findings \u{b7} 3 open, 1 dismissed"),
        "{said}"
    );
    click(cx, o.window, &folded);
    assert!(!present(cx, o.window, &folded));
    assert_eq!(label(cx, o.window, &part("state", ix, 3)), "Dismissed");
}

// User Story 4

/// A repository where `src/a.txt` and `b.txt` are changed at the lines of
/// their findings, and `c.txt` is not.
fn changed_repo(proj: &Path) {
    repo(proj);
    write(proj, "src/a.txt", &changed_a());
    write(proj, "b.txt", &code().replace("line 7\n", "line seven\n"));
}

fn changed_a() -> String {
    code()
        .replace("line 5\n", "line five\n")
        .replace("line 18\n", "line eighteen\n")
}

/// 0 and 1 in `src/a.txt`, 2 in `b.txt`, 3 in no diff.
fn in_changes() -> Value {
    json!([
        finding("src/a.txt", 5, "important", "First"),
        finding("src/a.txt", 18, "nit", "Second"),
        finding("b.txt", 7, "nit", "Third"),
        finding("c.txt", 7, "nit", "Nowhere"),
    ])
}

fn in_repo(cx: &mut TestAppContext, list: Value) -> (Opened, SessionId, usize, Script) {
    let script = review_of(list, vec![Step::say("", &["I could not."])]);
    let (o, id, ix, script) = reviewed_late(cx, |_| script, changed_repo);
    wait_until(cx, "the repository", |cx| {
        cx.update(|cx| !o.shell.read(cx).git.read(cx).repos.is_empty())
    });
    touched(cx, &o, &["src/a.txt", "b.txt", "c.txt"]);
    (o, id, ix, script)
}

fn mark(name: &str, id: u32) -> String {
    format!("mark-{name}-r1-{id}")
}

fn diff_path(cx: &mut TestAppContext, o: &Opened) -> Option<PathBuf> {
    cx.update(|cx| {
        let shell = o.shell.read(cx);
        let crate::CenterTab::Diff(tab) = shell.center else {
            return None;
        };
        let tab = shell.diffs.read(cx).tab(tab)?;
        Some(tab.data.diffs.first()?.path.clone())
    })
}

#[gpui_kit::test]
fn findings_stand_beside_their_lines_in_a_changes_diff(cx: &mut TestAppContext) {
    let (o, id, ix, script) = in_repo(cx, in_changes());
    click(cx, o.window, &part("head", ix, 0));
    click(cx, o.window, &part("show", ix, 0));
    wait_until(cx, "the diff", |cx| present(cx, o.window, &mark("card", 0)));
    assert_eq!(diff_path(cx, &o), Some("src/a.txt".into()));
    assert_eq!(label(cx, o.window, &mark("title", 0)), "First");
    // An important one is open, the others are folded; none of another file.
    let folded = label(cx, o.window, &mark("folded", 1));
    assert_eq!(folded, "Code review, Minor: Second");
    assert!(!present(cx, o.window, &mark("folded", 2)));
    click(cx, o.window, &mark("folded", 1));
    assert!(present(cx, o.window, &mark("card", 1)));
    click(cx, o.window, &mark("header", 1));
    assert!(!present(cx, o.window, &mark("card", 1)));
    // Fix This from here.
    click(cx, o.window, &mark("fix", 0));
    wait_idle(cx, &o, &id);
    assert!(prompts(&script)[1].contains("src/a.txt:5 \u{2014} First"));
    let said = label(cx, o.window, &mark("state", 0));
    assert!(said.starts_with("Could not fix"), "{said}");
    // Dismissed, it is gone from the diff.
    click(cx, o.window, &mark("dismiss", 0));
    assert!(!present(cx, o.window, &mark("card", 0)));
    assert!(!present(cx, o.window, &mark("folded", 0)));
    assert_eq!(states(cx, &o, &id)[0], State::Dismissed);
    // One in no diff opens its file.
    chat(cx, &o);
    to_card(cx, &o, &id, ix);
    click(cx, o.window, &part("head", ix, 3));
    click(cx, o.window, &part("show", ix, 3));
    let file = cx.update(|cx| matches!(o.shell.read(cx).center, crate::CenterTab::File(_)));
    assert!(file);
}

/// The diffs of a folder show the findings of the session it is asked in.
#[gpui_kit::test]
fn the_findings_of_another_session_are_not_there(cx: &mut TestAppContext) {
    let (o, id, ix, _) = in_repo(cx, in_changes());
    click(cx, o.window, &part("head", ix, 0));
    click(cx, o.window, &part("show", ix, 0));
    wait_until(cx, "the diff", |cx| present(cx, o.window, &mark("card", 0)));
    let other = start(cx, &o, "hold on");
    wait_idle(cx, &o, &other);
    assert_ne!(other, id);
    let diff = cx.update(|cx| {
        let shell = o.shell.read(cx);
        shell.diffs.read(cx).tabs().last().unwrap().id
    });
    let shell = o.shell.clone();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.select_center(crate::CenterTab::Diff(diff), cx)
        })
    });
    cx.run_until_parked();
    assert_eq!(diff_path(cx, &o), Some("src/a.txt".into()));
    assert!(!present(cx, o.window, &mark("card", 0)));
}

/// Two at one line, and one without a line above the file's first change.
#[gpui_kit::test]
fn two_at_one_line_and_one_without(cx: &mut TestAppContext) {
    let list = json!([
        finding("src/a.txt", 5, "important", "One"),
        finding("src/a.txt", 5, "nit", "Two"),
        { "file": "src/a.txt", "severity": "nit", "summary": "The file" },
    ]);
    let (o, _, ix, _) = in_repo(cx, list);
    click(cx, o.window, &part("head", ix, 0));
    click(cx, o.window, &part("show", ix, 0));
    wait_until(cx, "the diff", |cx| present(cx, o.window, &mark("card", 0)));
    assert!(present(cx, o.window, &mark("folded", 1)));
    let top = |cx: &mut TestAppContext, name: String| {
        with(cx, o.window, |w, _| w.find(name).bounds().top())
    };
    let line = top(cx, mark("folded", 1));
    assert!(top(cx, mark("folded", 2)) < line);
    assert!(top(cx, mark("card", 0)) > line);
    click(cx, o.window, &mark("folded", 2));
    // It has no line to comment on.
    assert!(present(cx, o.window, &mark("dismiss", 2)));
    assert!(!present(cx, o.window, &mark("comment", 2)));
}

/// The independent test: in the Review diff, beside a comment.
#[gpui_kit::test]
fn a_finding_and_a_comment_are_told_apart(cx: &mut TestAppContext) {
    let list = json!([
        finding("src/a.txt", 5, "important", "First"),
        finding("b.txt", 7, "important", "Other"),
    ]);
    let (o, id, _, script) = reviewed_late(
        cx,
        |o| {
            let path = o.proj().join("src/a.txt");
            Script::new()
                .on_prompt("write", vec![edit("e1", &path, &changed_a())])
                .on_prompt("/code-review low", vec![Step::findings("r1", list)])
                .on_prompt("/code-review", vec![Step::findings("r0", json!([]))])
                .on_prompt("*", vec![Step::say("", &["I could not."])])
        },
        |_| {},
    );
    send(cx, &o, &id, "write");
    wait_idle(cx, &o, &id);
    send(cx, &o, &id, "/code-review low");
    wait_idle(cx, &o, &id);
    settle(cx);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.open_review(&id, w, cx))
    });
    cx.run_until_parked();
    assert_eq!(label(cx, o.window, &mark("title", 0)), "First");
    assert!(!present(cx, o.window, &mark("card", 1)));
    click(cx, o.window, &mark("comment", 0));
    type_task(cx, o.window, "Not like this");
    click(cx, o.window, "comment-save");
    assert!(present(cx, o.window, "comment-1"));
    // Both stand at the line.
    assert!(present(cx, o.window, &mark("card", 0)));
    click(cx, o.window, &mark("fix", 0));
    wait_idle(cx, &o, &id);
    let sent = prompts(&script).pop().unwrap();
    assert!(sent.starts_with("Fix this finding"), "{sent}");
    assert!(!sent.contains("Not like this"));
}

#[gpui_kit::test]
fn walk_through_goes_over_the_files_and_back(cx: &mut TestAppContext) {
    let (o, id, ix, _) = in_repo(cx, in_changes());
    let walk = |cx: &mut TestAppContext, one: u32, place: &str| {
        wait_until(cx, "the finding", |cx| {
            present(cx, o.window, &mark("walk", one))
        });
        assert_eq!(label(cx, o.window, &mark("walk", one)), place);
    };
    click(cx, o.window, &format!("review-walk-{ix}"));
    walk(cx, 0, "1 of 3");
    // The first has none before it.
    click(cx, o.window, &mark("previous", 0));
    walk(cx, 0, "1 of 3");
    click(cx, o.window, &mark("next", 0));
    walk(cx, 1, "2 of 3");
    click(cx, o.window, &mark("next", 1));
    walk(cx, 2, "3 of 3");
    assert_eq!(diff_path(cx, &o), Some("b.txt".into()));
    click(cx, o.window, &mark("next", 2));
    walk(cx, 2, "3 of 3");
    chat(cx, &o);
    assert!(label(cx, o.window, &format!("review-counts-{ix}")).ends_with("1 is not in the diff"));
    // One dismissed on the way counts no more, and leads on.
    click(cx, o.window, &format!("review-walk-{ix}"));
    walk(cx, 0, "1 of 3");
    click(cx, o.window, &mark("next", 0));
    walk(cx, 1, "2 of 3");
    click(cx, o.window, &mark("dismiss", 1));
    assert!(present(cx, o.window, &mark("card", 1)));
    assert!(!present(cx, o.window, &mark("walk", 1)));
    click(cx, o.window, &mark("next", 1));
    walk(cx, 2, "2 of 2");
    click(cx, o.window, &mark("previous", 2));
    walk(cx, 0, "1 of 2");
    // It ends with its diff.
    let shell = o.shell.clone();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let crate::CenterTab::Diff(tab) = s.center else {
                panic!("no diff")
            };
            s.close_diff(tab, cx)
        })
    });
    cx.run_until_parked();
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| {
        agents
            .read(cx)
            .session(&id)
            .unwrap()
            .review_views
            .walk
            .is_none()
    }));
}

#[gpui_kit::test]
fn there_is_no_walk_without_a_finding_in_the_diff(cx: &mut TestAppContext) {
    let list = json!([finding("c.txt", 7, "important", "Nowhere")]);
    let (o, _, ix, _) = in_repo(cx, list);
    let walk = format!("review-walk-{ix}");
    assert!(present(cx, o.window, &walk));
    click(cx, o.window, &walk);
    assert_eq!(diff_path(cx, &o), None);
}

// SC-004

#[gpui_kit::test]
fn two_hundred_findings_build_only_the_shown_rows(cx: &mut TestAppContext) {
    let (o, id, ix) = reviewed(cx, many(200));
    let rows = |cx: &mut TestAppContext| {
        (0..200)
            .filter(|one| present(cx, o.window, &format!("finding-{ix}-{one}")))
            .count()
    };
    assert_eq!(rows(cx), 6);
    let before = states(cx, &o, &id);
    with(cx, o.window, |w, cx| w.render_frame(cx));
    assert!(Rc::ptr_eq(&before, &states(cx, &o, &id)));
    let agents = agents(cx, &o);
    let one = FindingRef {
        review: "r1".into(),
        finding: 0,
    };
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.dismiss_findings(&id, &one.review, &[one.finding], cx)
        })
    });
    assert!(!Rc::ptr_eq(&before, &states(cx, &o, &id)));
}
