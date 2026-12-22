//! `030` SC-006 and FR-011: no review decision touches the git index.

use std::path::Path;
use std::process::Command;

use coris_agent::{ChangeSource, ReviewStore};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// Writes what the store returns, as the UI does: the text, or a delete.
fn write(path: &Path, result: Option<String>) {
    match result {
        Some(text) => std::fs::write(path, text).unwrap(),
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[test]
fn keep_reject_and_undo_leave_the_index_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.email", "t@example.com"]);
    git(root, &["config", "user.name", "T"]);
    let before: String = (1..=20).map(|n| format!("{n}\n")).collect();
    let a = root.join("a.txt");
    std::fs::write(&a, &before).unwrap();
    git(root, &["add", "a.txt"]);
    git(root, &["commit", "-q", "-m", "first"]);
    // A staged change the review must leave alone.
    std::fs::write(root.join("staged.txt"), "staged\n").unwrap();
    git(root, &["add", "staged.txt"]);
    let index = || std::fs::read(root.join(".git/index")).unwrap();
    let start = index();

    // The agent changes two places of a.txt and creates b.txt.
    let after = before
        .replacen("\n3\n", "\nthree\n", 1)
        .replacen("\n17\n", "\nseventeen\n", 1);
    std::fs::write(&a, &after).unwrap();
    let b = root.join("b.txt");
    std::fs::write(&b, "new\n").unwrap();
    let mut store = ReviewStore::default();
    store.record(1, &a, Some(&before), Some(&after), ChangeSource::FsWrite);
    store.record(1, &b, None, Some("new\n"), ChangeSource::FsWrite);
    let now = |p: &Path| std::fs::read_to_string(p).ok();

    // Keep, Reject and both Undos, one change each.
    store.keep(1, &a, Some(0));
    let r = store.reject(1, &a, Some(1), now(&a).as_deref()).unwrap();
    write(&a, r);
    assert_eq!(
        now(&a).as_deref(),
        Some(before.replacen("\n3\n", "\nthree\n", 1).as_str())
    );
    if let Some(r) = store.undo(1, &a, 1, now(&a).as_deref()).unwrap() {
        write(&a, r);
    }
    assert_eq!(now(&a).as_deref(), Some(after.as_str()));
    assert_eq!(store.undo(1, &a, 0, now(&a).as_deref()), Ok(None));
    assert_eq!(index(), start);

    // Keep all, then undo them, then Reject all.
    for change in store.changes() {
        store.keep(change.at.turn, &change.at.path, Some(change.at.hunk));
    }
    assert_eq!(index(), start);
    for change in store.changes() {
        let at = change.at;
        assert_eq!(store.undo(at.turn, &at.path, at.hunk, None), Ok(None));
    }
    for change in store.changes().into_iter().rev() {
        let at = change.at;
        if let Ok(r) = store.reject(at.turn, &at.path, Some(at.hunk), now(&at.path).as_deref()) {
            write(&at.path, r);
        }
    }
    assert_eq!(now(&a).as_deref(), Some(before.as_str()));
    assert!(!b.exists());
    assert_eq!(index(), start);
}
