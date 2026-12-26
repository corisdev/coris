//! `091` US1 and US2 in the window: what the questions list, what each
//! answer does, and the line over the message box.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use coris_agent::SessionId;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, TestAppContext, Window};

use super::tests::{answer, changed};
use crate::Shell;
use crate::agent_sessions::review_tests::{HOOK, claude, hook, open, prompts, script};
use crate::agent_sessions::window_tests::{agents, git, repo, send, wait_idle, wait_until};
use crate::dialog;
use crate::edit_commands::tests::act;
use crate::files::tests::{Opened, open_proj, write};
use crate::general_view::tests::open_two;
use crate::git_panel::tests::{click, label, present, with};

const NOTHING: &str = "Coris found no hooks, servers or rules for agents in this folder.";

fn trusted(cx: &mut TestAppContext, o: &Opened) -> bool {
    cx.update(|cx| o.shell.read(cx).is_trusted_folder(&o.proj()))
}

/// Asks whether `folders` are trusted; true once what waited has run.
fn ask(cx: &mut TestAppContext, o: &Opened, folders: Vec<PathBuf>) -> Rc<Cell<bool>> {
    let ran = Rc::new(Cell::new(false));
    let then = ran.clone();
    act(cx, o, |s, w, cx| {
        let then =
            Rc::new(move |_: &mut Shell, _: &mut Window, _: &mut Context<Shell>| then.set(true));
        s.ask_trust(folders, dialog::trust_task("proj"), then, w, cx)
    });
    ran
}

fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
    with(cx, o.window, |w, cx| w.press(key, cx));
    cx.run_until_parked();
}

/// The file of the active editor.
fn in_front(cx: &mut TestAppContext, o: &Opened) -> Option<PathBuf> {
    cx.update(|cx| {
        let shell = o.shell.read(cx);
        let doc = shell.active_doc()?;
        Some(shell.editors.read(cx).doc(doc)?.path.clone())
    })
}

fn composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let session = agents.read(cx).session(id).unwrap();
        session.composer.read(cx).value().to_string()
    })
}

fn waiting(cx: &mut TestAppContext, o: &Opened) -> usize {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).waiting().len())
}

/// US1.1 and 1.6: each kind with its count, three of a kind, then the rest
/// as a number. The yes answers for what is listed.
#[gpui_kit::test]
fn the_question_lists_what_runs(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| {
        let run = |c: &str| serde_json::json!([{ "hooks": [{ "type": "command", "command": c }] }]);
        let hooks = serde_json::json!({ "hooks": {
            "PostToolUse": run("one"), "PreToolUse": run("two"),
            "SessionStart": run("three"), "Stop": run("four"),
        } });
        write(proj, HOOK, &hooks.to_string());
        let servers = r#"{ "mcpServers": { "docs": { "command": "npx", "args": ["docs"] } } }"#;
        write(proj, ".mcp.json", servers);
        write(proj, "CLAUDE.md", "Read this.\n");
    });
    let ran = ask(cx, &o, vec![o.proj()]);
    let labels: Vec<String> = (0..4)
        .map(|ix| label(cx, o.window, &format!("brings-{ix}")))
        .collect();
    assert_eq!(
        labels[0],
        "Hook, PostToolUse, one, .claude/settings.json line 1"
    );
    assert!(labels[2].starts_with("Hook, SessionStart, three"));
    assert_eq!(labels[3], "MCP server, docs, npx docs, .mcp.json line 1");
    assert!(!present(cx, o.window, "brings-4"));
    assert_eq!(
        label(cx, o.window, "brings-reads"),
        "Also gives agents 1 instruction file"
    );
    click(cx, o.window, "dialog-confirm");
    assert!(ran.get() && trusted(cx, &o));
    let answers = cx.update(|cx| o.shell.read(cx).answers_for(&o.proj()));
    // Four hooks, a server, and that the user saw the list.
    assert_eq!(answers.len(), 6);
    assert!(answers.values().all(|a| a.allowed));
}

/// US1.3 and 1.4: nothing found is said, never that a folder is safe; what
/// cannot be read stands first.
#[gpui_kit::test]
fn an_empty_and_an_unreadable_folder_say_so(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| write(proj, "a.txt", ""));
    ask(cx, &o, vec![o.proj()]);
    assert_eq!(label(cx, o.window, "brings-none"), NOTHING);
    assert!(!present(cx, o.window, "dialog-show-all"));
    click(cx, o.window, "dialog-cancel");

    write(&o.proj(), HOOK, "{ not json");
    ask(cx, &o, vec![o.proj()]);
    let first = label(cx, o.window, "brings-0");
    assert!(
        first.starts_with("Cannot be read, .claude/settings.json"),
        "{first}"
    );
    assert!(!present(cx, o.window, "brings-none"));
}

/// US1.2 and FR-016: an entry opens its file and the question stays; Enter
/// pressed too early allows nothing.
#[gpui_kit::test]
fn the_keys_reach_every_entry_and_enter_is_cancel(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| {
        write(proj, HOOK, &hook("one"));
        write(
            proj,
            ".mcp.json",
            r#"{ "mcpServers": { "a": { "command": "a" } } }"#,
        );
    });
    let ran = ask(cx, &o, vec![o.proj()]);
    press(cx, &o, "enter");
    assert!(!present(cx, o.window, "dialog"));
    assert!(!ran.get() && !trusted(cx, &o));

    ask(cx, &o, vec![o.proj()]);
    click(cx, o.window, "brings-0");
    assert_eq!(in_front(cx, &o), Some(o.proj().join(HOOK)));
    assert!(present(cx, o.window, "dialog"));
    // The focus stays on the entry: down to the next, Enter opens it.
    press(cx, &o, "down");
    press(cx, &o, "enter");
    assert_eq!(in_front(cx, &o), Some(o.proj().join(".mcp.json")));
    assert!(present(cx, o.window, "dialog"));
    // Then Show All, and the buttons.
    for _ in 0..2 {
        press(cx, &o, "tab");
    }
    press(cx, &o, "enter");
    assert!(!present(cx, o.window, "dialog"), "that was Cancel");
    assert!(!trusted(cx, &o));
    ask(cx, &o, vec![o.proj()]);
    press(cx, &o, "escape");
    assert!(!present(cx, o.window, "dialog") && !trusted(cx, &o));
}

/// US1.7: a yes counts for what the user read.
#[gpui_kit::test]
fn a_change_behind_the_question_asks_again(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| write(proj, HOOK, &hook("one")));
    let ran = ask(cx, &o, vec![o.proj()]);
    write(&o.proj(), HOOK, &hook("two"));
    click(cx, o.window, "dialog-confirm");
    assert!(present(cx, o.window, "dialog"));
    assert!(!ran.get() && !trusted(cx, &o));
    let now = label(cx, o.window, "brings-0");
    assert!(now.contains(", two, "), "{now}");
    click(cx, o.window, "dialog-confirm");
    assert!(ran.get() && trusted(cx, &o));
}

/// The folder may leave the workspace while the question is open.
#[gpui_kit::test]
fn a_question_outlives_its_folder(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| write(proj, HOOK, &hook("one")));
    ask(cx, &o, vec![o.proj()]);
    act(cx, &o, |s, w, cx| {
        s.workspace.projects.clear();
        s.sync_git(w, cx);
    });
    click(cx, o.window, "dialog-cancel");
    assert!(!present(cx, o.window, "dialog") && !trusted(cx, &o));
}

/// US1.5: numbers for each; a click looks closer, the yes is for all.
#[gpui_kit::test]
fn several_folders_have_a_block_each(cx: &mut TestAppContext) {
    let o = open_two(cx, "", serde_json::json!({}), "");
    write(&o.proj(), HOOK, &hook("one"));
    let roots = cx.update(|cx| {
        let projects = &o.shell.read(cx).workspace.projects;
        projects.iter().map(|p| p.root.clone()).collect::<Vec<_>>()
    });
    ask(cx, &o, roots.clone());
    assert_eq!(label(cx, o.window, "brings-folder-0"), "proj: 1 hook");
    let other = label(cx, o.window, "brings-folder-1");
    assert!(other.starts_with("other: Coris found no hooks"), "{other}");
    click(cx, o.window, "brings-folder-0");
    assert!(present(cx, o.window, "contents-page-0"));
    assert!(present(cx, o.window, "dialog"));
    click(cx, o.window, "dialog-confirm");
    cx.update(|cx| {
        let shell = o.shell.read(cx);
        assert!(roots.iter().all(|root| shell.is_trusted_folder(root)));
    });
}

/// The independent test of US2, and each of its answers.
#[gpui_kit::test]
fn a_changed_hook_is_asked_about_with_both_commands(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    assert!(!present(cx, o.window, "brings-bar"));

    write(&o.proj(), HOOK, &hook("two"));
    changed(cx, &o, ".claude");
    // Nothing opens by itself: the line waits, and needs nothing yet.
    let bar = |cx: &mut TestAppContext| label(cx, o.window, "brings-bar");
    wait_until(cx, "the line", |cx| present(cx, o.window, "brings-bar"));
    assert_eq!(bar(cx), "proj brings something new for agents. Review");
    assert!(!present(cx, o.window, "dialog"));
    assert_eq!(waiting(cx, &o), 0);

    send(cx, &o, &id, "more");
    cx.run_until_parked();
    let entry = label(cx, o.window, "brings-0");
    assert!(entry.starts_with("Changed hook, SessionStart, two, "));
    assert!(entry.ends_with("before one"), "{entry}");
    assert_eq!(waiting(cx, &o), 1);
    let review = format!("session-review-{}", id.0);
    assert!(present(cx, o.window, &review));
    // Cancel sends nothing: the message is in the box again.
    click(cx, o.window, "dialog-cancel");
    assert_eq!(composer(cx, &o, &id), "more");
    assert_eq!((prompts(&script).len(), waiting(cx, &o)), (1, 0));
    assert!(!present(cx, o.window, &review));
    assert!(present(cx, o.window, "brings-bar"));

    click(cx, o.window, "brings-review");
    click(cx, o.window, "dialog-without");
    assert_eq!(bar(cx), "Works without what proj brings: 1 hook. Review");
    let detail = format!("session-without-{}", id.0);
    assert!(present(cx, o.window, &detail));
    assert_eq!(waiting(cx, &o), 0);
    // The user may think again.
    click(cx, o.window, "brings-review");
    click(cx, o.window, "dialog-confirm");
    assert!(!present(cx, o.window, "brings-bar"));
    assert!(!present(cx, o.window, &detail));
}

/// US2.4: files that are as they were ask nothing.
#[gpui_kit::test]
fn the_line_goes_when_the_files_are_back(cx: &mut TestAppContext) {
    let o = open(cx, script(), |proj| write(proj, HOOK, &hook("one")));
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    write(&o.proj(), HOOK, &hook("two"));
    changed(cx, &o, ".claude");
    wait_until(cx, "the line", |cx| present(cx, o.window, "brings-bar"));
    write(&o.proj(), HOOK, &hook("one"));
    changed(cx, &o, ".claude");
    wait_until(cx, "it to go", |cx| !present(cx, o.window, "brings-bar"));
}

/// US2.7: a folder that was trusted before Coris kept lists.
#[gpui_kit::test]
fn a_folder_that_was_never_reviewed_shows_all_of_it(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = claude(cx, &o, "go");
    cx.run_until_parked();
    let entry = label(cx, o.window, "brings-0");
    assert!(entry.starts_with("Hook, SessionStart, one"), "{entry}");
    assert_eq!(
        label(cx, o.window, "brings-bar"),
        "proj brings something that agents run. Review"
    );
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the message", |_| prompts(&script) == ["go"]);
    wait_idle(cx, &o, &id);
    assert!(!present(cx, o.window, "brings-bar"));
}

/// US2.5: the files of the branch count, and the question names it.
#[gpui_kit::test]
fn a_worktree_names_its_branch(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| {
        write(proj, HOOK, &hook("one"));
        repo(proj);
    });
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    let tree = o.dir.path().canonicalize().unwrap().join("tree");
    let at = tree.to_str().unwrap();
    git(&o.proj(), &["worktree", "add", "-q", "-b", "fix", at]);
    write(&tree, HOOK, &hook("two"));
    let agents = agents(cx, &o);
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            let info = &mut a.session_mut(&id).unwrap().info;
            info.workdir = coris_agent::SessionWorkdir::Worktree {
                project: o.proj(),
                worktree: tree.clone(),
                branch: "fix".into(),
                base: "main".into(),
            };
            info.connected = false;
        })
    });
    send(cx, &o, &id, "more");
    cx.run_until_parked();
    assert_eq!(label(cx, o.window, "brings-worktree"), "Worktree on fix");
    assert!(label(cx, o.window, "brings-0").contains(", two, "));
}

/// An answer in one window counts in the other, when it is used.
#[gpui_kit::test]
fn a_question_goes_when_another_window_answered(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = claude(cx, &o, "go");
    cx.run_until_parked();
    assert!(present(cx, o.window, "dialog"));
    let folder = o.proj();
    let contents = coris_project::brings::read(&folder, &folder, &[]);
    let answers = super::answers_to(contents.runs(), true);
    cx.update(|cx| {
        let state = &o.shell.read(cx).state;
        state.answer_contents(&folder, &answers).unwrap();
    });
    with(cx, o.window, |w, _| w.activate_window());
    cx.run_until_parked();
    wait_until(cx, "the message", |_| prompts(&script) == ["go"]);
    assert!(!present(cx, o.window, "dialog"));
    wait_idle(cx, &o, &id);
}

/// The git panel asks through the window, and goes on by itself.
#[gpui_kit::test]
fn a_write_of_the_git_panel_shows_the_list(cx: &mut TestAppContext) {
    let o = open_proj(cx, |proj| {
        write(proj, HOOK, &hook("one"));
        repo(proj);
        write(proj, "README.md", "changed\n");
    });
    click(cx, o.window, "right-tab-Changes");
    let stage = "stage-proj-README.md";
    wait_until(cx, "the change", |cx| present(cx, o.window, stage));
    click(cx, o.window, stage);
    assert!(present(cx, o.window, "brings-0"));
    click(cx, o.window, "dialog-cancel");
    assert!(present(cx, o.window, stage) && !trusted(cx, &o));
    click(cx, o.window, stage);
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the file to be staged", |cx| {
        present(cx, o.window, "unstage-proj-README.md")
    });
    assert!(trusted(cx, &o));
}
