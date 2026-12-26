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

/// `074` US4.5: squashed on GitHub, so git does not see it as merged.
#[test]
fn what_a_merged_pull_request_did_not_take_is_counted() {
    let f = topic();
    let merged = rev(&f, "topic");
    f.git(&["merge", "-q", "--squash", "topic"]);
    f.git(&["commit", "-q", "-m", "topic (#1)"]);
    assert!(!f.repo.is_merged("topic", "main").unwrap());
    assert_eq!(f.repo.left_over("topic", &merged), Ok(Some(0)));
    f.git(&["switch", "-q", "topic"]);
    for n in ["1", "2"] {
        f.write("t.txt", n);
        f.commit_all(n);
    }
    assert_eq!(f.repo.left_over("topic", &merged), Ok(Some(2)));
    let tip = rev(&f, "topic").0;
    assert_eq!(f.repo.left_over(&tip, &merged), Ok(Some(2)));
    let elsewhere = CommitId("1".repeat(40));
    assert_eq!(f.repo.left_over("topic", &elsewhere), Ok(None));
    assert!(f.repo.left_over("nope", &merged).is_err());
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

// Remote branches

/// `topic` pushed to `origin`, with one more commit there that this clone
/// has not fetched.
fn remote_topic() -> (Fixture, std::path::PathBuf) {
    let f = topic();
    let origin = f.with_origin();
    f.git(&["push", "-q", "origin", "topic"]);
    let other = f.other_clone(&origin);
    f.git_in(&other, &["switch", "-q", "topic"]);
    f.commit_in(&other, "o.txt", "o\n", "newer topic work");
    f.git_in(&other, &["push", "-q", "origin", "topic"]);
    (f, origin)
}

#[test]
fn delete_remote_branch_keeps_the_local_one() {
    let (f, origin) = remote_topic();
    let tip = rev(&f, "topic");
    f.repo.delete_remote_branch("origin/topic").unwrap();
    assert_eq!(
        f.git_in(&origin, &["branch", "--format=%(refname:short)"]),
        "main"
    );
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "--verify", "origin/topic"])
            .is_err()
    );
    assert_eq!(rev(&f, "topic"), tip);
}

#[test]
fn a_remote_whose_name_holds_a_slash_is_found() {
    let (f, origin) = remote_topic();
    f.git(&["remote", "rename", "origin", "team/fork"]);
    f.repo.delete_remote_branch("team/fork/topic").unwrap();
    assert!(
        f.try_git_in(&origin, &["rev-parse", "--verify", "topic"])
            .is_err()
    );
}

#[test]
fn pull_branch_fetches_and_merges_into_the_current_branch() {
    let (f, _) = remote_topic();
    f.write("m.txt", "m\n");
    f.commit_all("main work");
    let before = f.head();
    f.repo.pull_branch("origin/topic").unwrap();
    assert_eq!(f.read("o.txt"), "o\n");
    assert_eq!(f.git(&["rev-parse", "HEAD^1"]), before);
    assert_eq!(f.git(&["branch", "--show-current"]), "main");

    f.git(&["switch", "-q", "--detach"]);
    assert!(matches!(
        f.repo.pull_branch("origin/topic"),
        Err(GitError::Command(_))
    ));
}

#[test]
fn a_conflicting_pull_of_a_branch_leaves_the_conflicts_to_resolve() {
    let (f, _) = remote_topic();
    f.write("t.txt", "mine\n");
    f.commit_all("main adds t");
    assert_eq!(f.repo.pull_branch("origin/topic"), Err(GitError::Conflict));
}

// Archive

#[test]
fn archive_writes_the_commit_in_the_format_of_the_extension() {
    let f = topic();
    let tip = rev(&f, "topic");
    let zip = f.dir.path().join("topic work.zip");
    f.repo.archive(&tip, &zip).unwrap();
    assert!(std::fs::read(&zip).unwrap().starts_with(b"PK"));
    let tar = f.dir.path().join("topic.tar");
    f.repo.archive(&tip, &tar).unwrap();
    let listed = std::process::Command::new("tar")
        .arg("-tf")
        .arg(&tar)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&listed.stdout), "a.txt\nt.txt\n");
    assert!(f.changes().is_empty());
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
