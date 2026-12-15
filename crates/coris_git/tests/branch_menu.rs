//! The Git Graph's branch menu and Drop Commit (`038-graph-branch-menu`)
//! against real repositories in temporary directories.
#![cfg(unix)]

mod common;

use common::Fixture;
use coris_git::{CommitId, GitError, Repository};

fn rev(f: &Fixture, name: &str) -> CommitId {
    CommitId(f.git(&["rev-parse", name]))
}

/// `main`: base; `topic` from base adds t.txt and is not merged.
fn topic() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "t\n");
    f.commit_all("topic work");
    f.git(&["switch", "-q", "main"]);
    f
}

/// The summaries of HEAD's history, newest first.
fn log(f: &Fixture) -> Vec<String> {
    f.git(&["log", "--format=%s"])
        .lines()
        .map(str::to_owned)
        .collect()
}

// Rename

#[test]
fn rename_moves_the_branch_and_checks_the_name() {
    let f = topic();
    let tip = rev(&f, "topic");
    f.repo.rename_branch("topic", "feature/t").unwrap();
    assert_eq!(rev(&f, "feature/t"), tip);
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "--verify", "topic"])
            .is_err()
    );
    assert!(matches!(
        f.repo.rename_branch("feature/t", "bad name"),
        Err(GitError::InvalidBranchName(_))
    ));
    // The current branch can be renamed too.
    f.repo.rename_branch("main", "trunk").unwrap();
    assert_eq!(f.git(&["branch", "--show-current"]), "trunk");
}

// Delete

#[test]
fn an_unmerged_branch_needs_force() {
    let f = topic();
    let tip = rev(&f, "topic");
    assert_eq!(
        f.repo.delete_branch("topic", false),
        Err(GitError::NotFullyMerged("topic".into()))
    );
    assert_eq!(rev(&f, "topic"), tip);
    f.repo.delete_branch("topic", true).unwrap();
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "--verify", "topic"])
            .is_err()
    );
}

#[test]
fn a_merged_branch_is_deleted_and_the_current_one_is_refused() {
    let f = topic();
    f.git(&["branch", "done"]);
    f.repo.delete_branch("done", false).unwrap();
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "--verify", "done"])
            .is_err()
    );
    assert!(matches!(
        f.repo.delete_branch("main", true),
        Err(GitError::Command(_))
    ));
}

// Merge

#[test]
fn merge_branch_names_the_branch() {
    let f = topic();
    let before = f.head();
    f.repo.merge_branch("topic").unwrap();
    assert_eq!(log(&f)[0], "Merge branch 'topic'");
    assert_eq!(f.git(&["rev-parse", "HEAD^1"]), before);
    assert_eq!(f.git(&["rev-parse", "HEAD^2"]), rev(&f, "topic").0);
    assert_eq!(f.repo.merge_branch("topic"), Err(GitError::AlreadyMerged));
}

#[test]
fn a_conflicting_branch_merge_is_undone() {
    let f = topic();
    f.git(&["switch", "-q", "topic"]);
    f.write("a.txt", "x\n");
    f.commit_all("topic changes a");
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "y\n");
    f.commit_all("main changes a");
    let head = f.head();
    assert!(matches!(
        f.repo.merge_branch("topic"),
        Err(GitError::MergeConflict(_))
    ));
    assert_eq!(f.head(), head);
    assert!(f.changes().is_empty());
}

// Push

#[test]
fn push_sets_an_upstream_then_pushes_to_it() {
    let f = topic();
    let origin = f.with_origin();
    f.repo.push_branch("topic").unwrap();
    let remote_tip = |f: &Fixture| f.git_in(&origin, &["rev-parse", "topic"]);
    assert_eq!(remote_tip(&f), rev(&f, "topic").0);
    assert_eq!(
        f.git(&["rev-parse", "--abbrev-ref", "topic@{upstream}"]),
        "origin/topic"
    );
    // A later commit goes to the same upstream, from another branch's HEAD.
    f.git(&["switch", "-q", "topic"]);
    f.write("t.txt", "t2\n");
    f.commit_all("more topic");
    f.git(&["switch", "-q", "main"]);
    f.repo.push_branch("topic").unwrap();
    assert_eq!(remote_tip(&f), rev(&f, "topic").0);
}

#[test]
fn a_rejected_push_is_an_error() {
    let f = topic();
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "o.txt", "o\n", "other work");
    f.git_in(&other, &["push", "-q", "origin", "main"]);
    f.write("m.txt", "m\n");
    f.commit_all("local work");
    let Err(GitError::Command(output)) = f.repo.push_branch("main") else {
        panic!("the push must be rejected");
    };
    assert!(output.contains("rejected"), "{output}");
}

// Drop

/// `main`: base, one, two, three.
fn line() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    for name in ["one", "two", "three"] {
        f.write(&format!("{name}.txt"), "x\n");
        f.commit_all(name);
    }
    f
}

#[test]
fn drop_removes_a_commit_and_keeps_the_rest() {
    let f = line();
    f.repo.drop_commit(&rev(&f, "HEAD~1")).unwrap();
    assert_eq!(log(&f), ["three", "one", "base"]);
    assert!(!f.work.join("two.txt").exists());
    assert_eq!(f.git(&["branch", "--show-current"]), "main");
    // The tip itself.
    f.repo.drop_commit(&rev(&f, "HEAD")).unwrap();
    assert_eq!(log(&f), ["one", "base"]);
}

#[test]
fn drop_refuses_root_merge_and_foreign_commits() {
    let f = line();
    let head = f.head();
    let root = rev(&f, "HEAD~3");
    assert!(matches!(
        f.repo.drop_commit(&root),
        Err(GitError::Command(_))
    ));
    f.git(&["switch", "-q", "-c", "side", "HEAD~1"]);
    f.write("s.txt", "s\n");
    f.commit_all("side work");
    let side = f.head();
    f.git(&["switch", "-q", "main"]);
    let Err(GitError::Command(text)) = f.repo.drop_commit(&CommitId(side)) else {
        panic!("a commit off the branch must be refused");
    };
    assert!(text.contains("does not contain"), "{text}");
    f.git(&["merge", "-q", "--no-ff", "--no-edit", "side"]);
    let merge = f.head();
    assert!(f.repo.drop_commit(&CommitId(merge)).is_err());
    let Err(GitError::Command(text)) = f.repo.drop_commit(&CommitId(head)) else {
        panic!("a commit under a merge must be refused");
    };
    assert!(text.contains("merge"), "{text}");
}

#[test]
fn a_conflicting_drop_is_undone() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    f.write("a.txt", "b\n");
    f.commit_all("to b");
    f.write("a.txt", "c\n");
    f.commit_all("to c");
    let head = f.head();
    f.write("u.txt", "untracked\n");
    assert!(matches!(
        f.repo.drop_commit(&rev(&f, "HEAD~1")),
        Err(GitError::MergeConflict(_))
    ));
    assert_eq!(f.head(), head);
    assert_eq!(f.read("a.txt"), "c\n");
    assert_eq!(f.read("u.txt"), "untracked\n");
    assert!(!f.work.join(".git/rebase-merge").exists());
    assert_eq!(f.git(&["branch", "--show-current"]), "main");
}

#[test]
fn a_drop_over_local_changes_is_refused() {
    let f = line();
    let head = f.head();
    f.write("one.txt", "edited\n");
    assert!(matches!(
        f.repo.drop_commit(&rev(&f, "HEAD~1")),
        Err(GitError::Command(_))
    ));
    assert_eq!(f.head(), head);
    assert_eq!(f.read("one.txt"), "edited\n");
}
