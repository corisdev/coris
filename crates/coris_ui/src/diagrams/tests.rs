use std::cell::RefCell;

use coris_agent::testing::{Script, Step, claude_plan_options};
use coris_agent::{Change, Entry, PlanReview, Restore, ToolKind, ToolStatus};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Point, TestAppContext, point};

use super::*;
use crate::agent_sessions::window_tests::{
    agents, entries, forget_sessions, index_of, open_with, send, start, wait_idle, wait_until,
};
use crate::files::tests::{Opened, open_proj, write};
use crate::git_panel::tests::{click, label, present, with};

/// The jobs that were started and have not ended.
type Held = Rc<RefCell<Vec<(Job, oneshot::Sender<Answer>)>>>;

fn held(cx: &mut TestAppContext) -> (Entity<Diagrams>, Held) {
    crate::tests::setup(cx);
    held_jobs(cx)
}

fn held_jobs(cx: &mut TestAppContext) -> (Entity<Diagrams>, Held) {
    let jobs = Held::default();
    let into = jobs.clone();
    let draw: Draw = Rc::new(move |job, _| {
        let (tx, rx) = oneshot::channel();
        into.borrow_mut().push((job, tx));
        rx
    });
    (cx.update(|cx| cx.new(|_| Diagrams::new(draw))), jobs)
}

fn ask(cx: &mut TestAppContext, d: &Entity<Diagrams>, source: &str) -> Option<Answer> {
    let source = SharedString::from(source.to_owned());
    let answer = cx.update(|cx| d.update(cx, |d, cx| d.ask(&source, cx)));
    cx.run_until_parked();
    answer
}

fn sources(jobs: &Held) -> Vec<String> {
    let jobs = jobs.borrow();
    jobs.iter().map(|(job, _)| job.source.to_string()).collect()
}

/// Ends the drawing of `source`.
fn end(cx: &mut TestAppContext, jobs: &Held, source: &str) {
    let ix = sources(jobs).iter().position(|s| s == source).unwrap();
    let (_, tx) = jobs.borrow_mut().remove(ix);
    tx.send(Err(Refusal::unread())).ok();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_same_text_is_drawn_once_and_a_third_waits(cx: &mut TestAppContext) {
    let (d, jobs) = held(cx);
    for source in ["a", "a", "b", "c", "d", "c"] {
        assert!(ask(cx, &d, source).is_none());
    }
    assert_eq!(sources(&jobs), ["a", "b"]);
    // The last asked for goes first.
    end(cx, &jobs, "a");
    assert_eq!(sources(&jobs), ["b", "c"]);
    assert!(ask(cx, &d, "a").is_some());
    assert_eq!(sources(&jobs), ["b", "c"]);
}

#[gpui_kit::test]
fn what_no_frame_asks_for_is_forgotten(cx: &mut TestAppContext) {
    let (d, jobs) = held(cx);
    for source in ["a", "b", "gone", "seen"] {
        ask(cx, &d, source);
    }
    // "gone" left the screen; "seen" is asked for by each frame.
    end(cx, &jobs, "a");
    assert_eq!(sources(&jobs), ["b", "seen"]);
    for source in ["c", "e"] {
        ask(cx, &d, source);
    }
    end(cx, &jobs, "b");
    ask(cx, &d, "c");
    end(cx, &jobs, "seen");
    ask(cx, &d, "c");
    end(cx, &jobs, "e");
    ask(cx, &d, "c");
    while !jobs.borrow().is_empty() {
        let next = sources(&jobs)[0].clone();
        assert_ne!(next, "gone");
        end(cx, &jobs, &next);
    }
    assert!(ask(cx, &d, "c").is_some());
    assert!(ask(cx, &d, "gone").is_none());
}

#[gpui_kit::test]
fn the_sixty_fifth_drops_the_one_not_used_for_longest(cx: &mut TestAppContext) {
    let (d, jobs) = held(cx);
    for n in 0..KEPT {
        ask(cx, &d, &n.to_string());
        end(cx, &jobs, &n.to_string());
    }
    assert!(ask(cx, &d, "0").is_some());
    ask(cx, &d, "new");
    end(cx, &jobs, "new");
    assert!(ask(cx, &d, "0").is_some());
    assert!(ask(cx, &d, "new").is_some());
    assert!(ask(cx, &d, "1").is_none());
}

#[gpui_kit::test]
fn another_look_draws_again(cx: &mut TestAppContext) {
    let (d, jobs) = held(cx);
    ask(cx, &d, "a");
    end(cx, &jobs, "a");
    let dark = cx.update(|cx| look(cx));
    assert!(dark.dark);
    cx.update(|cx| {
        let mut fonts = cx.global::<Fonts>().clone();
        fonts.ui = "Another".into();
        cx.set_global(fonts);
    });
    assert!(ask(cx, &d, "a").is_none());
    assert_eq!(jobs.borrow()[0].0.look.ui_font, "Another");
}

#[gpui_kit::test]
fn one_that_does_not_end_is_given_up_and_keeps_its_place(cx: &mut TestAppContext) {
    let (d, jobs) = held(cx);
    for source in ["stuck", "b", "c"] {
        ask(cx, &d, source);
    }
    cx.executor().advance_clock(PATIENCE);
    cx.run_until_parked();
    assert!(matches!(ask(cx, &d, "stuck"), Some(Err(Refusal::TooLarge))));
    ask(cx, &d, "c");
    assert_eq!(sources(&jobs), ["stuck", "b"]);
    end(cx, &jobs, "b");
    assert_eq!(sources(&jobs), ["stuck", "c"]);
    ask(cx, &d, "e");
    assert_eq!(sources(&jobs), ["stuck", "c"]);
    end(cx, &jobs, "stuck");
    assert_eq!(sources(&jobs), ["c", "e"]);
    // What it said too late changes nothing.
    assert!(matches!(ask(cx, &d, "stuck"), Some(Err(Refusal::TooLarge))));
}

pub(crate) const FLOW: &str =
    "```mermaid\nflowchart TD\n  A[Refund] --> B{Left?}\n  B -->|yes| C[Call]\n```";
pub(crate) const SEQUENCE: &str =
    "```mermaid\nsequenceDiagram\n  title: Refund\n  A->>B: Ask\n  B-->>A: Yes\n```";
pub(crate) const MISTAKE: &str = "```mermaid\nflowchart TD\n  A --> B\n  B --> C[Call\n```";

/// The id of `part` of the diagram that starts at `block` in `text`.
pub(crate) fn id(part: &str, text: &str, block: &str) -> String {
    format!("{part}-{}", text.find(block).unwrap())
}

/// A session whose agent answered "go" with `steps`.
pub(crate) fn answered(cx: &mut TestAppContext, steps: Vec<Step>) -> (Opened, SessionId) {
    let o = open_with(cx, Script::new().on_prompt("go", steps), "", |_| {});
    let sid = start(cx, &o, "");
    wait_idle(cx, &o, &sid);
    send(cx, &o, &sid, "go");
    wait_idle(cx, &o, &sid);
    cx.run_until_parked();
    (o, sid)
}

pub(crate) fn said(cx: &mut TestAppContext, text: &str) -> (Opened, SessionId) {
    answered(cx, vec![Step::say("m1", &[text])])
}

pub(crate) fn bounds(cx: &mut TestAppContext, o: &Opened, id: &str) -> Bounds<Pixels> {
    let id = id.to_owned();
    with(cx, o.window, |w, _| w.find(id).bounds())
}

fn list_of(cx: &mut TestAppContext, o: &Opened, sid: &SessionId) -> ListState {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).session(sid).unwrap().list.clone())
}

pub(crate) fn clipboard(cx: &mut TestAppContext) -> String {
    cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
        .unwrap_or_default()
}

#[gpui_kit::test]
fn finished_blocks_are_pictures_in_the_column(cx: &mut TestAppContext) {
    let wide = (0..40).map(|n| format!("  N{n}[Step number {n}] --> N{}\n", n + 1));
    let wide = format!("```mermaid\nflowchart LR\n{}```", wide.collect::<String>());
    let text = format!("Before\n\n{FLOW}\n\nBetween\n\n{SEQUENCE}\n\n{wide}\n\nAfter\n");
    let (o, sid) = said(cx, &text);
    let flow = id("diagram", &text, FLOW);
    assert_eq!(label(cx, o.window, &flow), "Flowchart");
    let sequence = id("diagram", &text, SEQUENCE);
    assert_eq!(label(cx, o.window, &sequence), "Sequence diagram: Refund");
    let role = with(cx, o.window, |w, _| w.find(sequence).role());
    assert_eq!(role, Some(Role::Image));
    assert!(!present(cx, o.window, &id("diagram-source", &text, FLOW)));
    let ix = index_of(cx, &o, &sid, |e| matches!(e, Entry::Agent { .. }));
    let column = bounds(cx, &o, &format!("entry-{ix}"));
    let wide = bounds(cx, &o, &id("diagram", &text, &wide));
    assert!(wide.size.width <= column.size.width);
    // As tall as its width asks for, not as its own height.
    assert!(wide.size.height < px(100.), "{wide:?}");
}

#[gpui_kit::test]
fn a_block_still_arriving_is_text(cx: &mut TestAppContext) {
    let (head, tail) = FLOW.split_at(40);
    let steps = vec![
        Step::say("m1", &["Look:\n\n", head]),
        Step::Sleep(300),
        Step::say("m1", &[tail, "\n\nDone.\n"]),
        Step::Sleep(50),
    ];
    let o = open_with(cx, Script::new().on_prompt("go", steps), "", |_| {});
    let sid = start(cx, &o, "");
    wait_idle(cx, &o, &sid);
    send(cx, &o, &sid, "go");
    let has = |cx: &mut TestAppContext, end: &str| {
        entries(cx, &o, &sid)
            .iter()
            .any(|e| matches!(e, Entry::Agent { text, .. } if text.contains(end)))
    };
    wait_until(cx, "the first half", |cx| has(cx, head));
    assert!(!present(cx, o.window, "diagram-7"));
    assert!(!present(cx, o.window, "diagram-source-7"));
    assert!(!present(cx, o.window, "diagram-reason-7"));
    wait_until(cx, "the picture", |cx| present(cx, o.window, "diagram-7"));
}

/// Two diagrams with text around them, held; the list with `above` px of the
/// first one over its top, or below it when negative. Then the first is
/// drawn: where both were and are.
fn arrive(cx: &mut TestAppContext, block: &str, above: Option<f32>) -> [Bounds<Pixels>; 4] {
    let (diagrams, jobs) = held_jobs(cx);
    cx.update(|cx| cx.set_global(Shared(diagrams)));
    let words = |n: usize| "Some words.\n\n".repeat(n);
    let text = format!(
        "{}{block}\n\n{}{SEQUENCE}\n\n{}",
        words(12),
        words(3),
        words(60)
    );
    let (o, sid) = said(cx, &text);
    let list = list_of(cx, &o, &sid);
    let first = id("diagram-source", &text, block);
    let second = id("diagram-source", &text, SEQUENCE);
    if let Some(above) = above {
        assert!(list.is_following_tail());
        for _ in 0..2 {
            let y = bounds(cx, &o, &first).top() - list.viewport_bounds().top();
            list.scroll_by(y + px(above));
            with(cx, o.window, |w, _| w.refresh());
            cx.run_until_parked();
        }
        assert!(!list.is_following_tail());
    }
    let before = [bounds(cx, &o, &first), bounds(cx, &o, &second)];
    let ix = sources(&jobs)
        .iter()
        .position(|s| block.contains(s.as_str()))
        .unwrap();
    let (job, tx) = jobs.borrow_mut().remove(ix);
    tx.send(work(job)).ok();
    cx.run_until_parked();
    let after = bounds(cx, &o, &id("diagram", &text, block));
    if above.is_none() {
        assert!(list.is_following_tail());
        assert_ne!(list.is_scrolled_to_end(), Some(false));
    }
    [before[0], after, before[1], bounds(cx, &o, &second)]
}

fn close(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(1.)
}

/// Lower than its source.
const LOW: &str = "```mermaid\nflowchart LR\n  A --> B\n  B --> C\n  C --> D\n  D --> E\n  E --> F\n  F --> G\n```";

#[gpui_kit::test]
fn what_is_read_under_a_diagram_above_the_view_stays(cx: &mut TestAppContext) {
    let [was, is, below, now] = arrive(cx, FLOW, Some(400.));
    assert!(is.size.height > was.size.height + px(20.), "{was:?} {is:?}");
    assert!(close(below.top(), now.top()), "{below:?} {now:?}");
}

#[gpui_kit::test]
fn a_lower_picture_above_the_view_moves_nothing_either(cx: &mut TestAppContext) {
    let [was, is, below, now] = arrive(cx, LOW, Some(260.));
    assert!(is.size.height + px(20.) < was.size.height, "{was:?} {is:?}");
    assert!(close(below.top(), now.top()), "{below:?} {now:?}");
}

#[gpui_kit::test]
fn a_diagram_across_the_top_grows_upwards(cx: &mut TestAppContext) {
    let [was, is, below, now] = arrive(cx, FLOW, Some(30.));
    assert!(is.size.height > was.size.height);
    assert!(close(below.top(), now.top()), "{below:?} {now:?}");
}

#[gpui_kit::test]
fn a_diagram_in_view_grows_downwards(cx: &mut TestAppContext) {
    let [was, is, ..] = arrive(cx, FLOW, Some(-50.));
    assert!(close(was.top(), is.top()), "{was:?} {is:?}");
}

#[gpui_kit::test]
fn a_chat_at_its_end_stays_there(cx: &mut TestAppContext) {
    arrive(cx, FLOW, None);
}

#[gpui_kit::test]
fn the_source_shows_and_goes_and_copies(cx: &mut TestAppContext) {
    let text = format!("Look:\n\n{FLOW}\n");
    let (o, _) = said(cx, &text);
    with(cx, o.window, |w, cx| w.hover("diagram-7", cx));
    click(cx, o.window, "diagram-copy-7");
    let source = FLOW.lines().skip(1).take(3).collect::<Vec<_>>().join("\n");
    assert_eq!(clipboard(cx), source);
    click(cx, o.window, "diagram-show-source-7");
    assert!(!present(cx, o.window, "diagram-7"));
    assert!(present(cx, o.window, "diagram-source-7"));
    click(cx, o.window, "diagram-show-7");
    assert!(present(cx, o.window, "diagram-7"));
    assert!(!present(cx, o.window, "diagram-source-7"));
}

pub(crate) fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    with(cx, o.window, |w, cx| w.press(key, cx));
    cx.run_until_parked();
}

/// Presses Tab until the diagram has the focus.
pub(crate) fn tab_to_diagram(cx: &mut TestAppContext, o: &Opened) {
    for _ in 0..200 {
        if with(cx, o.window, |w, _| w.find("diagram-7").focused()) == Some(true) {
            return;
        }
        press(cx, o, "tab");
    }
    panic!("the diagram never had the focus");
}

#[gpui_kit::test]
fn the_buttons_work_by_keys(cx: &mut TestAppContext) {
    let (o, _) = said(cx, &format!("Look:\n\n{FLOW}\n"));
    // One stop, then its buttons.
    tab_to_diagram(cx, &o);
    press(cx, &o, "tab");
    press(cx, &o, "tab");
    press(cx, &o, "enter");
    assert!(clipboard(cx).starts_with("flowchart TD"));
    press(cx, &o, "shift-tab");
    press(cx, &o, "enter");
    assert!(present(cx, o.window, "diagram-source-7"));
}

#[gpui_kit::test]
fn copies_hold_the_source(cx: &mut TestAppContext) {
    let text = format!("Before\n\n{FLOW}\n\nAfter");
    let (o, sid) = said(cx, &text);
    let ix = index_of(cx, &o, &sid, |e| matches!(e, Entry::Agent { .. }));
    let entry = bounds(cx, &o, &format!("entry-{ix}"));
    let picture = bounds(cx, &o, &id("diagram", &text, FLOW));
    // From the first word to under the picture.
    let from = entry.origin + point(px(1.), px(8.));
    let to: Point<Pixels> = point(entry.left() + px(300.), picture.bottom() + px(24.));
    with(cx, o.window, |w, cx| w.drag(from, to, cx));
    cx.run_until_parked();
    with(cx, o.window, |w, cx| w.press("secondary-c", cx));
    let copied = clipboard(cx);
    assert!(
        copied.contains("Before") && copied.contains("After"),
        "{copied:?}"
    );
    assert!(copied.contains("B -->|yes| C[Call]"), "{copied:?}");
    let agents = agents(cx, &o);
    let export = cx.update(|cx| agents.read(cx).transcript(&sid).unwrap());
    assert!(export.contains(FLOW));
}

#[gpui_kit::test]
fn a_saved_session_draws_again(cx: &mut TestAppContext) {
    let (o, _) = said(cx, &format!("Look:\n\n{FLOW}\n"));
    forget_sessions(cx, &o);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    cx.run_until_parked();
    assert!(present(cx, o.window, "diagram-7"));
}

/// Puts `entry` at the end of the chat, open; its place.
pub(crate) fn push(cx: &mut TestAppContext, o: &Opened, sid: &SessionId, entry: Entry) -> usize {
    let ix = entries(cx, o, sid).len();
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let s = a.session_mut(sid).unwrap();
            s.conversation.mirror(Change::Appended(ix), entry);
            s.list.splice(ix..ix, 1);
            s.expanded.insert(ix);
            cx.notify();
        })
    });
    cx.run_until_parked();
    ix
}

#[gpui_kit::test]
fn an_earlier_attempt_draws_what_the_agent_wrote(cx: &mut TestAppContext) {
    let text = format!("The user\u{2019}s:\n\n{FLOW}\n");
    let o = open_with(
        cx,
        Script::new().on_prompt("*", vec![Step::say("", &["ok"])]),
        "",
        |_| {},
    );
    let sid = start(cx, &o, &text);
    wait_idle(cx, &o, &sid);
    // The user's message is as it was written.
    assert!(!present(cx, o.window, &id("diagram", &text, FLOW)));
    let user = entries(cx, &o, &sid)
        .into_iter()
        .find(|e| matches!(e, Entry::User { .. }))
        .unwrap();
    let agent = Entry::Agent {
        text: format!("Agent\n\n{MISTAKE}\n\n{FLOW}\n"),
        message_id: None,
        at: 1,
    };
    let plan = Entry::PlanReview(Box::new(PlanReview {
        at: 2,
        agent_id: None,
        text: format!("# A plan\n\n{SEQUENCE}\n"),
        request: None,
        answered_at: None,
    }));
    let restore = Restore {
        at: 3,
        to: None,
        dropped: vec![user, agent, plan],
        code: None,
        code_restored: false,
        agent_session: None,
        undo: false,
    };
    push(cx, &o, &sid, Entry::Restore(Box::new(restore)));
    assert!(!present(cx, o.window, &id("diagram", &text, FLOW)));
    let agent = format!("Agent\n\n{MISTAKE}\n\n{FLOW}\n");
    assert!(present(cx, o.window, &id("diagram", &agent, FLOW)));
    assert!(present(cx, o.window, "diagram-reason-7"));
    assert!(!present(cx, o.window, "diagram-ask-7"));
    assert_eq!(
        label(cx, o.window, "diagram-10"),
        "Sequence diagram: Refund"
    );
}

#[gpui_kit::test]
fn a_sub_agents_answer_is_drawn_and_a_tools_output_is_not(cx: &mut TestAppContext) {
    let answer = format!("Look:\n\n{FLOW}\n\n{MISTAKE}");
    let live = serde_json::json!({ "state": "running" });
    let done = serde_json::json!({ "state": "idle", "stopReason": "end_turn" });
    let steps = vec![
        Step::tool("t1", ToolKind::Read, "Read a.md", ToolStatus::Completed)
            .output(&FLOW.lines().collect::<Vec<_>>()),
        Step::child("c1", "Find it", "Explore", live),
        Step::message("c1", "main", &answer),
        Step::child("c1", "Find it", "Explore", done),
    ];
    let (o, sid) = answered(cx, steps);
    assert!(!present(cx, o.window, "diagram-0"));
    let ix = index_of(
        cx,
        &o,
        &sid,
        |e| matches!(e, Entry::Tool(t) if t.id == "c1"),
    );
    click(cx, o.window, &format!("subagent-returned-{ix}"));
    assert!(present(cx, o.window, "diagram-7"));
    let mistake = |part| id(part, &answer, MISTAKE);
    assert!(present(cx, o.window, &mistake("diagram-reason")));
    assert!(!present(cx, o.window, &mistake("diagram-ask")));
}

#[gpui_kit::test]
fn far_from_the_view_nothing_is_drawn(cx: &mut TestAppContext) {
    let steps = (0..40).map(|n| {
        let words = "Some words.\n\n".repeat(10);
        let text = format!("{words}```mermaid\nflowchart TD\n  A{n} --> B\n```\n");
        Step::say(&format!("m{n}"), &[&text])
    });
    answered(cx, steps.collect());
    let drawn = cx.update(|cx| Diagrams::global(cx).read(cx).entries.len());
    assert!((1..20).contains(&drawn), "{drawn}");
}

#[gpui_kit::test]
fn a_reason_stands_under_the_source(cx: &mut TestAppContext) {
    let long = "  A --> B\n".repeat(600);
    let blocks = [
        MISTAKE.to_owned(),
        "```mermaid\nmindmap\n  root((Refunds))\n```".to_owned(),
        format!("```mermaid\nflowchart TD\n{long}```"),
        "```mermaid\n\n```".to_owned(),
    ];
    let reasons = [
        "This diagram could not be drawn: line 3, ",
        "Coris does not draw mindmap diagrams yet",
        "This diagram is too large to draw",
    ];
    for (n, block) in blocks.iter().enumerate() {
        let (o, _) = said(cx, block);
        assert!(present(cx, o.window, "diagram-source-0"));
        assert_eq!(present(cx, o.window, "diagram-ask-0"), n == 0);
        match reasons.get(n) {
            Some(reason) => {
                let said = label(cx, o.window, "diagram-reason-0");
                assert!(said.starts_with(reason), "{said}");
            }
            None => assert!(!present(cx, o.window, "diagram-reason-0")),
        }
    }
}

#[gpui_kit::test]
fn the_agent_is_asked_in_its_own_box(cx: &mut TestAppContext) {
    let block = MISTAKE
        .replace("```", "````")
        .replace("[Call", "[Call\n```\n");
    let script = Script::new().on_prompt("go", vec![Step::say("m1", &[&block])]);
    let log = script.clone();
    let o = open_with(cx, script, "", |_| {});
    let ids: Vec<_> = (0..2)
        .map(|_| {
            let sid = start(cx, &o, "");
            wait_idle(cx, &o, &sid);
            sid
        })
        .collect();
    send(cx, &o, &ids[1], "go");
    wait_idle(cx, &o, &ids[1]);
    cx.run_until_parked();
    with(cx, o.window, |w, cx| w.input("Hello", cx));
    click(cx, o.window, "split-right");
    let sent = log.calls().len();
    click(cx, o.window, "diagram-ask-0");
    let agents = agents(cx, &o);
    let boxes = ids.iter().map(|sid| {
        cx.update(|cx| {
            let composer = agents.read(cx).session(sid).unwrap().composer.clone();
            composer.read(cx).value().to_string()
        })
    });
    let boxes: Vec<_> = boxes.collect();
    assert_eq!(boxes[0], "");
    assert!(boxes[1].starts_with("Hello"), "{}", boxes[1]);
    assert!(
        boxes[1].contains("could not be drawn: line "),
        "{}",
        boxes[1]
    );
    assert!(
        boxes[1].contains("\n````mermaid\nflowchart TD"),
        "{}",
        boxes[1]
    );
    assert_eq!(log.calls().len(), sent, "nothing was sent");
}

/// Types `text` at the start of the active file.
pub(crate) fn type_into_file(cx: &mut TestAppContext, o: &Opened, text: &str) {
    let shell = o.shell.clone();
    let text = text.to_owned();
    with(cx, o.window, |w, cx| {
        let state = {
            let s = shell.read(cx);
            let id = s.active_doc().unwrap();
            s.editors.read(cx).doc(id).unwrap().state.clone()
        };
        state.update(cx, |s, cx| s.insert(text, w, cx))
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_preview_draws_the_unsaved_text(cx: &mut TestAppContext) {
    let text = format!("Look:\n\n{FLOW}\n\n{MISTAKE}\n");
    let o = open_proj(cx, |p| write(p, "README.md", &text));
    click(cx, o.window, "files-row-proj-README.md");
    assert_eq!(label(cx, o.window, "diagram-7"), "Flowchart");
    let mistake = |part| id(part, &text, MISTAKE);
    assert!(present(cx, o.window, &mistake("diagram-reason")));
    assert!(!present(cx, o.window, &mistake("diagram-ask")));
    click(cx, o.window, "markdown-toggle");
    type_into_file(cx, &o, &format!("{SEQUENCE}\n\n"));
    click(cx, o.window, "markdown-toggle");
    assert_eq!(label(cx, o.window, "diagram-0"), "Sequence diagram: Refund");
    // Saving leaves the source in the file.
    let shell = o.shell.clone();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            let id = s.active_doc().unwrap();
            s.editors.update(cx, |e, cx| e.save(id, cx)).unwrap();
        })
    });
    cx.run_until_parked();
    let saved = std::fs::read_to_string(o.proj().join("README.md")).unwrap();
    assert_eq!(saved, format!("{SEQUENCE}\n\n{text}"));
}

#[gpui_kit::test]
fn a_preview_does_not_jump(cx: &mut TestAppContext) {
    let (diagrams, jobs) = held_jobs(cx);
    cx.update(|cx| cx.set_global(Shared(diagrams)));
    let words = |n: usize| "Some words.\n\n".repeat(n);
    let text = format!("{}{FLOW}\n\n{SEQUENCE}\n\n{}", words(6), words(80));
    let o = open_proj(cx, |p| write(p, "README.md", &text));
    click(cx, o.window, "files-row-proj-README.md");
    let first = id("diagram-source", &text, FLOW);
    let view = bounds(cx, &o, "markdown-preview").top();
    let y = bounds(cx, &o, &first).top() - view;
    let scroll = cx.update(|cx| {
        let s = o.shell.read(cx);
        let doc = s.editors.read(cx).doc(s.active_doc().unwrap()).unwrap();
        doc.preview_scroll.clone()
    });
    scroll.set_offset(point(px(0.), -(y + px(40.))));
    with(cx, o.window, |w, _| w.refresh());
    let second = id("diagram-source", &text, SEQUENCE);
    let before = bounds(cx, &o, &second).top();
    let ix = sources(&jobs)
        .iter()
        .position(|s| s.starts_with("flowchart"))
        .unwrap();
    let (job, tx) = jobs.borrow_mut().remove(ix);
    tx.send(work(job)).ok();
    cx.run_until_parked();
    assert!(present(cx, o.window, &id("diagram", &text, FLOW)));
    let after = bounds(cx, &o, &second).top();
    assert!(close(before, after), "{before:?} {after:?}");
}

/// A session with a plan that waits; its place.
pub(crate) fn planned(cx: &mut TestAppContext, plan: &str) -> (Opened, SessionId, usize) {
    let ask = Step::ask_plan("p1", plan, &claude_plan_options());
    let o = open_with(cx, Script::new().on_prompt("go", vec![ask]), "", |_| {});
    let sid = start(cx, &o, "go");
    let is_plan = |e: &Entry| matches!(e, Entry::PlanReview(_));
    wait_until(cx, "the plan", |cx| {
        entries(cx, &o, &sid).iter().any(is_plan)
    });
    let ix = index_of(cx, &o, &sid, is_plan);
    (o, sid, ix)
}

#[gpui_kit::test]
fn a_plan_is_drawn_in_the_chat_and_in_its_tab(cx: &mut TestAppContext) {
    let body = format!("{FLOW}\n\n{MISTAKE}\n");
    let (o, sid, ix) = planned(cx, &format!("# A plan\n\n{body}"));
    let mistake = |part| id(part, &body, MISTAKE);
    assert_eq!(label(cx, o.window, "diagram-0"), "Flowchart");
    assert!(present(cx, o.window, &mistake("diagram-reason")));
    assert!(!present(cx, o.window, &mistake("diagram-ask")));
    click(cx, o.window, &format!("plan-open-{ix}"));
    assert_eq!(label(cx, o.window, "diagram-0"), "Flowchart");
    assert!(present(cx, o.window, "diagram-reason-0"));
    assert!(!present(cx, o.window, "diagram-ask-0"));
    // Its comment button is beside its own buttons, and quotes the source.
    let comment = bounds(cx, &o, "plan-comment-0");
    assert!(comment.left() >= bounds(cx, &o, "diagram-0").right());
    with(cx, o.window, |w, cx| w.hover("plan-part-0", cx));
    click(cx, o.window, "plan-comment-0");
    with(cx, o.window, |w, cx| w.input("Smaller", cx));
    click(cx, o.window, "plan-field-save");
    let agents = agents(cx, &o);
    let message = cx.update(|cx| {
        let s = agents.read(cx).session(&sid).unwrap();
        let at = s.conversation.newest_plan().unwrap().1.at;
        s.plan_comments.message(at).unwrap()
    });
    assert!(message.contains("flowchart TD"), "{message}");
}

#[gpui_kit::test]
fn a_mermaid_file_opens_as_text_and_draws_on_demand(cx: &mut TestAppContext) {
    let o = open_proj(cx, |p| {
        write(p, "flow.mmd", "flowchart TD\n  A --> B\n");
    });
    click(cx, o.window, "files-row-proj-flow.mmd");
    assert!(!present(cx, o.window, "image-view"));
    assert!(present(cx, o.window, "cursor-position"));
    assert_eq!(label(cx, o.window, "markdown-toggle"), "Open Preview");
    click(cx, o.window, "markdown-toggle");
    wait_until(cx, "the picture", |cx| present(cx, o.window, "image"));
    assert_eq!(label(cx, o.window, "diagram-kind"), "Flowchart");
    assert_eq!(label(cx, o.window, "image-zoom"), "Zoom Fit");
    click(cx, o.window, "image");
    assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 150%");
    // By the key: back to the text, and a mistake.
    press(cx, &o, "secondary-shift-v");
    assert!(present(cx, o.window, "cursor-position"));
    type_into_file(cx, &o, "oops ");
    press(cx, &o, "secondary-shift-v");
    assert!(present(cx, o.window, "diagram-reason-0"));
    assert!(!present(cx, o.window, "diagram-ask-0"));
    assert!(!present(cx, o.window, "image"));
}

/// SC-003, in release:
/// `cargo test --release -p coris_ui --lib -- --ignored --nocapture fifty_boxes`.
#[gpui_kit::test]
#[ignore = "a measurement"]
fn fifty_boxes(cx: &mut TestAppContext) {
    use std::time::Instant;
    crate::tests::setup(cx);
    let lines = (0..50).map(|n| format!("  N{n}[Step number {n}] --> N{}\n", (n * 7 + 3) % 50));
    let source: SharedString = format!("flowchart TD\n{}", lines.collect::<String>()).into();
    // The first one reads the fonts of the system.
    for round in ["first", "second", "third"] {
        let source = SharedString::from(format!("{source}%% {round}\n"));
        let d = cx.update(Diagrams::global);
        let begun = Instant::now();
        cx.update(|cx| d.update(cx, |d, cx| assert!(d.ask(&source, cx).is_none())));
        let asked = begun.elapsed();
        cx.run_until_parked();
        let drawn = begun.elapsed();
        let answer = ask(cx, &d, &source);
        assert!(matches!(answer, Some(Ok(_))));
        println!("{round}: {drawn:?} to the picture, the UI thread busy {asked:?}");
        assert!(drawn < Duration::from_secs(1));
    }
}
