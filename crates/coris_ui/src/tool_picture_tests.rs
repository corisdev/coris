//! Window tests of the pictures of tools in the chat (`088` US3).

use coris_agent::testing::{Script, Step, png};
use coris_agent::{Entry, SessionId, ToolStatus};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;

use crate::agent_sessions::window_tests::{forget_sessions, index_of, open_with, start, wait_idle};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};
use crate::theme;

const SHOT: &str = "mcp__browser__browser_take_screenshot";

fn shot(id: &str, picture: Option<String>) -> Vec<Step> {
    let input = json!({ "type": "png" });
    Step::mcp_call(id, SHOT, input, ToolStatus::Completed, "Took it", picture)
}

/// A session whose agent looked at the page with `steps`, and the place of
/// its first tool call.
fn looked(cx: &mut TestAppContext, steps: Vec<Step>) -> (Opened, SessionId, usize) {
    let o = open_with(cx, Script::new().on_prompt("look", steps), "", |_| {});
    let id = start(cx, &o, "look");
    wait_idle(cx, &o, &id);
    let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(_)));
    (o, id, ix)
}

fn bounds(cx: &mut TestAppContext, o: &Opened, id: &str) -> (f32, f32) {
    let id = id.to_owned();
    with(cx, o.window, |w, _| {
        let size = w.find(gpui_kit::SharedString::from(id)).bounds().size;
        (f32::from(size.width), f32::from(size.height))
    })
}

fn drawn(cx: &mut TestAppContext, o: &Opened) -> usize {
    let shell = o.shell.clone();
    cx.update(|cx| shell.read(cx).pictures.count())
}

/// The pictures with pixels on screen.
fn images(cx: &mut TestAppContext, o: &Opened) -> usize {
    with(cx, o.window, |w, _| w.find_all("tool-picture-image").len())
}

#[gpui_kit::test]
fn a_picture_shows_at_its_size_opens_large_and_is_there_after_a_restart(cx: &mut TestAppContext) {
    let (o, id, ix) = looked(cx, shot("t", Some(png(120, 80))));
    let picture = format!("picture-{ix}-0");
    // Its group is closed, and its border is around it.
    assert_eq!(bounds(cx, &o, &picture), (122., 82.));
    assert!(!present(cx, o.window, &format!("tool-{ix}")));
    assert!(!present(cx, o.window, &format!("picture-all-{ix}-0")));
    let name = label(cx, o.window, &picture);
    assert!(
        name.starts_with("Picture from browser \u{b7} take_screenshot, "),
        "{name}"
    );
    assert_eq!((drawn(cx, &o), images(cx, &o)), (1, 1));

    click(cx, o.window, &picture);
    assert_eq!(bounds(cx, &o, "picture-large-image"), (120., 80.));
    with(cx, o.window, |w, cx| w.press("escape", cx));
    cx.run_until_parked();
    assert!(!present(cx, o.window, "picture-large"));
    click(cx, o.window, &picture);
    click(cx, o.window, "picture-large");
    assert!(!present(cx, o.window, "picture-large"));

    click(cx, o.window, &format!("tool-group-{ix}"));
    assert!(present(cx, o.window, &format!("tool-{ix}")));
    assert_eq!(bounds(cx, &o, &picture), (122., 82.));

    forget_sessions(cx, &o);
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    click(cx, o.window, &format!("session-{}", id.0));
    assert_eq!(bounds(cx, &o, &picture), (122., 82.));
    assert_eq!(label(cx, o.window, &picture), name);
}

#[gpui_kit::test]
fn a_tall_picture_is_cut_until_all_of_it_is_asked_for(cx: &mut TestAppContext) {
    let (o, _, ix) = looked(cx, shot("t", Some(png(100, 900))));
    let (picture, all) = (format!("picture-{ix}-0"), format!("picture-all-{ix}-0"));
    assert_eq!(bounds(cx, &o, &picture), (102., theme::PICTURE_HEIGHT));
    click(cx, o.window, &all);
    assert_eq!(bounds(cx, &o, &picture), (102., 902.));
    assert_eq!(label(cx, o.window, &all), "Show less");
}

#[gpui_kit::test]
fn a_wide_picture_is_no_wider_than_the_chat(cx: &mut TestAppContext) {
    let (o, _, ix) = looked(cx, shot("t", Some(png(4000, 400))));
    let (width, height) = bounds(cx, &o, &format!("picture-{ix}-0"));
    let (entry, _) = bounds(cx, &o, &format!("entry-{ix}"));
    assert!((width - entry).abs() <= 1., "{width} in {entry}");
    assert!((height - 2. - (width - 2.) / 10.).abs() < 1.);
}

#[gpui_kit::test]
fn a_picture_that_is_not_shown_has_a_line(cx: &mut TestAppContext) {
    let mut steps = shot("a", None);
    steps.extend(shot("b", Some("AAAA".into())));
    // Its head is whole, and its pixels are not.
    let whole = png(60, 40);
    steps.extend(shot("c", Some(whole[..whole.len() / 8 * 4].into())));
    let (o, _, ix) = looked(cx, steps);
    assert_eq!(
        label(cx, o.window, &format!("picture-note-{ix}-0")),
        "The agent took a picture but did not pass it on."
    );
    assert_eq!(
        label(cx, o.window, &format!("picture-note-{ix}-1")),
        "Picture not shown: image/png, 1 KB. It is damaged."
    );
    assert_eq!(bounds(cx, &o, &format!("picture-{ix}-2")), (62., 42.));
    assert_eq!(images(cx, &o), 0);
}

#[gpui_kit::test]
fn a_servers_step_names_its_tool_and_what_it_was_given(cx: &mut TestAppContext) {
    let input = json!({ "url": "http://localhost:5173/refunds/new" });
    let name = "mcp__browser__browser_navigate";
    let steps = Step::mcp_call("t", name, input, ToolStatus::Completed, "Page", None);
    let (o, _, ix) = looked(cx, steps);
    click(cx, o.window, &format!("tool-group-{ix}"));
    assert!(present(cx, o.window, &format!("tool-detail-{ix}")));
    assert_eq!(
        label(cx, o.window, &format!("tool-{ix}")),
        "browser \u{b7} navigate localhost:5173/refunds/new"
    );
}

/// SC-006: only the pictures used last are decoded.
#[gpui_kit::test]
fn a_window_keeps_sixteen_pictures(cx: &mut TestAppContext) {
    let steps = (0..20u32).flat_map(|n| {
        let mut call = shot(&format!("t{n}"), Some(png(10 + n, 10)));
        call.push(Step::say(&format!("m{n}"), &["Next."]));
        call
    });
    let (o, id, _) = looked(cx, steps.collect());
    let agents = crate::agent_sessions::window_tests::agents(cx, &o);
    for ix in 0..41 {
        cx.update(|cx| {
            let list = agents.read(cx).session(&id).unwrap().list.clone();
            list.scroll_to(gpui_kit::ListOffset {
                item_ix: ix,
                offset_in_item: gpui_kit::px(0.),
            });
            o.shell.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert!(drawn(cx, &o) <= 16);
    }
    assert_eq!(drawn(cx, &o), 16);
    assert!(images(cx, &o) > 1);
}
