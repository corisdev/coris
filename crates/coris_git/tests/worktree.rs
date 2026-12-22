//! Worktrees for agent sessions (027): add, remove and the default branch,
//! on real repositories.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use common::Fixture;
use coris_git::{GitError, Repository};

fn repo_with_commit() -> Fixture {
    let fx = Fixture::new();
    fx.write("a.txt", "one\n");
    fx.commit_all("first");
    fx
}

fn branches(fx: &Fixture) -> String {
    fx.git(&["branch", "--format=%(refname:short)"])
}

#[test]
fn add_creates_a_branch_from_the_base_in_a_new_directory() {
    let fx = repo_with_commit();
    let base = fx.head();
    fx.write("a.txt", "two\n");
    fx.commit_all("second");
    let path = fx.dir.path().join("trees").join("work-fix");
    fx.repo.add_worktree(&path, "agent/fix", &base).unwrap();
    assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "one\n");
    assert_eq!(fx.git_in(&path, &["rev-parse", "HEAD"]), base);
    assert_eq!(fx.git_in(&path, &["branch", "--show-current"]), "agent/fix");
    // The working copy is untouched.
    assert_eq!(fx.read("a.txt"), "two\n");
    assert!(fx.changes().is_empty());
    let list = fx.repo.worktrees().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert_eq!(list[1].branch.as_deref(), Some("agent/fix"));
    assert_eq!(list[1].head.0, base);
    assert_eq!(
        fs::canonicalize(&list[1].path).unwrap(),
        fs::canonicalize(&path).unwrap()
    );
}

#[test]
fn linked_worktrees_are_listed_by_name() {
    let fx = repo_with_commit();
    let base = fx.head();
    for name in ["zeta", "alpha", "mid"] {
        let path = fx.dir.path().join(name);
        fx.repo.add_worktree(&path, name, &base).unwrap();
    }
    let branches: Vec<_> = fx
        .repo
        .worktrees()
        .unwrap()
        .into_iter()
        .map(|w| w.branch.unwrap_or_default())
        .collect();
    assert_eq!(branches, ["main", "alpha", "mid", "zeta"]);
}

#[test]
fn an_existing_or_invalid_branch_is_refused_before_git_runs() {
    let fx = repo_with_commit();
    fx.git(&["branch", "taken"]);
    let path = fx.dir.path().join("tree");
    let err = fx.repo.add_worktree(&path, "taken", "main").unwrap_err();
    assert!(matches!(err, GitError::InvalidBranchName(_)), "{err:?}");
    let err = fx
        .repo
        .add_worktree(&path, "bad name..", "main")
        .unwrap_err();
    assert!(matches!(err, GitError::InvalidBranchName(_)), "{err:?}");
    assert!(!path.exists());
    assert_eq!(fx.repo.worktrees().unwrap().len(), 1);
}

#[test]
fn a_non_empty_directory_or_unknown_base_is_refused() {
    let fx = repo_with_commit();
    let path = fx.dir.path().join("tree");
    fs::create_dir(&path).unwrap();
    fs::write(path.join("x"), "x").unwrap();
    assert!(fx.repo.add_worktree(&path, "agent/a", "main").is_err());
    let empty = fx.dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    assert!(fx.repo.add_worktree(&empty, "agent/b", "nope").is_err());
    assert_eq!(branches(&fx), "main");
}

#[test]
fn a_failure_after_the_branch_was_created_deletes_it() {
    let fx = repo_with_commit();
    // git creates the branch and checks it out, then the hook fails the add.
    let hooks = fx.work.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("post-checkout");
    fs::write(&hook, "#!/bin/sh\necho no >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let path = fx.dir.path().join("tree");
    let err = fx
        .repo
        .add_worktree(&path, "agent/fail", "main")
        .unwrap_err();
    assert!(matches!(err, GitError::Command(_)), "{err:?}");
    assert_eq!(branches(&fx), "main");
}

#[test]
fn remove_is_refused_while_dirty_and_keeps_the_branch() {
    let fx = repo_with_commit();
    let path = fx.dir.path().join("tree");
    fx.repo.add_worktree(&path, "agent/work", "main").unwrap();
    fs::write(path.join("new.txt"), "x").unwrap();
    assert!(fx.repo.remove_worktree(&path).is_err());
    assert!(path.exists());
    fs::remove_file(path.join("new.txt")).unwrap();
    fx.repo.remove_worktree(&path).unwrap();
    assert!(!path.exists());
    assert_eq!(fx.repo.worktrees().unwrap().len(), 1);
    assert!(branches(&fx).lines().any(|b| b == "agent/work"));
}

#[test]
fn a_dirty_worktree_counts_its_files_is_discarded_and_comes_back_from_its_branch() {
    let fx = repo_with_commit();
    let path = fx.dir.path().join("tree");
    fx.repo.add_worktree(&path, "agent/work", "main").unwrap();
    assert_eq!(coris_git::changed_files(&path).unwrap(), 0);
    fs::write(path.join("a.txt"), "two\n").unwrap();
    fs::create_dir_all(path.join("new")).unwrap();
    fs::write(path.join("new/b.txt"), "x").unwrap();
    assert_eq!(coris_git::changed_files(&path).unwrap(), 2);
    fx.repo.discard_worktree(&path).unwrap();
    assert!(!path.exists());
    assert!(branches(&fx).lines().any(|b| b == "agent/work"));
    fx.repo.attach_worktree(&path, "agent/work").unwrap();
    assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "one\n");
    assert_eq!(fx.repo.worktrees().unwrap().len(), 2);
}

#[test]
fn the_default_branch_follows_origin_head_then_main() {
    let fx = Fixture::with_head("trunk");
    fx.write("a.txt", "one\n");
    fx.commit_all("first");
    assert_eq!(fx.repo.default_branch().unwrap().as_deref(), Some("trunk"));
    fx.git(&["branch", "main"]);
    assert_eq!(fx.repo.default_branch().unwrap().as_deref(), Some("main"));
    fx.git(&["branch", "develop"]);
    fx.git(&["update-ref", "refs/remotes/origin/develop", "HEAD"]);
    fx.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/develop",
    ]);
    assert_eq!(
        fx.repo.default_branch().unwrap().as_deref(),
        Some("develop")
    );
}

#[test]
fn is_merged_needs_the_branch_in_the_base_and_a_different_tip() {
    let fx = repo_with_commit();
    // A fresh branch at main's tip is not merged.
    fx.git(&["branch", "agent/fresh"]);
    assert!(!fx.repo.is_merged("agent/fresh", "main").unwrap());
    // A branch with its own commit is not merged until main takes it in.
    fx.git(&["checkout", "-q", "-b", "agent/work"]);
    fx.write("b.txt", "b\n");
    fx.commit_all("work");
    fx.git(&["checkout", "-q", "main"]);
    assert!(!fx.repo.is_merged("agent/work", "main").unwrap());
    fx.write("c.txt", "c\n");
    fx.commit_all("main moves");
    fx.git(&["merge", "-q", "--no-ff", "-m", "merge", "agent/work"]);
    assert!(fx.repo.is_merged("agent/work", "main").unwrap());
    // A name that does not resolve.
    assert!(!fx.repo.is_merged("agent/none", "main").unwrap());
    assert!(!fx.repo.is_merged("agent/work", "nope").unwrap());
}

#[test]
fn merged_at_is_the_time_of_the_commit_that_took_the_branch_in() {
    let fx = repo_with_commit();
    fx.git(&["checkout", "-q", "-b", "agent/work"]);
    fx.write("b.txt", "b\n");
    fx.commit_all("work");
    fx.git(&["checkout", "-q", "main"]);
    assert_eq!(fx.repo.merged_at("agent/work", "main").unwrap(), None);
    fx.git(&["merge", "-q", "--no-ff", "-m", "merge", "agent/work"]);
    let merge = fx.head();
    fx.write("c.txt", "c\n");
    fx.commit_all("later");
    let time: i64 = fx
        .git(&["log", "-1", "--format=%ct", &merge])
        .parse()
        .unwrap();
    assert_eq!(fx.repo.merged_at("agent/work", "main").unwrap(), Some(time));
}

#[test]
fn is_merged_reads_a_remote_tracking_base() {
    let fx = repo_with_commit();
    fx.git(&["checkout", "-q", "-b", "agent/work"]);
    fx.write("b.txt", "b\n");
    fx.commit_all("work");
    fx.git(&["checkout", "-q", "main"]);
    fx.git(&["merge", "-q", "--no-ff", "-m", "merge", "agent/work"]);
    let head = fx.head();
    fx.git(&["update-ref", "refs/remotes/origin/main", &head]);
    assert!(fx.repo.is_merged("agent/work", "origin/main").unwrap());
}
