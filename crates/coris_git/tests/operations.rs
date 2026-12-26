//! Tag, merge, reset and fetch from the Git Graph (`023-graph-git-operations`)
//! against real repositories in temporary directories.
#![cfg(unix)]

mod common;

use common::Fixture;
use coris_git::{ChangeKind, CommitId, GitError, Repository, ResetMode};

fn id(text: String) -> CommitId {
    CommitId(text)
}

/// `main`: base, then "main changes a" (a.txt = y). Branches from base:
/// `topic` (adds t.txt) and `clash` (a.txt = x). Returns the fixture.
fn branches() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "t\n");
    f.commit_all("topic work");
    f.git(&["switch", "-q", "-c", "clash", "main"]);
    f.write("a.txt", "x\n");
    f.commit_all("clash on a");
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "y\n");
    f.commit_all("main changes a");
    f
}

fn rev(f: &Fixture, name: &str) -> CommitId {
    id(f.git(&["rev-parse", name]))
}

/// HEAD, the index's tree and the working tree's changes.
fn snapshot(f: &Fixture) -> (String, String, Vec<(String, ChangeKind, bool)>) {
    (f.head(), f.git(&["write-tree"]), f.changes())
}

// Tags

#[test]
fn a_lightweight_tag_points_at_the_commit() {
    let f = branches();
    let target = rev(&f, "topic");
    f.repo.create_tag(&target, "v0.1", None).unwrap();
    assert_eq!(f.git(&["cat-file", "-t", "v0.1"]), "commit");
    assert_eq!(f.git(&["rev-parse", "v0.1^{commit}"]), target.0);
    // A blank message is still a lightweight tag.
    f.repo.create_tag(&target, "v0.2", Some("  \n")).unwrap();
    assert_eq!(f.git(&["cat-file", "-t", "v0.2"]), "commit");
}

#[test]
fn an_annotated_tag_carries_its_message() {
    let f = branches();
    let target = rev(&f, "topic");
    f.repo
        .create_tag(&target, "v1.0", Some("-first release\n\nnotes"))
        .unwrap();
    assert_eq!(f.git(&["cat-file", "-t", "v1.0"]), "tag");
    assert_eq!(f.git(&["rev-parse", "v1.0^{commit}"]), target.0);
    let message = f.git(&["tag", "-l", "--format=%(contents)", "v1.0"]);
    assert!(message.starts_with("-first release"), "{message}");
}

#[test]
fn an_existing_or_invalid_tag_name_is_refused() {
    let f = branches();
    let target = rev(&f, "topic");
    f.repo.create_tag(&target, "v1", None).unwrap();
    let Err(GitError::Command(output)) = f.repo.create_tag(&target, "v1", None) else {
        panic!("a second v1 must fail");
    };
    assert!(output.contains("already exists"), "{output}");
    assert!(matches!(
        f.repo.create_tag(&target, "bad name", None),
        Err(GitError::InvalidTagName(_))
    ));
    assert_eq!(f.git(&["tag", "-l"]), "v1");
}

// Merge

#[test]
fn a_clean_merge_creates_a_merge_commit() {
    let f = branches();
    let before = f.head();
    let topic = rev(&f, "topic");
    f.repo.merge_commit(&topic).unwrap();
    let parents = f.git(&["rev-list", "--parents", "-n", "1", "HEAD"]);
    let parents: Vec<&str> = parents.split(' ').skip(1).collect();
    assert_eq!(parents, [before.as_str(), topic.0.as_str()]);
    assert_eq!(f.read("t.txt"), "t\n");
}

#[test]
fn a_merge_commit_is_made_when_fast_forward_is_possible() {
    let f = branches();
    f.git(&["switch", "-q", "-c", "behind", "main~1"]);
    let main = rev(&f, "main");
    f.repo.merge_commit(&main).unwrap();
    let parents = f.git(&["rev-list", "--parents", "-n", "1", "HEAD"]);
    assert_eq!(parents.split(' ').count(), 3, "{parents}");
}

#[test]
fn a_conflicting_merge_is_undone() {
    let f = branches();
    f.write("notes.txt", "mine\n");
    let before = snapshot(&f);
    let clash = rev(&f, "clash");
    let Err(GitError::MergeConflict(output)) = f.repo.merge_commit(&clash) else {
        panic!("the merge must conflict");
    };
    assert!(output.contains("CONFLICT"), "{output}");
    assert_eq!(snapshot(&f), before);
    assert!(!f.work.join(".git/MERGE_HEAD").exists());
    assert_eq!(f.read("a.txt"), "y\n");
    assert_eq!(f.read("notes.txt"), "mine\n");
}

/// `074` R14: for the merge editor.
#[test]
fn a_merge_can_keep_its_conflicts() {
    let f = branches();
    let merge = |name: &str| f.repo.merge_keeping_conflicts(name);
    let before = snapshot(&f);
    f.write("t.txt", "new\n");
    f.write("a.txt", "y\nlocal\n");
    let Err(GitError::Command(said)) = merge("clash") else {
        panic!("files are changed");
    };
    assert!(said.contains("Commit or stash"), "{said}");
    assert_eq!(f.head(), before.0);
    f.git(&["checkout", "-q", "a.txt"]);
    std::fs::remove_file(f.work.join("t.txt")).unwrap();

    assert_eq!(merge("topic"), Ok(false));
    assert!(f.changes().is_empty());
    assert_eq!(merge("clash"), Ok(true));
    assert_eq!(
        f.changes(),
        [("a.txt".into(), ChangeKind::Conflicted, false)]
    );
    assert!(f.work.join(".git/MERGE_HEAD").exists());
    // The one that is not finished stays as it is.
    assert!(matches!(merge("topic"), Err(GitError::Command(_))));
    assert!(f.work.join(".git/MERGE_HEAD").exists());
}

#[test]
fn an_unrelated_local_change_survives_a_clean_merge() {
    let f = branches();
    f.write("a.txt", "y\nlocal\n");
    let topic = rev(&f, "topic");
    f.repo.merge_commit(&topic).unwrap();
    assert_eq!(f.read("a.txt"), "y\nlocal\n");
    assert_eq!(f.changes(), [("a.txt".into(), ChangeKind::Modified, false)]);
}

#[test]
fn merging_head_or_an_ancestor_does_nothing() {
    let f = branches();
    let before = snapshot(&f);
    assert_eq!(
        f.repo.merge_commit(&rev(&f, "HEAD")),
        Err(GitError::AlreadyMerged)
    );
    assert_eq!(
        f.repo.merge_commit(&rev(&f, "HEAD~1")),
        Err(GitError::AlreadyMerged)
    );
    assert_eq!(snapshot(&f), before);
}

#[test]
fn a_merge_already_in_progress_is_not_aborted() {
    let f = branches();
    assert!(
        f.try_git_in(&f.work, &["merge", "--no-edit", "clash"])
            .is_err()
    );
    assert!(f.work.join(".git/MERGE_HEAD").exists());
    let topic = rev(&f, "topic");
    assert!(f.repo.merge_commit(&topic).is_err());
    assert!(
        f.work.join(".git/MERGE_HEAD").exists(),
        "the user's merge is kept"
    );
}

#[test]
fn a_pick_already_in_progress_is_not_aborted() {
    let f = branches();
    assert!(f.try_git_in(&f.work, &["cherry-pick", "clash"]).is_err());
    let state = f.work.join(".git/CHERRY_PICK_HEAD");
    assert!(state.exists());
    assert!(f.repo.cherry_pick(&rev(&f, "topic")).is_err());
    assert!(state.exists(), "the user's cherry-pick is kept");
}

// Reset

/// `main` at "main changes a" with a staged and an unstaged edit and an
/// untracked file; resets go back to base.
fn dirty() -> (Fixture, CommitId) {
    let f = branches();
    f.write("a.txt", "staged\n");
    f.git(&["add", "a.txt"]);
    f.write("a.txt", "staged\nunstaged\n");
    f.write("new.txt", "new\n");
    let base = rev(&f, "main~1");
    (f, base)
}

#[test]
fn soft_reset_keeps_the_index() {
    let (f, base) = dirty();
    f.repo.reset(&base, ResetMode::Soft).unwrap();
    assert_eq!(f.head(), base.0);
    assert_eq!(f.git(&["show", ":a.txt"]), "staged");
    assert_eq!(f.read("a.txt"), "staged\nunstaged\n");
}

#[test]
fn mixed_reset_unstages_and_keeps_the_files() {
    let (f, base) = dirty();
    f.repo.reset(&base, ResetMode::Mixed).unwrap();
    assert_eq!(f.head(), base.0);
    assert_eq!(f.git(&["show", ":a.txt"]), "a");
    assert_eq!(f.read("a.txt"), "staged\nunstaged\n");
}

#[test]
fn hard_reset_restores_tracked_files_and_keeps_untracked_ones() {
    let (f, base) = dirty();
    assert_eq!(f.repo.status().unwrap().discarded_by_hard_reset(), 1);
    f.repo.reset(&base, ResetMode::Hard).unwrap();
    assert_eq!(f.head(), base.0);
    assert_eq!(f.read("a.txt"), "a\n");
    assert_eq!(f.read("new.txt"), "new\n");
    assert_eq!(f.git(&["rev-parse", "main"]), base.0, "the branch moved");
}

// Fetch

#[test]
fn fetch_brings_new_remote_commits() {
    let f = branches();
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "o.txt", "o\n", "from the other clone");
    f.git_in(&other, &["push", "-q", "origin", "main"]);
    let pushed = f.git_in(&other, &["rev-parse", "HEAD"]);
    f.repo.fetch(false).unwrap();
    assert_eq!(f.git(&["rev-parse", "origin/main"]), pushed);
}

#[test]
fn fetch_with_prune_drops_deleted_branches() {
    let f = branches();
    let origin = f.with_origin();
    f.git(&["push", "-q", "origin", "topic"]);
    f.git_in(&origin, &["branch", "-D", "topic"]);
    f.repo.fetch(false).unwrap();
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "origin/topic"])
            .is_ok()
    );
    f.repo.fetch(true).unwrap();
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "origin/topic"])
            .is_err()
    );
}

#[test]
fn fetch_from_an_unreachable_remote_fails() {
    let f = branches();
    let missing = f.dir.path().join("missing.git");
    f.git(&["remote", "add", "origin", missing.to_str().unwrap()]);
    assert!(matches!(f.repo.fetch(false), Err(GitError::Command(_))));
}
