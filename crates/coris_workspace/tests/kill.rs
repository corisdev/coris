//! A killed Coris leaves a sound database with whole sessions (`070` US2.4,
//! FR-005).

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use coris_workspace::session_writer::{Job, SessionRows, SessionWriter};
use coris_workspace::{StateStore, StoredSession, WorkspaceKey};

const CHILD: &str = "CORIS_KILL_TEST_DIR";
const ENTRIES: usize = 40;

fn key() -> WorkspaceKey {
    WorkspaceKey::folder(Path::new("/nowhere/w"))
}

fn save(writer: &SessionWriter, id: &str, rows: SessionRows) {
    writer.push(Job::Save {
        key: key(),
        id: id.into(),
        position: 0,
        rows: Box::new(move || Ok(rows)),
    });
    writer.run();
    for done in writer.take_done() {
        done.result.unwrap();
    }
}

/// An entry names the save that wrote it; large enough for several batches
/// in a whole save.
fn entry(save: usize) -> String {
    format!("{save} {}", "x".repeat(60_000))
}

/// The save that last wrote entry `ix`, when save `last` is the newest: the
/// first one, 0, writes all, each later one a single entry.
fn written_by(ix: usize, last: usize) -> usize {
    (1..=last).rev().find(|n| n % ENTRIES == ix).unwrap_or(0)
}

/// Every session `dir` holds, each checked to be as one save left it: its
/// id and newest save.
fn sessions(dir: &Path) -> Vec<(String, usize)> {
    let store = StateStore::open(dir).unwrap();
    let all = store.load_sessions(&key()).unwrap();
    all.into_iter()
        .map(|session| {
            let StoredSession::Parts { id, rows } = session else {
                panic!("saved in parts");
            };
            let last: usize = rows.head.parse().unwrap();
            assert_eq!(rows.entries.len(), ENTRIES, "{id} at {last}");
            for (at, (ix, json)) in rows.entries.iter().enumerate() {
                assert_eq!(*ix, at);
                assert!(*json == entry(written_by(at, last)), "{id} {at} at {last}");
            }
            (id, last)
        })
        .collect()
}

/// Saves until it is killed: a new session whole, then parts of it.
fn save_for_ever(dir: &Path) {
    let writer = StateStore::open(dir).unwrap().session_writer();
    println!("\nsaving");
    let mut n = 0;
    loop {
        n += 1;
        let id = format!("s{n}-{}", std::process::id());
        for last in 0..60 {
            let entries = if last == 0 {
                (0..ENTRIES).map(|ix| (ix, entry(0))).collect()
            } else {
                vec![(last % ENTRIES, entry(last))]
            };
            let rows = SessionRows {
                whole: last == 0,
                head: last.to_string(),
                len: ENTRIES,
                entries,
                files: vec![],
                tasks: vec![],
            };
            save(&writer, &id, rows);
        }
    }
}

#[test]
fn a_killed_process_leaves_whole_sessions() {
    if let Some(dir) = std::env::var_os(CHILD) {
        return save_for_ever(Path::new(&dir));
    }
    let dir = tempfile::tempdir().unwrap();
    let mut cut_short = 0;
    for round in 0..20 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["a_killed_process_leaves_whole_sessions", "--nocapture"])
            .env(CHILD, dir.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let started = out.lines().any(|line| line.unwrap() == "saving");
        assert!(started, "the child saves");
        std::thread::sleep(Duration::from_millis(3 + round * 7));
        child.kill().unwrap();
        let ended = child.wait().unwrap();
        assert!(!ended.success(), "killed, not ended");
        let db = rusqlite::Connection::open(dir.path().join("state.sqlite3")).unwrap();
        let sound: String = db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sound, "ok", "round {round}");
        let all = sessions(dir.path());
        cut_short += all.iter().filter(|(_, last)| *last < 59).count();
    }
    assert!(cut_short > 0, "some were killed between two saves");
}
