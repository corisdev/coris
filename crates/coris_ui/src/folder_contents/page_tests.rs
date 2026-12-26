//! `091` US3 in the window: the page, the rows of Settings and the command.

use coris_workspace::palette::Mode;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, px};

use super::tests::{answer, changed};
use crate::agent_sessions::review_tests::{HOOK, claude, hook, open, prompts, script};
use crate::agent_sessions::window_tests::{agents, wait_until};
use crate::edit_commands::tests::act;
use crate::files::tests::{Opened, open_proj, right_click, write};
use crate::general_view::tests::open_two;
use crate::git_panel::tests::{click, label, present, with};

const STANDING: &str = "contents-standing";

fn show(cx: &mut TestAppContext, o: &Opened) {
    act(cx, o, |s, w, cx| s.show_folder_contents(w, cx));
}

/// Settings gives trust without allowing what runs (FR-006).
fn switch(cx: &mut TestAppContext, o: &Opened, on: bool) {
    let folder = o.proj();
    act(cx, o, |s, w, cx| s.set_folder_trust(folder, on, w, cx));
}

/// US3.2 to 3.4.
#[gpui_kit::test]
fn the_page_says_how_the_folder_stands_and_follows_the_files(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| {
        write(proj, HOOK, &hook("one"));
        write(proj, "CLAUDE.md", "Read this.\n");
    });
    show(cx, &o);
    assert_eq!(label(cx, o.window, "contents-title"), "What proj brings");
    let standing = |cx: &mut TestAppContext| label(cx, o.window, STANDING);
    assert_eq!(standing(cx), "Restricted. Nothing listed here runs");
    assert!(!present(cx, o.window, "contents-allow"));
    let hook_row = label(cx, o.window, "contents-entry-3");
    assert!(
        hook_row.starts_with("Hook, SessionStart, one, "),
        "{hook_row}"
    );
    assert!(present(cx, o.window, "contents-limits"));

    switch(cx, &o, true);
    assert!(standing(cx).starts_with("Not reviewed. "));
    click(cx, o.window, "contents-allow");
    assert!(standing(cx).starts_with("Allowed on "), "{}", standing(cx));

    write(&o.proj(), HOOK, &hook("two"));
    changed(cx, &o, ".claude");
    wait_until(cx, "the change", |cx| {
        label(cx, o.window, STANDING).starts_with("Changed. 1 changed since you allowed it on ")
    });
    let row = label(cx, o.window, "contents-entry-3");
    assert!(row.starts_with("Changed hook, SessionStart, two"), "{row}");
    click(cx, o.window, "contents-allow");
    assert!(standing(cx).starts_with("Allowed on "));

    std::fs::remove_file(o.proj().join(HOOK)).unwrap();
    changed(cx, &o, ".claude");
    wait_until(cx, "nothing that runs", |cx| {
        label(cx, o.window, STANDING).starts_with("Nothing to allow. ")
    });
}

/// "Allow" is for what the page shows.
#[gpui_kit::test]
fn the_page_allows_only_what_it_showed(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| write(proj, HOOK, &hook("one")));
    switch(cx, &o, true);
    show(cx, &o);
    write(&o.proj(), HOOK, &hook("two"));
    click(cx, o.window, "contents-allow");
    assert!(label(cx, o.window, STANDING).starts_with("Not reviewed. "));
    assert!(label(cx, o.window, "contents-entry-3").contains(", two, "));
    click(cx, o.window, "contents-allow");
    assert!(label(cx, o.window, STANDING).starts_with("Allowed on "));
}

#[gpui_kit::test]
fn the_keys_open_an_entry(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| {
        write(proj, HOOK, &hook("one"));
        write(
            proj,
            ".mcp.json",
            "{ \"mcpServers\": {\n\"a\": { \"command\": \"a\" } } }",
        );
    });
    show(cx, &o);
    act(cx, &o, |s, w, cx| {
        let focus = s.contents.pages[0].focus.clone();
        focus.focus(w, cx);
    });
    for key in ["down", "down", "up", "down", "enter"] {
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let shell = o.shell.read(cx);
        let doc = shell.active_doc().unwrap();
        let path = &shell.editors.read(cx).doc(doc).unwrap().path;
        assert_eq!(*path, o.proj().join(".mcp.json"));
    });
}

/// Show All takes the question to the page; × there is Cancel.
#[gpui_kit::test]
fn a_question_goes_on_in_the_page(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = claude(cx, &o, "go");
    cx.run_until_parked();
    click(cx, o.window, "dialog-show-all");
    assert!(!present(cx, o.window, "dialog"));
    assert!(present(cx, o.window, "contents-without"));
    click(cx, o.window, "close-contents-0");
    assert!(!present(cx, o.window, "contents-page-0"));
    let agents = agents(cx, &o);
    cx.update(|cx| {
        let session = agents.read(cx).session(&id).unwrap();
        assert!(!session.waits_for_review());
        assert_eq!(session.composer.read(cx).value().as_ref(), "go");
    });

    // "Review…" asks again; the page then answers.
    act(cx, &o, |s, w, cx| s.review_session(&id, w, cx));
    click(cx, o.window, "dialog-show-all");
    act(cx, &o, |s, w, cx| s.select_session(&id, w, cx));
    click(cx, o.window, "brings-review");
    assert!(!present(cx, o.window, "dialog"), "the page has it");
    click(cx, o.window, "contents-without");
    assert!(!present(cx, o.window, "contents-cancel"));
    assert!(prompts(&script).is_empty());
}

/// US3.1.
#[gpui_kit::test]
fn settings_counts_what_each_folder_brings(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| write(proj, HOOK, &hook("one")));
    act(cx, &o, |s, _, cx| s.open_settings(cx));
    click(cx, o.window, "settings-nav-permissions");
    let line = |cx: &mut TestAppContext| label(cx, o.window, "perm-trust-0-contents");
    wait_until(cx, "the count", |cx| {
        present(cx, o.window, "perm-trust-0-contents")
    });
    let of = |what: &str| format!("What proj brings for agents: {what}");
    assert_eq!(line(cx), of("1 hook"));
    // The folders stand under the actions, out of view at first.
    let down = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-2000.)));
    with(cx, o.window, |w, cx| w.scroll("perm-page", down, cx));
    click(cx, o.window, "perm-trust-0-switch");
    assert_eq!(line(cx), of("Not reviewed"));
    answer(cx, &o, &o.proj(), true);
    assert_eq!(line(cx), of("1 hook"));
    write(&o.proj(), HOOK, &hook("two"));
    changed(cx, &o, ".claude");
    wait_until(cx, "the change", |cx| {
        label(cx, o.window, "perm-trust-0-contents").ends_with("Changed")
    });
    click(cx, o.window, "perm-trust-0-contents");
    assert!(present(cx, o.window, "contents-page-0"));
}

/// With several folders the palette asks which; the folder's menu does not.
#[gpui_kit::test]
fn the_command_asks_which_of_several_folders(cx: &mut TestAppContext) {
    let o = open_two(cx, "", serde_json::json!({}), "");
    act(cx, &o, |s, w, cx| {
        let query = ">Agent: Show What This Folder Brings";
        s.open_quick_pick(Mode::Commands, query, w, cx)
    });
    with(cx, o.window, |w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert!(!present(cx, o.window, "contents-page-0"));
    let rows: Vec<String> = (0..2)
        .map(|ix| label(cx, o.window, &format!("quick-pick-row-{ix}")))
        .collect();
    let at = rows.iter().position(|r| r.ends_with("Brings: other"));
    let at = at.unwrap_or_else(|| panic!("{rows:?}"));
    click(cx, o.window, &format!("quick-pick-row-{at}"));
    assert_eq!(label(cx, o.window, "contents-title"), "What other brings");

    right_click(cx, o.window, "files-root-proj");
    click(cx, o.window, "files-menu-show-contents");
    assert_eq!(label(cx, o.window, "contents-title"), "What proj brings");
}
