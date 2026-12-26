//! More folders than one, in the draft and in a session (`085` US4).

use std::path::{Path, PathBuf};

use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionId, SessionState};
use gpui_kit::TestAppContext;

use super::super::window_tests::{
    agents, entries, fake_agent, index_of, open_with, pick, repo, selected, send, send_draft,
    start, state, type_task, wait_idle, wait_until,
};
use crate::files::tests::{Opened, write};
use crate::git_panel::tests::{click, label, present, with};
use crate::testing::tests::toasts;

fn script() -> Script {
    let mut script = Script::new()
        .supports_load(true, Vec::new())
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    script.folders = true;
    script.resume = true;
    script
}

/// A folder beside the project, by its real path.
fn beside(o: &Opened, name: &str) -> PathBuf {
    let dir = o.dir.path().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn trust(cx: &mut TestAppContext, o: &Opened, folder: &Path, on: bool) {
    let folder = folder.to_path_buf();
    with(cx, o.window, |w, cx| {
        o.shell
            .update(cx, |s, cx| s.set_folder_trust(folder, on, w, cx))
    });
    cx.run_until_parked();
}

/// The folders of the open requests, in order.
fn told(script: &Script) -> Vec<Vec<PathBuf>> {
    let calls = script.calls();
    let of = calls
        .iter()
        .filter_map(|c| c.strip_prefix("folders:")?.split_once(':'));
    of.map(|(_, paths)| {
        let paths = paths.split(',').filter(|p| !p.is_empty());
        paths.map(PathBuf::from).collect()
    })
    .collect()
}

/// The folder the dialog of the system would give.
fn add_to_draft(cx: &mut TestAppContext, o: &Opened, folder: &Path) {
    with(cx, o.window, |w, cx| {
        o.shell
            .update(cx, |s, cx| s.add_draft_folder(folder, w, cx))
    });
    cx.run_until_parked();
}

fn add_to_session(cx: &mut TestAppContext, o: &Opened, id: &SessionId, folder: &Path) {
    with(cx, o.window, |w, cx| {
        o.shell
            .update(cx, |s, cx| s.add_session_folder(id, folder, w, cx))
    });
    cx.run_until_parked();
}

fn folders(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<PathBuf> {
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents
            .read(cx)
            .session(id)
            .unwrap()
            .info
            .extra_folders
            .clone()
    })
}

fn until_folders(cx: &mut TestAppContext, o: &Opened, id: &SessionId, want: &[PathBuf]) {
    wait_until(cx, "the folders", |cx| folders(cx, o, id) == want);
}

fn lines(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
    entries(cx, o, id)
        .into_iter()
        .filter_map(|e| match e {
            Entry::Notice(coris_agent::Notice::Folders(text)) => Some(text),
            _ => None,
        })
        .collect()
}

fn open_draft(cx: &mut TestAppContext, o: &Opened) {
    click(cx, o.window, "new-session");
    pick(cx, o, "draft-agent", "draft-agent-fake");
    pick(cx, o, "draft-where", "draft-where-folder");
}

/// A session that works in `folder` too, idle.
fn started_with(cx: &mut TestAppContext, o: &Opened, folder: &Path) -> SessionId {
    trust(cx, o, folder, true);
    let id = start(cx, o, "");
    wait_idle(cx, o, &id);
    add_to_session(cx, o, &id, folder);
    until_folders(cx, o, &id, &[folder.to_path_buf()]);
    wait_idle(cx, o, &id);
    id
}

/// US4.1, 4.3: a folder is added to the draft once it is trusted, and the
/// agent hears of it with the first request.
#[gpui_kit::test]
fn a_folder_joins_the_draft_once_it_is_trusted(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let web = beside(&o, "web");
    open_draft(cx, &o);
    add_to_draft(cx, &o, &web);
    assert!(present(cx, o.window, "dialog"), "it asks for trust");
    assert!(present(cx, o.window, "brings-list"));
    // Cancel adds nothing and trusts nothing.
    click(cx, o.window, "dialog-cancel");
    let summary = |cx: &mut TestAppContext| {
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
        cx.update(|cx| draft.read(cx).summary(cx))
    };
    assert!(!summary(cx).contains("web"));
    assert!(!cx.update(|cx| o.shell.read(cx).is_trusted_folder(&web)));

    add_to_draft(cx, &o, &web);
    click(cx, o.window, "dialog-confirm");
    let text = summary(cx);
    assert!(
        text.ends_with(". Also in web, directly in that folder"),
        "{text}"
    );
    // Listed under "Also work in", where it is taken off.
    click(cx, o.window, "draft-folder");
    assert!(present(cx, o.window, "draft-menu"), "the menu");
    assert_eq!(label(cx, o.window, "draft-also-0"), "web");
    click(cx, o.window, "draft-also-0");
    assert!(!summary(cx).contains("web"));
    add_to_draft(cx, &o, &web);
    assert!(summary(cx).contains("web"));
    assert!(!present(cx, o.window, "dialog"), "it is trusted already");
    click(cx, o.window, "draft-folder");

    type_task(cx, o.window, "hello");
    send_draft(cx, &o);
    wait_until(cx, "the session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    let id = selected(cx, &o);
    wait_idle(cx, &o, &id);
    assert_eq!(folders(cx, &o, &id), std::slice::from_ref(&web));
    assert_eq!(told(&script).last().unwrap(), &[web]);
    assert_eq!(label(cx, o.window, "composer-folders"), "2 folders");
}

/// A folder inside the session's own, and one that holds an added one.
#[gpui_kit::test]
fn a_folder_that_is_there_already_is_refused(cx: &mut TestAppContext) {
    let o = open_with(cx, script(), "", |proj| write(proj, "sub/a.txt", ""));
    open_draft(cx, &o);
    let sub = o.proj().join("sub");
    add_to_draft(cx, &o, &sub);
    assert!(!present(cx, o.window, "dialog"));
    let toasts = toasts(cx, &o);
    assert!(
        toasts.iter().any(|t| t.contains("sub was not added.")),
        "{toasts:?}"
    );
}

/// US4.8: attempts and an agent with one folder say why there is no more.
#[gpui_kit::test]
fn the_draft_says_why_there_is_one_folder_only(cx: &mut TestAppContext) {
    let mut one = script();
    one.folders = false;
    let o = open_with(cx, one, "", repo);
    let web = beside(&o, "web");
    trust(cx, &o, &web, true);
    open_draft(cx, &o);
    add_to_draft(cx, &o, &web);
    let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
    cx.update(|cx| {
        draft.update(cx, |d, cx| {
            d.attempts = vec!["fake".into()];
            cx.notify();
        })
    });
    click(cx, o.window, "draft-folder");
    assert_eq!(
        label(cx, o.window, "draft-also-refused"),
        "Attempts work in their own worktrees only"
    );
    click(cx, o.window, "draft-folder");
    cx.update(|cx| {
        draft.update(cx, |d, cx| {
            d.attempts.clear();
            cx.notify();
        })
    });
    send_draft(cx, &o);
    wait_until(cx, "the session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    let id = selected(cx, &o);
    wait_idle(cx, &o, &id);
    // The agent said so by now: the session has its own folder only, and
    // the next draft and the "+" menu say it before.
    assert!(folders(cx, &o, &id).is_empty());
    click(cx, o.window, "composer-attach");
    let row = label(cx, o.window, "plus-folder");
    assert!(row.contains("Fake works in one folder only"), "{row}");
    click(cx, o.window, "plus-folder");
    assert!(!present(cx, o.window, "folders-menu"));
    open_draft(cx, &o);
    click(cx, o.window, "draft-folder");
    assert_eq!(
        label(cx, o.window, "draft-also-refused"),
        "Fake works in one folder only"
    );
}

/// US4.2, 4.6: added and removed between turns, from the "+" menu's list.
#[gpui_kit::test]
fn a_folder_is_added_to_a_session_and_removed(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let web = beside(&o, "web");
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    assert!(!present(cx, o.window, "composer-folders"));
    click(cx, o.window, "composer-attach");
    click(cx, o.window, "plus-folder");
    assert!(present(cx, o.window, "session-folder-own"));
    add_to_session(cx, &o, &id, &web);
    click(cx, o.window, "dialog-confirm");
    until_folders(cx, &o, &id, std::slice::from_ref(&web));
    assert_eq!(label(cx, o.window, "composer-folders"), "2 folders");
    assert_eq!(
        label(cx, o.window, "folders-footer"),
        "Checkpoints do not cover web."
    );
    assert_eq!(told(&script).last().unwrap(), std::slice::from_ref(&web));
    wait_idle(cx, &o, &id);
    click(cx, o.window, "session-folder-remove-0");
    until_folders(cx, &o, &id, &[]);
    assert!(!present(cx, o.window, "composer-folders"));
    assert!(told(&script).last().unwrap().is_empty());
    // The folder itself is left as it is.
    assert!(web.is_dir());
}

/// US4.4: during a turn the change waits, and Cancel takes it back.
#[gpui_kit::test]
fn a_folder_added_during_a_turn_waits_for_its_end(cx: &mut TestAppContext) {
    let mut script = script().on_prompt("long", vec![Step::WaitFor("on".into())]);
    script.prompts.rotate_right(1);
    let o = open_with(cx, script.clone(), "", |_| {});
    let web = beside(&o, "web");
    trust(cx, &o, &web, true);
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    send(cx, &o, &id, "long");
    wait_until(cx, "the turn", |cx| {
        state(cx, &o, &id) == SessionState::Running
    });
    let waits = |cx: &mut TestAppContext| {
        wait_until(cx, "the line", |cx| {
            present(cx, o.window, "folders-waiting")
        });
        assert_eq!(
            label(cx, o.window, "folders-waiting"),
            "web is added after this turn"
        );
    };
    add_to_session(cx, &o, &id, &web);
    waits(cx);
    assert!(!present(cx, o.window, "folders-now"), "not during a turn");
    click(cx, o.window, "folders-keep");
    wait_until(cx, "the line to go", |cx| {
        !present(cx, o.window, "folders-waiting")
    });
    add_to_session(cx, &o, &id, &web);
    waits(cx);
    assert!(folders(cx, &o, &id).is_empty());
    script.release("on");
    until_folders(cx, &o, &id, std::slice::from_ref(&web));
    assert!(!present(cx, o.window, "folders-waiting"));
}

/// US4.4: background work is waited for, and "Add Now" names what ends.
#[gpui_kit::test]
fn add_now_names_the_background_work_that_ends(cx: &mut TestAppContext) {
    let mut script = script().on_prompt(
        "serve",
        vec![
            Step::in_background("t", "pnpm dev"),
            Step::background(&["t"]),
        ],
    );
    script.prompts.rotate_right(1);
    script.v2 = true;
    let o = open_with(cx, script, "", |_| {});
    let web = beside(&o, "web");
    trust(cx, &o, &web, true);
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    send(cx, &o, &id, "serve");
    wait_until(cx, "the task", |cx| present(cx, o.window, "task-card-t"));
    wait_idle(cx, &o, &id);
    add_to_session(cx, &o, &id, &web);
    wait_until(cx, "the line", |cx| present(cx, o.window, "folders-now"));
    assert_eq!(
        label(cx, o.window, "folders-waiting"),
        "web is added when the background tasks have ended"
    );
    click(cx, o.window, "folders-now");
    assert_eq!(
        label(cx, o.window, "dialog-tasks"),
        "1 background task will stop: pnpm dev."
    );
    click(cx, o.window, "dialog-cancel");
    assert!(folders(cx, &o, &id).is_empty());
    click(cx, o.window, "folders-now");
    click(cx, o.window, "dialog-confirm");
    until_folders(cx, &o, &id, &[web]);
    let agents = agents(cx, &o);
    assert_eq!(cx.update(|cx| agents.read(cx).task_count()), 0);
}

/// US4.7: a saved session comes back without the folders that are gone or
/// no longer trusted, and says so.
#[gpui_kit::test]
fn a_reopened_session_leaves_out_what_is_gone_or_not_trusted(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let all: Vec<PathBuf> = ["web", "docs", "api"].map(|n| beside(&o, n)).into();
    let id = started_with(cx, &o, &all[0]);
    for (i, folder) in all.iter().enumerate().skip(1) {
        trust(cx, &o, folder, true);
        add_to_session(cx, &o, &id, folder);
        until_folders(cx, &o, &id, &all[..=i]);
        wait_idle(cx, &o, &id);
    }
    // Saved, and the window opened again.
    let agents = agents(cx, &o);
    cx.update(|cx| o.shell.update(cx, |s, cx| s.flush_sessions(cx)));
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.shutdown_all();
            a.sessions.clear();
            a.selected = None;
        })
    });
    std::fs::remove_dir(&all[1]).unwrap();
    trust(cx, &o, &all[2], false);
    with(cx, o.window, |w, cx| {
        o.shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
    cx.run_until_parked();
    assert_eq!(folders(cx, &o, &id), all, "nothing is asked of an agent");
    click(cx, o.window, &format!("session-{}", id.0));
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    assert_eq!(folders(cx, &o, &id), all[..1]);
    assert_eq!(told(&script).last().unwrap(), &all[..1]);
    let lines = lines(cx, &o, &id);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("docs") && lines[0].contains("api") && !lines[0].contains("web"),
        "{lines:?}"
    );
}

/// FR-015: trust taken away takes the folder from an open session.
#[gpui_kit::test]
fn a_folder_no_longer_trusted_leaves_the_session(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let web = beside(&o, "web");
    let id = started_with(cx, &o, &web);
    trust(cx, &o, &web, false);
    until_folders(cx, &o, &id, &[]);
    assert!(told(&script).last().unwrap().is_empty());
}

/// US4.5, FR-018: a change in an added folder shows with the folder's name,
/// is reviewed and rejected there, and Restore leaves it alone.
#[gpui_kit::test]
fn a_change_in_an_added_folder_is_reviewed_and_not_restored(cx: &mut TestAppContext) {
    let o = open_with(cx, Script::new(), "", |proj| {
        write(proj, "a.txt", "old\n");
        repo(proj);
    });
    let web = beside(&o, "web");
    let (own, added) = (o.proj().join("a.txt"), web.join("b.txt"));
    std::fs::write(&added, "old\n").unwrap();
    let to = |path: &Path| Step::Write {
        path: path.to_path_buf(),
        text: "new\n".into(),
    };
    let mut script = script().on_prompt("edit", vec![to(&own), to(&added)]);
    script.prompts.rotate_right(1);
    fake_agent(cx, &o, script);
    let id = started_with(cx, &o, &web);
    send(cx, &o, &id, "edit");
    wait_until(cx, "the changes", |cx| {
        present(cx, o.window, "changes-count")
            && label(cx, o.window, "changes-count") == "2 files changed"
    });
    wait_idle(cx, &o, &id);
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    assert_eq!((read(&own), read(&added)), ("new\n".into(), "new\n".into()));

    // Restore names the folder it does not touch.
    let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
    wait_until(cx, "the checkpoint", |cx| {
        present(cx, o.window, &format!("restore-checkpoint-{ix}"))
    });
    click(cx, o.window, &format!("restore-checkpoint-{ix}"));
    wait_until(cx, "the dialog", |cx| {
        present(cx, o.window, "dialog-restore-folders")
    });
    let line = label(cx, o.window, "dialog-restore-folders");
    assert!(line.contains("web"), "{line}");
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the code back", |_| read(&own) == "old\n");
    assert_eq!(read(&added), "new\n");

    // What is left is the change in the added folder.
    click(cx, o.window, "review-diff");
    wait_until(cx, "the review", |cx| {
        present(cx, o.window, "review-change-0")
    });
    let names: Vec<PathBuf> = cx.update(|cx| {
        let tabs = o.shell.read(cx).diffs.read(cx).tabs();
        let diffs = tabs.iter().flat_map(|t| &t.data.diffs);
        diffs.map(|d| d.path.clone()).collect()
    });
    assert!(names.contains(&"web/b.txt".into()), "{names:?}");
    click(cx, o.window, "review-reject-all");
    assert_eq!(read(&added), "old\n");
}
