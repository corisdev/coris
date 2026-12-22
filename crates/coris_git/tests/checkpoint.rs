//! Checkpoints of a working copy (`064`): saved and restored without
//! touching HEAD, the branch, the index or the stash, and without running
//! anything from the repository.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use common::Fixture;
use coris_git::Repository as _;
use coris_git::checkpoint::{self, FileChangeKind};

fn repo() -> Fixture {
    let fx = Fixture::new();
    fx.write(".gitignore", "target/\n");
    fx.write("a.txt", "one\n");
    fx.write("dir/b.txt", "b\n");
    fx.commit_all("first");
    fx
}

/// What `git` shows of the repository's own state.
fn git_state(fx: &Fixture) -> (String, String, Vec<u8>, String, String) {
    (
        fx.head(),
        fx.git(&["branch", "--show-current"]),
        fs::read(fx.work.join(".git/index")).unwrap(),
        fx.git(&["stash", "list"]),
        fx.git(&["status", "--porcelain"]),
    )
}

/// Every file of the working copy but `.git`, with its contents.
fn files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push((
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                ));
            }
        }
    }
    out.sort();
    out
}

fn tree_paths(fx: &Fixture, id: &str) -> Vec<String> {
    fx.git(&["ls-tree", "-r", "--name-only", id])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_checkpoint_holds_tracked_and_untracked_files_but_not_ignored_ones() {
    let fx = repo();
    fx.write("a.txt", "changed\n");
    fx.write("new.txt", "new\n");
    fx.write("target/out.bin", "built\n");
    fs::remove_file(fx.work.join("dir/b.txt")).unwrap();
    let cp = checkpoint::save(&fx.work, "s-1").unwrap();
    assert_eq!(tree_paths(&fx, &cp.id), [".gitignore", "a.txt", "new.txt"]);
    assert_eq!(fx.git(&["show", &format!("{}:a.txt", cp.id)]), "changed");
    assert_eq!(cp.head.as_deref(), Some(fx.head().as_str()));
    assert_eq!(fx.git(&["rev-parse", "refs/coris/checkpoints/s-1"]), cp.id);
}

#[test]
fn saving_restoring_and_removing_leave_head_branch_index_and_stash_alone() {
    let fx = repo();
    fx.write("a.txt", "staged\n");
    fx.git(&["add", "a.txt"]);
    fx.write("a.txt", "worktree\n");
    fx.write("other.txt", "x\n");
    fx.git(&["stash", "push", "-q", "-u", "--", "other.txt"]);
    fx.write("new.txt", "n\n");
    let before = git_state(&fx);
    let first = checkpoint::save(&fx.work, "s-1").unwrap();
    assert_eq!(git_state(&fx), before);
    fx.write("a.txt", "later\n");
    let later = checkpoint::save(&fx.work, "s-1").unwrap();
    checkpoint::restore(&fx.work, &later.id, &first.id, None).unwrap();
    assert_eq!(git_state(&fx), before);
    checkpoint::remove(&fx.work, "s-1").unwrap();
    assert_eq!(git_state(&fx), before);
    assert!(
        fx.try_git_in(
            &fx.work,
            &["rev-parse", "--verify", "refs/coris/checkpoints/s-1"]
        )
        .is_err()
    );
}

#[test]
fn no_hook_and_no_fsmonitor_runs() {
    let fx = repo();
    let marker = fx.dir.path().join("ran");
    let script = fx.dir.path().join("hook.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let hooks = fx.work.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in [
        "pre-commit",
        "commit-msg",
        "post-commit",
        "reference-transaction",
        "post-checkout",
    ] {
        fs::copy(&script, hooks.join(hook)).unwrap();
    }
    fx.git(&["config", "core.fsmonitor", script.to_str().unwrap()]);
    fx.write("a.txt", "two\n");
    let first = checkpoint::save(&fx.work, "s-1").unwrap();
    fx.write("a.txt", "three\n");
    let second = checkpoint::save(&fx.work, "s-1").unwrap();
    checkpoint::restore(&fx.work, &second.id, &first.id, None).unwrap();
    checkpoint::remove(&fx.work, "s-1").unwrap();
    assert!(!marker.exists(), "something from the repository ran");
}

#[test]
fn an_unchanged_working_copy_gives_the_same_checkpoint() {
    let fx = repo();
    fx.write("a.txt", "two\n");
    let first = checkpoint::save(&fx.work, "s-1").unwrap();
    assert_eq!(checkpoint::save(&fx.work, "s-1").unwrap(), first);
    fx.write("a.txt", "three\n");
    let second = checkpoint::save(&fx.work, "s-1").unwrap();
    assert_ne!(second, first);
    // The older one stays reachable from the session's ref.
    let reachable = fx.git(&["rev-list", "refs/coris/checkpoints/s-1"]);
    assert!(reachable.contains(&first.id));
    // Another session keeps its own.
    let other = checkpoint::save(&fx.work, "s-2").unwrap();
    assert_eq!(
        fx.git(&["rev-parse", "refs/coris/checkpoints/s-2"]),
        other.id
    );
}

#[test]
fn restore_and_back_gives_every_file_back_byte_for_byte() {
    let fx = repo();
    fx.write("target/keep.bin", "ignored\n");
    fs::set_permissions(fx.work.join("dir/b.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    let a = checkpoint::save(&fx.work, "s-1").unwrap();
    let state_a = files(&fx.work);
    fx.write("a.txt", "changed\n");
    fx.write("deep/new/file.txt", "new\n");
    fs::remove_file(fx.work.join("dir/b.txt")).unwrap();
    std::os::unix::fs::symlink("a.txt", fx.work.join("link")).unwrap();
    fx.write("target/keep.bin", "rebuilt\n");
    let b = checkpoint::save(&fx.work, "s-1").unwrap();
    let state_b = files(&fx.work);

    checkpoint::restore(&fx.work, &b.id, &a.id, None).unwrap();
    let mut expected = state_a.clone();
    // Ignored files are not part of a checkpoint and keep their contents.
    for (path, data) in &mut expected {
        if path == Path::new("target/keep.bin") {
            *data = b"rebuilt\n".to_vec();
        }
    }
    assert_eq!(files(&fx.work), expected);
    assert!(!fx.work.join("deep").exists(), "emptied directories go");
    assert!(!fx.work.join("link").exists());
    let mode = fs::metadata(fx.work.join("dir/b.txt"))
        .unwrap()
        .permissions()
        .mode();
    assert_ne!(mode & 0o111, 0, "the executable bit comes back");

    checkpoint::restore(&fx.work, &a.id, &b.id, None).unwrap();
    assert_eq!(files(&fx.work), state_b);
    assert!(
        fs::symlink_metadata(fx.work.join("link"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn restore_with_only_changes_just_those_files() {
    let fx = repo();
    let a = checkpoint::save(&fx.work, "s-1").unwrap();
    fx.write("a.txt", "agent\n");
    fx.write("dir/b.txt", "by hand\n");
    let b = checkpoint::save(&fx.work, "s-1").unwrap();
    checkpoint::restore(&fx.work, &b.id, &a.id, Some(&[PathBuf::from("a.txt")])).unwrap();
    assert_eq!(fx.read("a.txt"), "one\n");
    assert_eq!(fx.read("dir/b.txt"), "by hand\n");
}

#[test]
fn changes_list_each_file_with_its_lines() {
    let fx = repo();
    let a = checkpoint::save(&fx.work, "s-1").unwrap();
    fx.write("a.txt", "one\ntwo\nthree\n");
    fx.write("new.txt", "x\ny\n");
    fs::remove_file(fx.work.join("dir/b.txt")).unwrap();
    let b = checkpoint::save(&fx.work, "s-1").unwrap();
    let changes = checkpoint::changes(&fx.work, &a.id, &b.id).unwrap();
    let rows: Vec<(String, FileChangeKind, usize, usize)> = changes
        .into_iter()
        .map(|c| (c.path.display().to_string(), c.kind, c.added, c.removed))
        .collect();
    assert_eq!(
        rows,
        [
            ("a.txt".into(), FileChangeKind::Modified, 2, 0),
            ("dir/b.txt".into(), FileChangeKind::Deleted, 0, 1),
            ("new.txt".into(), FileChangeKind::Added, 2, 0),
        ]
    );
}

#[test]
fn a_fork_worktree_gets_the_checkpoint_on_top_of_its_head() {
    let fx = repo();
    fx.write("a.txt", "wip\n");
    fx.write("untracked.txt", "u\n");
    let cp = checkpoint::save(&fx.work, "s-1").unwrap();
    let path = fx.dir.path().join("trees").join("fork");
    fx.repo
        .add_worktree(&path, "agent/fork", cp.head.as_deref().unwrap())
        .unwrap();
    checkpoint::restore_onto_head(&path, &cp.id).unwrap();
    assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "wip\n");
    assert_eq!(
        fs::read_to_string(path.join("untracked.txt")).unwrap(),
        "u\n"
    );
    // The branch carries no Coris commit.
    assert_eq!(fx.git_in(&path, &["rev-parse", "HEAD"]), fx.head());
}

#[test]
fn a_removed_worktree_keeps_its_checkpoints() {
    let fx = repo();
    let path = fx.dir.path().join("trees").join("w");
    fx.repo.add_worktree(&path, "agent/w", &fx.head()).unwrap();
    fs::write(path.join("a.txt"), "in the worktree\n").unwrap();
    let cp = checkpoint::save(&path, "s-9").unwrap();
    fx.git(&["worktree", "remove", "--force", path.to_str().unwrap()]);
    let found = checkpoint::find(&fx.work, &cp.id).unwrap();
    assert_eq!(found, cp);
    assert_eq!(
        fx.git(&["show", &format!("{}:a.txt", cp.id)]),
        "in the worktree"
    );
}

#[test]
fn an_unborn_branch_has_checkpoints_too() {
    let fx = Fixture::new();
    fx.write("a.txt", "first\n");
    let cp = checkpoint::save(&fx.work, "s-1").unwrap();
    assert_eq!(cp.head, None);
    fx.write("a.txt", "second\n");
    let later = checkpoint::save(&fx.work, "s-1").unwrap();
    checkpoint::restore(&fx.work, &later.id, &cp.id, None).unwrap();
    assert_eq!(fx.read("a.txt"), "first\n");
}

#[test]
fn outside_a_repository_nothing_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!checkpoint::available(dir.path()));
    assert!(checkpoint::save(dir.path(), "s-1").is_err());
}

/// SC-002: 10,000 files with three changed. Run with `--ignored --release`.
#[test]
#[ignore]
fn ten_thousand_files_save_quickly() {
    let fx = repo();
    for i in 0..10_000 {
        fx.write(&format!("f/{}/{i}.txt", i % 100), &format!("{i}\n"));
    }
    fx.commit_all("many");
    checkpoint::save(&fx.work, "warm").unwrap();
    for i in 0..3 {
        fx.write(&format!("f/0/{i}.txt"), "changed\n");
    }
    let start = std::time::Instant::now();
    checkpoint::save(&fx.work, "s-1").unwrap();
    let took = start.elapsed();
    assert!(took.as_millis() < 300, "took {took:?}");
}
