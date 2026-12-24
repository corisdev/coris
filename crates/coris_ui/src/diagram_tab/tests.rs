use coris_agent::Change;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::*;
use crate::agent_sessions::window_tests::{agents, entries, index_of, wait_until};
use crate::diagrams::tests::{
    FLOW, MISTAKE, SEQUENCE, bounds, id, planned, press, push, said, tab_to_diagram, type_into_file,
};
use crate::files::tests::{Opened, open_proj, write};
use crate::git_panel::tests::{click, label, present, with};

fn tabs(cx: &mut TestAppContext, o: &Opened) -> Vec<(String, String)> {
    cx.update(|cx| {
        let tabs = &o.shell.read(cx).diagram_tabs;
        tabs.iter()
            .map(|t| (t.name.clone(), t.source.to_string()))
            .collect()
    })
}

fn shown(cx: &mut TestAppContext, o: &Opened) {
    wait_until(cx, "the picture", |cx| present(cx, o.window, "image"));
}

/// Scrolls the chat so that the row at `ix` starts at its top.
fn scroll_to(cx: &mut TestAppContext, o: &Opened, sid: &SessionId, ix: usize) {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let list = agents.read(cx).session(sid).unwrap().list.clone();
        list.scroll_to(gpui_kit::ListOffset {
            item_ix: ix,
            offset_in_item: gpui_kit::px(0.),
        });
    });
    with(cx, o.window, |w, _| w.refresh());
}

/// Changes what the agent wrote.
fn rewrite(cx: &mut TestAppContext, o: &Opened, sid: &SessionId, new: &str) {
    let ix = index_of(cx, o, sid, |e| matches!(e, Entry::Agent { .. }));
    let mut entry = entries(cx, o, sid)[ix].clone();
    if let Entry::Agent { text, .. } = &mut entry {
        *text = new.into();
    }
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let s = a.session_mut(sid).unwrap();
            s.conversation.mirror(Change::Changed(ix), entry);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_message_opens_its_diagram_once_by_each_way(cx: &mut TestAppContext) {
    let text = format!("Look:\n\n{FLOW}\n\n{SEQUENCE}\n");
    let (o, sid) = said(cx, &text);
    scroll_to(cx, &o, &sid, 1);
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    assert_eq!(label(cx, o.window, "center-tab-diagram-0"), "Flowchart");
    click(cx, o.window, "center-tab-Chat");
    with(cx, o.window, |w, cx| w.double_click("diagram-7", cx));
    cx.run_until_parked();
    assert!(present(cx, o.window, "image-view"));
    click(cx, o.window, "center-tab-Chat");
    tab_to_diagram(cx, &o);
    press(cx, &o, "enter");
    assert!(present(cx, o.window, "image-view"));
    assert_eq!(tabs(cx, &o).len(), 1);
    // Another one is another tab, named after its title.
    click(cx, o.window, "center-tab-Chat");
    click(cx, o.window, &id("diagram-open", &text, SEQUENCE));
    assert_eq!(label(cx, o.window, "center-tab-diagram-1"), "Refund");
    assert_eq!(tabs(cx, &o).len(), 2);
    click(cx, o.window, "close-diagram-1");
    assert!(!present(cx, o.window, "center-tab-diagram-1"));
    assert_eq!(tabs(cx, &o).len(), 1);
}

#[gpui_kit::test]
fn the_zoom_is_that_of_an_image_and_stays_sharp(cx: &mut TestAppContext) {
    let (o, _) = said(cx, &format!("Look:\n\n{FLOW}\n"));
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    assert_eq!(label(cx, o.window, "diagram-kind"), "Flowchart");
    assert_eq!(label(cx, o.window, "image-zoom"), "Zoom Fit");
    assert!(!present(cx, o.window, "image-bytes"));
    let fit = bounds(cx, &o, "image").size.width;
    click(cx, o.window, "image-zoom");
    click(cx, o.window, "image-zoom-200%");
    assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 200%");
    let wide = bounds(cx, &o, "image").size.width;
    assert!(
        (wide - fit * 2.).abs() < gpui_kit::px(1.),
        "{fit:?} {wide:?}"
    );
    // Drawn again with the pixels of that size.
    let pixels =
        |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).diagram_tabs[0].picture.pixels());
    let sharp = f32::from(wide * 2.).round() as i32;
    wait_until(cx, "the sharp one", |cx| {
        pixels(cx).is_some_and(|(w, _)| (w - sharp).abs() <= 1)
    });
    with(cx, o.window, |w, cx| {
        let alt = gpui_kit::Modifiers {
            alt: true,
            ..Default::default()
        };
        w.click_with_modifiers("image", alt, cx)
    });
    cx.run_until_parked();
    assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 150%");
}

#[gpui_kit::test]
fn a_tab_follows_its_text(cx: &mut TestAppContext) {
    let (o, sid) = said(cx, &format!("Look:\n\n{FLOW}\n\n{SEQUENCE}\n"));
    scroll_to(cx, &o, &sid, 1);
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    // Words before it, and another text in it.
    let longer = FLOW.replace("Refund", "Return");
    rewrite(
        cx,
        &o,
        &sid,
        &format!("Some more.\n\n{longer}\n\n{SEQUENCE}\n"),
    );
    with(cx, o.window, |_, _| {});
    assert!(tabs(cx, &o)[0].1.contains("Return"));
    // One that cannot be drawn: the source and the reason, no agent to ask.
    rewrite(cx, &o, &sid, MISTAKE);
    with(cx, o.window, |_, _| {});
    cx.run_until_parked();
    assert!(present(cx, o.window, "diagram-reason-0"));
    assert!(!present(cx, o.window, "diagram-ask-0"));
    assert!(!present(cx, o.window, "diagram-save"));
    // Gone, or not yet all there: the last one stays.
    rewrite(cx, &o, &sid, FLOW);
    with(cx, o.window, |_, _| {});
    let last = tabs(cx, &o);
    for text in ["No diagram.", "```mermaid\nflowchart TD\n  X -->"] {
        rewrite(cx, &o, &sid, text);
        with(cx, o.window, |_, _| {});
        assert_eq!(tabs(cx, &o), last);
    }
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.delete(&sid, cx)));
    cx.run_until_parked();
    assert_eq!(tabs(cx, &o), last);
    assert!(present(cx, o.window, "image-view"));
}

#[gpui_kit::test]
fn a_plan_opens_the_same_tab_from_the_chat_and_from_its_own(cx: &mut TestAppContext) {
    let (o, sid, ix) = planned(cx, &format!("# A plan\n\nWords.\n\n{FLOW}\n\n{FLOW}\n"));
    let body = format!("Words.\n\n{FLOW}\n\n{FLOW}\n");
    let second = format!("diagram-open-{}", body.rfind(FLOW).unwrap());
    click(cx, o.window, &second);
    shown(cx, &o);
    click(cx, o.window, "center-tab-Chat");
    scroll_to(cx, &o, &sid, ix);
    click(cx, o.window, &format!("plan-open-{ix}"));
    // The parts: the words, then the two diagrams.
    with(cx, o.window, |w, cx| {
        w.within("plan-part-2").click("diagram-open-0", cx)
    });
    cx.run_until_parked();
    assert_eq!(tabs(cx, &o).len(), 1);
    let origin = cx.update(|cx| o.shell.read(cx).diagram_tabs[0].origin.clone());
    assert!(
        matches!(origin, Origin::Plan { index: 1, .. }),
        "{origin:?}"
    );
}

#[gpui_kit::test]
fn a_preview_and_a_text_without_a_place_open_too(cx: &mut TestAppContext) {
    let o = open_proj(cx, |p| write(p, "README.md", &format!("Look:\n\n{FLOW}\n")));
    click(cx, o.window, "files-row-proj-README.md");
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    // An edit above it, in the file.
    click(cx, o.window, "center-tab-file-1");
    click(cx, o.window, "markdown-toggle");
    type_into_file(cx, &o, "More words.\n\n");
    click(cx, o.window, "center-tab-diagram-0");
    assert!(tabs(cx, &o)[0].1.contains("Refund"));

    let (o, sid) = said(cx, "ok");
    let agent = Entry::Agent {
        text: format!("Agent\n\n{SEQUENCE}\n"),
        message_id: None,
        at: 1,
    };
    let restore = coris_agent::Restore {
        at: 3,
        to: None,
        dropped: vec![agent],
        code: None,
        code_restored: false,
        agent_session: None,
        undo: false,
    };
    push(cx, &o, &sid, Entry::Restore(Box::new(restore)));
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    click(cx, o.window, "center-tab-Chat");
    click(cx, o.window, "diagram-open-7");
    assert_eq!(tabs(cx, &o).len(), 1);
    assert_eq!(tabs(cx, &o)[0].0, "Refund");
}

#[gpui_kit::test]
fn the_picture_is_saved_and_copied(cx: &mut TestAppContext) {
    let (o, _) = said(cx, &format!("Look:\n\n{SEQUENCE}\n"));
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    click(cx, o.window, "diagram-save");
    let to = o.dir.path().join("out.svg");
    let path = to.clone();
    cx.simulate_new_path_selection(|_| Some(path));
    cx.run_until_parked();
    let svg = std::fs::read(&to).unwrap();
    let renderer = cx.update(|cx| cx.svg_renderer());
    assert!(renderer.parse_svg(&svg).is_ok());

    click(cx, o.window, "diagram-copy-image");
    let item = cx.update(|cx| cx.read_from_clipboard()).unwrap();
    let Some(gpui_kit::ClipboardEntry::Image(copied)) = item.entries().first() else {
        panic!("no image: {item:?}");
    };
    assert_eq!(copied.format, ImageFormat::Png);
    let copied = image::load_from_memory(&copied.bytes).unwrap().to_rgba8();
    let diagram = cx.update(|cx| {
        o.shell
            .update(cx, |s, cx| s.drawn_diagram(DiagramTabId(0), cx))
    });
    let (w, h) = diagram.unwrap().size;
    let twice = |v: f32| (v * 2.).round() as u32;
    assert_eq!(copied.dimensions(), (twice(w), twice(h)));
    let [_, r, g, b] = crate::themes::shown(theme::SUNKEN).to_be_bytes();
    assert_eq!(copied.get_pixel(0, 0).0, [r, g, b, 255]);

    click(cx, o.window, "diagram-as-text");
    assert!(present(cx, o.window, "diagram-text"));
    assert_eq!(label(cx, o.window, "diagram-as-text"), "Show Diagram");
    click(cx, o.window, "diagram-as-text");
    assert!(present(cx, o.window, "image"));
}

#[gpui_kit::test]
fn a_tab_moves_to_another_group(cx: &mut TestAppContext) {
    let (o, _) = said(cx, &format!("Look:\n\n{FLOW}\n"));
    click(cx, o.window, "diagram-open-7");
    shown(cx, &o);
    click(cx, o.window, "split-right");
    let tab = CenterTab::Diagram(DiagramTabId(0));
    let owned = cx.update(|cx| o.shell.read(cx).group_owns(1, tab));
    assert!(owned);
    assert!(present(cx, o.window, "image"));
    assert!(present(cx, o.window, "chat-view"));
}
