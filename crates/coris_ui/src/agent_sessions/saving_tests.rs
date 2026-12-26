//! Saving sessions beside the interface (`070`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use coris_agent::{
    Change, ChangeSource, Conversation, Entry, Restore, ReviewStore, SavedSession, SendState,
    SessionId, SessionInfo, SessionState, ToolCall, ToolKind, ToolStatus,
};
use coris_workspace::{StateStore, StoredSession, Workspace, WorkspaceKey};
use gpui_kit::component::Root;
use gpui_kit::component::input::TextareaState;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle};

use super::window_tests::{
    FAKE, agents, answered, entries, fake_agent, open_with, send, side_id, side_script, start,
    state, wait_idle, wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, with};
use crate::startup::Boot;
use coris_agent::testing::{Script, Step};

fn said(text: &str) -> Entry {
    Entry::Agent {
        text: text.into(),
        message_id: None,
        at: 1,
    }
}

fn asked(text: &str) -> Entry {
    Entry::User {
        message: coris_agent::OutgoingMessage::text(text),
        state: SendState::Sent,
        at: 1,
        message_id: None,
        fork_cursor: None,
        rewind_cursor: None,
        checkpoint: None,
        steered: false,
        remote: false,
    }
}

fn ran(id: usize, output: String) -> Entry {
    Entry::Tool(ToolCall {
        id: format!("t{id}"),
        kind: ToolKind::Run,
        title: "cargo test".into(),
        status: ToolStatus::Completed,
        locations: vec!["/w/src/main.rs".into()],
        line: None,
        command: Some("cargo test".into()),
        output: vec![output],
        diffs: vec![],
        added: 0,
        removed: 0,
        started_at: 1,
        ended_at: Some(2),
        subagent: None,
        parent: None,
        mcp: None,
        pictures: vec![],
    })
}

/// About `bytes` of turns: a message, a tool's output, an answer, the end.
fn turns(bytes: usize) -> Vec<Entry> {
    (0..bytes / 6_500)
        .flat_map(|i| {
            [
                asked("Fix the rounding of the refunds, please."),
                ran(i, "running 1 test\n".repeat(270)),
                said(&"The refund is rounded per line. ".repeat(60)),
                Entry::TurnEnd {
                    at: 5,
                    record: Default::default(),
                },
            ]
        })
        .collect()
}

/// A saved session of about `bytes`, a tenth of it in the review.
fn sample(info: &SessionInfo, bytes: usize) -> SavedSession {
    let mut review = ReviewStore::default();
    for i in 0..bytes / 400_000 {
        let before = "let total = net + tax;\n".repeat(870);
        let after = before.replacen("net", "gross", 1);
        let path = PathBuf::from(format!("/w/src/f{i}.rs"));
        review.record(
            i as u32 + 1,
            &path,
            Some(&before),
            Some(&after),
            ChangeSource::FsWrite,
        );
    }
    let conversation = Conversation::from_entries(turns(bytes * 9 / 10));
    let mut saved = SavedSession::from_live(info, &conversation, &review);
    saved.info.id = SessionId::new();
    saved
}

fn db(dir: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join("state.sqlite3")).unwrap()
}

/// Puts a session in the database as Coris wrote it before `070`.
fn put_old(dir: &Path, key: &WorkspaceKey, position: usize, saved: &SavedSession) {
    db(dir)
        .execute(
            "INSERT INTO agent_session (workspace_key, id, position, json) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                key.as_str(),
                saved.info.id.0,
                position as i64,
                serde_json::to_string(saved).unwrap()
            ],
        )
        .unwrap();
}

/// A window whose state database is the file in `<dir>/state`, with the
/// fake agent.
fn open_on_disk(
    cx: &mut TestAppContext,
    script: Script,
    fill: impl FnOnce(&Path, &WorkspaceKey),
) -> (Opened, PathBuf, WorkspaceKey) {
    let dir = tempfile::tempdir().unwrap();
    let proj = dir.path().join("proj");
    let user = dir.path().join("user");
    let state = dir.path().join("state");
    for d in [&proj, &user, &state] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(user.join("settings.json"), format!("{{ {FAKE} }}")).unwrap();
    let workspace = Workspace::single(proj);
    let key = workspace.key().unwrap();
    fill(&state, &key);
    let (window, shell) = open_window(cx, workspace, &user, &state);
    let o = Opened { window, shell, dir };
    fake_agent(cx, &o, script);
    (o, state, key)
}

fn open_window(
    cx: &mut TestAppContext,
    workspace: Workspace,
    user: &Path,
    state: &Path,
) -> (WindowHandle<Root>, Entity<crate::Shell>) {
    let store = Rc::new(StateStore::open(state).unwrap());
    let boot = Boot::for_test_sharing(workspace, user, store);
    crate::tests::open_boot(cx, 1200., 800., boot)
}

/// What a new Coris shows after `o`'s was killed now: a window on a copy of
/// the database's files as they are.
fn killed_and_opened(cx: &mut TestAppContext, o: &Opened, state: &Path, script: Script) -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("state");
    std::fs::create_dir_all(&copy).unwrap();
    for file in std::fs::read_dir(state).unwrap() {
        let file = file.unwrap();
        // The index of the log is made again by whoever opens it first.
        if !file.file_name().to_string_lossy().ends_with("-shm") {
            std::fs::copy(file.path(), copy.join(file.file_name())).unwrap();
        }
    }
    let user = o.dir.path().join("user");
    let (window, shell) = open_window(cx, Workspace::single(o.proj()), &user, &copy);
    let opened = Opened { window, shell, dir };
    fake_agent(cx, &opened, script);
    cx.run_until_parked();
    opened
}

fn restore(cx: &mut TestAppContext, o: &Opened) {
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.restore_sessions(w, cx))
    });
}

/// Lets the save loop go round: its pause, its steps, the write.
fn settle(cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.executor().advance_clock(super::SAVE_DELAY);
        cx.run_until_parked();
        for _ in 0..20 {
            cx.executor().advance_clock(super::SAVE_PAUSE);
            cx.run_until_parked();
        }
    }
}

/// The stored session `id`, as the next start reads it.
fn stored(
    cx: &mut TestAppContext,
    o: &Opened,
    key: &WorkspaceKey,
    id: &SessionId,
) -> Option<SavedSession> {
    let all = cx.update(|cx| o.shell.read(cx).state.load_sessions(key).unwrap());
    all.into_iter().find(|s| s.id() == id.0).map(|s| match s {
        StoredSession::Old { json, .. } => SavedSession::from_json(&json).unwrap(),
        StoredSession::Parts { rows, .. } => {
            SavedSession::from_rows(super::stored_rows(rows)).unwrap().0
        }
    })
}

fn stored_ids(cx: &mut TestAppContext, o: &Opened, key: &WorkspaceKey) -> Vec<String> {
    let all = cx.update(|cx| o.shell.read(cx).state.load_sessions(key).unwrap());
    all.iter().map(|s| s.id().to_owned()).collect()
}

fn says(saved: &SavedSession, words: &str) -> bool {
    saved
        .entries
        .iter()
        .any(|e| matches!(e, Entry::Agent { text, .. } if text.contains(words)))
}

/// Adds an entry as the agent's driver does.
fn add(cx: &mut TestAppContext, o: &Opened, id: &SessionId, entry: Entry) {
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let s = a.session_mut(id).unwrap();
            let at = s.conversation.entries().len();
            s.conversation.mirror(Change::Appended(at), entry);
            a.mark_dirty(id);
            cx.notify();
        })
    });
}

fn rename(cx: &mut TestAppContext, o: &Opened, id: &SessionId, title: &str) {
    let agents = agents(cx, o);
    cx.update(|cx| agents.update(cx, |a, cx| a.rename(id, title, cx)));
}

/// Changes with every commit of another connection to the file.
fn commits(db: &rusqlite::Connection) -> i64 {
    db.query_row("PRAGMA data_version", [], |r| r.get(0))
        .unwrap()
}

/// Saves what is marked as the save loop does and returns how long each
/// step held the interface's thread.
fn save(cx: &mut TestAppContext, o: &Opened) -> Vec<Duration> {
    let shell = o.shell.clone();
    let mut held = Vec::new();
    let mut time = |cx: &mut TestAppContext, step: &dyn Fn(&mut TestAppContext) -> bool| {
        let begun = Instant::now();
        let more = step(cx);
        held.push(begun.elapsed());
        more
    };
    while time(cx, &|cx| {
        cx.update(|cx| shell.update(cx, |s, cx| s.save_step(super::SAVE_BUDGET, cx)))
    }) {}
    // In the background in the app.
    cx.update(|cx| shell.read(cx).session_writer.clone()).run();
    time(cx, &|cx| {
        cx.update(|cx| shell.update(cx, |s, cx| s.saves_ended(cx)));
        false
    });
    held
}

/// SC-001, SC-002, SC-006 and SC-007 of `070`; see its quickstart.
#[gpui_kit::test]
#[ignore = "timing; run with --release -- --ignored --nocapture"]
fn saving_time(cx: &mut TestAppContext) {
    let info = {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        cx.update(|cx| agents.read(cx).session(&id).unwrap().info.clone())
    };
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let report = |what: &str, mut held: Vec<Duration>| {
        held.sort();
        println!(
            "  {what}: longest {:.2} ms, median {:.2} ms, {} steps",
            ms(*held.last().unwrap()),
            ms(held[held.len() / 2]),
            held.len()
        );
    };
    for (bytes, attempt) in [
        (600_000, false),
        (3_200_000, false),
        (9_700_000, false),
        (9_700_000, true),
    ] {
        let saved = sample(&info, bytes);
        let (o, dir, key) = open_on_disk(cx, Script::new(), |_, _| {});
        put_old(&dir, &key, 0, &saved);
        let begun = Instant::now();
        restore(cx, &o);
        println!("{bytes} bytes: restored in {:.1} ms", ms(begun.elapsed()));
        let id = saved.info.id.clone();
        let agents = agents(cx, &o);
        let turn = |cx: &mut TestAppContext, more: Vec<Entry>| {
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    let s = a.session_mut(&id).unwrap();
                    let at = s.conversation.entries().len();
                    for (i, entry) in more.into_iter().enumerate() {
                        s.conversation.mirror(Change::Appended(at + i), entry);
                    }
                    a.mark_dirty(&id);
                })
            })
        };
        turn(cx, turns(7_000));
        report("a turn ends, first save", save(cx, &o));
        let mut held = Vec::new();
        for _ in 0..20 {
            turn(cx, turns(7_000));
            held.extend(save(cx, &o));
        }
        report("a turn ends", held);
        let mut held = Vec::new();
        let at = cx.update(|cx| {
            agents
                .read(cx)
                .session(&id)
                .unwrap()
                .conversation
                .entries()
                .len()
        });
        for i in 1..=60 {
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    let change = if i == 1 {
                        Change::Appended(at)
                    } else {
                        Change::Changed(at)
                    };
                    let text = said(&"The refund is rounded. ".repeat(i * 40));
                    let s = a.session_mut(&id).unwrap();
                    s.conversation.mirror(change, text);
                    a.mark_dirty(&id);
                })
            });
            held.extend(save(cx, &o));
        }
        report("a message streams", held);
        cx.update(|cx| agents.update(cx, |a, cx| a.rename(&id, "Another name", cx)));
        let log = dir.join("state.sqlite3-wal");
        db(&dir)
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        report("a rename", save(cx, &o));
        println!("  a rename wrote {} bytes", log.metadata().unwrap().len());
        if attempt {
            turn(
                cx,
                vec![Entry::Restore(Box::new(Restore {
                    dropped: turns(5_000_000),
                    ..Default::default()
                }))],
            );
            report("an Earlier attempt of 5 MB", save(cx, &o));
        }
    }
    let (o, dir, key) = open_on_disk(cx, Script::new(), |_, _| {});
    for position in 0..5 {
        put_old(&dir, &key, position, &sample(&info, 9_700_000));
    }
    for what in ["first quit", "a quit after a turn in each", "later quit"] {
        restore(cx, &o);
        if what.contains("turn") {
            for id in stored_ids(cx, &o, &key) {
                for entry in turns(7_000) {
                    add(cx, &o, &SessionId(id.clone()), entry);
                }
            }
        }
        let shell = o.shell.clone();
        let begun = Instant::now();
        cx.update(|cx| shell.update(cx, |s, cx| s.stop_agents(cx)));
        println!("5 sessions, {what}: {:.1} ms", ms(begun.elapsed()));
        cx.update(|cx| {
            let agents = o.shell.read(cx).agents.clone();
            agents.update(cx, |a, _| a.forget_sessions())
        });
    }
}

#[gpui_kit::test]
fn a_rename_and_a_turn_write_only_what_changed(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["First."])]);
    let (o, dir, key) = open_on_disk(cx, script, |_, _| {});
    let id = start(cx, &o, "hello");
    wait_idle(cx, &o, &id);
    settle(cx);
    let before = entries(cx, &o, &id).len();
    assert_eq!(stored(cx, &o, &key, &id).unwrap().entries.len(), before);
    // Marked in the database: a row written again would lose its mark.
    let db = db(&dir);
    let marked = |db: &rusqlite::Connection| -> i64 {
        db.query_row(
            "SELECT count(*) FROM session_entry WHERE json LIKE ' %'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    db.execute("UPDATE session_entry SET json = ' ' || json", [])
        .unwrap();
    rename(cx, &o, &id, "Another name");
    settle(cx);
    assert_eq!(marked(&db), before as i64);
    let saved = stored(cx, &o, &key, &id).unwrap();
    assert_eq!(saved.info.title, "Another name");
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    settle(cx);
    assert_eq!(marked(&db), before as i64);
    let saved = stored(cx, &o, &key, &id).unwrap();
    assert_eq!(saved.entries, entries(cx, &o, &id));
}

#[gpui_kit::test]
fn sessions_whose_turns_end_together_are_all_saved(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["Ready."])]);
    let (o, _, key) = open_on_disk(cx, script, |_, _| {});
    let ids: Vec<SessionId> = (0..3).map(|_| start(cx, &o, "go")).collect();
    for id in &ids {
        wait_idle(cx, &o, id);
    }
    settle(cx);
    for id in &ids {
        assert!(says(&stored(cx, &o, &key, id).unwrap(), "Ready."));
    }
    let order: Vec<String> = ids.iter().map(|id| id.0.clone()).collect();
    assert_eq!(stored_ids(cx, &o, &key), order);
}

#[gpui_kit::test]
fn clear_leaves_nothing_of_the_old_conversation_in_the_saved_copy(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["Before."])]);
    let (o, _, key) = open_on_disk(cx, script, |_, _| {});
    let id = start(cx, &o, "go");
    wait_idle(cx, &o, &id);
    settle(cx);
    let agents = agents(cx, &o);
    let copy = with(cx, o.window, |w, cx| {
        let composer = cx.new(|cx| TextareaState::new(w, cx));
        agents.update(cx, |a, cx| a.clear(&id, composer, cx).unwrap())
    });
    settle(cx);
    assert!(!says(&stored(cx, &o, &key, &id).unwrap(), "Before."));
    assert!(says(&stored(cx, &o, &key, &copy).unwrap(), "Before."));
}

/// A side chat is not kept, and is once it becomes a session (`029`).
#[gpui_kit::test]
fn a_side_chat_is_saved_once_it_is_kept(cx: &mut TestAppContext) {
    let (o, _, key) = open_on_disk(cx, side_script(), |_, _| {});
    let main = start(cx, &o, "hello");
    wait_idle(cx, &o, &main);
    click(cx, o.window, "side-chat-button");
    let side = side_id(cx, &o, &main);
    send(cx, &o, &side, "why");
    wait_until(cx, "the answer", |cx| answered(cx, &o, &side));
    settle(cx);
    assert_eq!(stored_ids(cx, &o, &key), std::slice::from_ref(&main.0));
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.keep_side_chat(&main, cx)));
    settle(cx);
    assert_eq!(stored_ids(cx, &o, &key), [main.0, side.0.clone()]);
    assert!(says(&stored(cx, &o, &key, &side).unwrap(), "Because 402"));
}

/// US2.1, US2.5: a turn is saved while it runs, a growing message with it,
/// and an agent that waits causes no write.
#[gpui_kit::test]
fn a_running_turn_is_saved_and_a_waiting_one_writes_nothing(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt(
        "*",
        vec![
            Step::say("m", &["Looking "]),
            Step::ask_command("t1", "ls"),
            Step::WaitCancel,
        ],
    );
    let (o, dir, key) = open_on_disk(cx, script, |_, _| {});
    let id = start(cx, &o, "go");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    settle(cx);
    assert!(says(&stored(cx, &o, &key, &id).unwrap(), "Looking"));
    let db = db(&dir);
    let before = commits(&db);
    settle(cx);
    assert_eq!(commits(&db), before);
    // The message grows: one commit a second, with the newest text.
    let at = entries(cx, &o, &id).len();
    add(cx, &o, &id, said("a"));
    settle(cx);
    let agents = agents(cx, &o);
    for text in ["a b", "a b c", "a b c d"] {
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                let s = a.session_mut(&id).unwrap();
                s.conversation.mirror(Change::Changed(at), said(text));
                a.mark_dirty(&id);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }
    let before = commits(&db);
    settle(cx);
    assert_eq!(commits(&db), before + 1);
    assert!(says(&stored(cx, &o, &key, &id).unwrap(), "a b c d"));
}

/// US2.2, US2.3: what a killed Coris leaves reads as a cancelled turn whose
/// changes can be decided on.
#[gpui_kit::test]
fn a_killed_coris_comes_back_with_the_running_turn(cx: &mut TestAppContext) {
    let (o, dir, _) = open_on_disk(cx, Script::new(), |_, _| {});
    let file = o.proj().join("a.txt");
    std::fs::write(&file, "old\n").unwrap();
    let edit = |text: &str| Step::Write {
        path: file.clone(),
        text: text.into(),
    };
    let script = Script::new().on_prompt(
        "*",
        vec![
            edit("new\n"),
            Step::say("m", &["Half way"]),
            Step::tool("t", ToolKind::Run, "cargo test", ToolStatus::Running),
            Step::WaitCancel,
        ],
    );
    fake_agent(cx, &o, script);
    let id = start(cx, &o, "go");
    wait_until(cx, "the tool", |cx| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::Tool(t) if t.id == "t"))
    });
    settle(cx);
    let script = Script::new()
        .on_prompt("*", vec![edit("newer\n"), Step::say("n", &["Again."])])
        .supports_load(true, Vec::new());
    let log = script.clone();
    let next = killed_and_opened(cx, &o, &dir, script);
    assert_eq!(state(cx, &next, &id), SessionState::Idle);
    let shown = entries(cx, &next, &id);
    assert!(
        shown.iter().any(
            |e| matches!(e, Entry::Tool(t) if t.id == "t" && t.status == ToolStatus::Cancelled)
        )
    );
    assert_eq!(shown.last(), Some(&Entry::TurnSummary { turn: 1 }));
    assert!(log.calls().is_empty(), "{:?}", log.calls());
    // Reject brings the file back.
    let shell = next.shell.clone();
    with(cx, next.window, |w, cx| {
        shell.update(cx, |s, cx| s.reject_review(&id, 1, None, None, w, cx))
    });
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "old\n");
    // The next turn has a number of its own.
    send(cx, &next, &id, "again");
    wait_until(cx, "the change", |cx| {
        let agents = agents(cx, &next);
        cx.update(|cx| {
            let agents = agents.read(cx);
            agents.session(&id).unwrap().review.turns() == [1, 2]
        })
    });
}

/// US3.1, SC-004: the last message is there, however Coris is left.
#[gpui_kit::test]
fn leaving_right_after_a_turn_keeps_its_last_message(cx: &mut TestAppContext) {
    let (o, dir, key) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    let shell = o.shell.clone();
    for i in 0..50 {
        // At any point of the save loop.
        if i % 3 == 0 {
            cx.executor().advance_clock(super::SAVE_DELAY);
        }
        add(cx, &o, &id, said(&format!("message {i}.")));
        if i % 2 == 0 {
            cx.executor().advance_clock(super::SAVE_DELAY);
            cx.update(|cx| shell.update(cx, |s, cx| s.save_step(super::SAVE_BUDGET, cx)));
            add(cx, &o, &id, said(&format!("last {i}.")));
        }
        cx.update(|cx| shell.update(cx, |s, cx| s.stop_agents(cx)));
        let saved = stored(cx, &o, &key, &id).unwrap();
        assert_eq!(saved.entries, entries(cx, &o, &id), "{i}");
    }
    // Nothing changed: leaving again writes nothing.
    let db = db(&dir);
    let before = commits(&db);
    cx.update(|cx| shell.update(cx, |s, cx| s.stop_agents(cx)));
    assert_eq!(commits(&db), before);
    // Another workspace opens in the window, then this one again.
    add(cx, &o, &id, said("the very last."));
    let other = o.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    for folder in [other, o.proj()] {
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| {
                s.open_workspace(Workspace::single(folder), w, cx)
            })
        });
        cx.run_until_parked();
    }
    assert_eq!(entries(cx, &o, &id).last(), Some(&said("the very last.")));
}

#[gpui_kit::test]
fn a_session_deleted_during_its_save_stays_deleted(cx: &mut TestAppContext) {
    let (o, _, key) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    settle(cx);
    add(cx, &o, &id, said("more"));
    let shell = o.shell.clone();
    // The save is queued and not written yet.
    cx.update(|cx| shell.update(cx, |s, cx| s.save_step(Duration::MAX, cx)));
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.delete(&id, cx)));
    settle(cx);
    assert!(stored_ids(cx, &o, &key).is_empty());
}

/// US3.3, FR-007: a workspace that gets another key takes the newest
/// content along.
#[gpui_kit::test]
fn a_workspace_with_a_new_name_has_the_newest_content(cx: &mut TestAppContext) {
    let (o, _, _) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    settle(cx);
    let shell = o.shell.clone();
    let other = o.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let key = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).workspace.key().unwrap());
    let half_saved = |cx: &mut TestAppContext, text: &str| {
        add(cx, &o, &id, said(&format!("{text} queued")));
        cx.update(|cx| shell.update(cx, |s, cx| s.save_step(Duration::MAX, cx)));
        add(cx, &o, &id, said(&format!("{text} newest")));
    };
    let mut keys = vec![key(cx)];
    // A second folder: an Untitled workspace.
    half_saved(cx, "folder");
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.try_add_folder(other, w, cx).unwrap())
    });
    keys.push(key(cx));
    let saved = stored(cx, &o, &keys[1], &id).unwrap();
    assert!(says(&saved, "folder queued") && says(&saved, "folder newest"));
    // Saved as a file, then as another one.
    for name in ["one", "two"] {
        half_saved(cx, name);
        let path = o.dir.path().join(name);
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| assert!(s.save_workspace_as(path, w, cx)))
        });
        settle(cx);
        keys.push(key(cx));
        let saved = stored(cx, &o, keys.last().unwrap(), &id).unwrap();
        assert_eq!(saved.entries, entries(cx, &o, &id), "{name}");
    }
    keys.dedup();
    assert_eq!(keys.len(), 4);
}

/// The copy to the new name fails: the next save writes it whole.
#[gpui_kit::test]
fn sessions_that_were_not_copied_are_saved_under_the_new_name(cx: &mut TestAppContext) {
    let (o, dir, old) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    add(cx, &o, &id, said("first"));
    settle(cx);
    let db = db(&dir);
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON session_head
         BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .unwrap();
    let other = o.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let shell = o.shell.clone();
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| s.try_add_folder(other, w, cx).unwrap())
    });
    let key = cx.update(|cx| shell.read(cx).workspace.key().unwrap());
    assert_ne!(key, old);
    assert!(stored(cx, &o, &key, &id).is_none());
    db.execute_batch("DROP TRIGGER refuse;").unwrap();
    add(cx, &o, &id, said("second"));
    settle(cx);
    let saved = stored(cx, &o, &key, &id).unwrap();
    assert_eq!(saved.entries, entries(cx, &o, &id));
}

/// US3.4: told once, kept, and tried again with the next change.
#[gpui_kit::test]
fn a_failed_save_is_told_once_and_its_changes_kept(cx: &mut TestAppContext) {
    let (o, dir, key) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    settle(cx);
    let db = db(&dir);
    let refuse = |on: bool| {
        let sql = "CREATE TRIGGER refuse BEFORE UPDATE ON session_head
                   BEGIN SELECT RAISE(ABORT, 'disk full'); END;";
        db.execute_batch(if on { sql } else { "DROP TRIGGER refuse;" })
            .unwrap();
    };
    let told = |cx: &mut TestAppContext| {
        let all = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
        all.iter()
            .filter(|t| t.contains("Could not save a session") && t.contains("disk full"))
            .count()
    };
    refuse(true);
    let kept = stored(cx, &o, &key, &id).unwrap().entries.len();
    for text in ["one", "two", "three"] {
        add(cx, &o, &id, said(text));
        settle(cx);
        // Dismissed, it does not come back with the next try.
        assert_eq!(told(cx), usize::from(text == "one"), "{text}");
        if text == "one" {
            click(cx, o.window, "toast-0-dismiss");
        }
    }
    assert_eq!(stored(cx, &o, &key, &id).unwrap().entries.len(), kept);
    // Not tried again until something changes.
    refuse(false);
    settle(cx);
    assert_eq!(stored(cx, &o, &key, &id).unwrap().entries.len(), kept);
    rename(cx, &o, &id, "Another name");
    settle(cx);
    let saved = stored(cx, &o, &key, &id).unwrap();
    assert_eq!(saved.entries, entries(cx, &o, &id));
    // It worked in between: the next failure is told again.
    refuse(true);
    add(cx, &o, &id, said("four"));
    settle(cx);
    assert_eq!(told(cx), 1);
    // Quitting tries once more.
    refuse(false);
    cx.update(|cx| o.shell.update(cx, |s, cx| s.stop_agents(cx)));
    assert!(says(&stored(cx, &o, &key, &id).unwrap(), "four"));
}

#[gpui_kit::test]
fn a_session_gone_from_the_database_is_saved_whole_again(cx: &mut TestAppContext) {
    let (o, dir, key) = open_on_disk(cx, Script::new(), |_, _| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    add(cx, &o, &id, said("first"));
    settle(cx);
    db(&dir)
        .execute_batch("DELETE FROM session_head; DELETE FROM session_entry;")
        .unwrap();
    add(cx, &o, &id, said("second"));
    cx.update(|cx| o.shell.update(cx, |s, cx| s.flush_sessions(cx)));
    let saved = stored(cx, &o, &key, &id).unwrap();
    assert!(says(&saved, "first") && says(&saved, "second"));
    let toasts = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
    assert!(toasts.is_empty(), "{toasts:?}");
}

/// US4: a database of v0.1.0-alpha.20.
#[gpui_kit::test]
fn sessions_of_an_earlier_coris_open_and_go_on(cx: &mut TestAppContext) {
    const OLD: &str = include_str!("../../../coris_workspace/tests/fixtures/state-alpha20.sql");
    let (o, dir, key) = open_on_disk(cx, Script::new(), |dir, key| {
        let sql = OLD.replace("KEY'", &format!("{}'", key.as_str()));
        db(dir).execute_batch(&sql).unwrap();
    });
    let db = db(&dir);
    let rows = |table: &str| -> Vec<(String, String)> {
        db.prepare(&format!("SELECT id, json FROM {table} ORDER BY position"))
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let old = rows("agent_session");
    assert_eq!(old.len(), 8);
    let agents = agents(cx, &o);
    let shown = |cx: &mut TestAppContext| -> Vec<SavedSession> {
        cx.update(|cx| {
            agents
                .read(cx)
                .sessions()
                .iter()
                .map(|s| {
                    let mut saved = SavedSession::from_live(&s.info, &s.conversation, &s.review);
                    saved.comments = s.comments.clone();
                    saved
                })
                .collect()
        })
    };
    let before = shown(cx);
    let expected: Vec<SavedSession> = old[..7]
        .iter()
        .map(|(_, json)| SavedSession::from_json(json).unwrap())
        .collect();
    assert_eq!(before, expected);
    let notices = cx.update(|cx| o.shell.read(cx).notices.clone());
    assert!(notices.iter().any(|n| n.contains("s-1700000000000-7")));
    // Opened and left without a change: nothing is converted (US4.2).
    cx.update(|cx| o.shell.update(cx, |s, cx| s.stop_agents(cx)));
    assert_eq!(rows("agent_session"), old);
    assert!(rows("session_head").is_empty());
    // Each one changes: the old row goes, the content stays.
    for saved in &before {
        rename(cx, &o, &saved.info.id, &format!("{}!", saved.info.title));
    }
    settle(cx);
    assert_eq!(
        rows("agent_session"),
        old[7..],
        "the unreadable one is kept"
    );
    assert_eq!(rows("session_head").len(), 7);
    for mut saved in before {
        saved.info.title += "!";
        saved.info.title_set_by_user = true;
        assert_eq!(stored(cx, &o, &key, &saved.info.id), Some(saved));
    }
}

/// Two windows on one database save at the same time.
#[gpui_kit::test]
fn two_windows_save_their_own_sessions(cx: &mut TestAppContext) {
    let first = open_with(cx, Script::new(), "", |_| {});
    let second = super::window_tests::open_second_with(cx, &first, Script::new());
    for o in [&first, &second] {
        let id = start(cx, o, "");
        wait_idle(cx, o, &id);
        add(cx, o, &id, said("mine"));
    }
    settle(cx);
    for o in [&first, &second] {
        let key = cx.update(|cx| o.shell.read(cx).workspace.key().unwrap());
        assert_eq!(stored_ids(cx, o, &key).len(), 1);
    }
}
