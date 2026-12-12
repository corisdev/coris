//! Apply, pop, drop and branch from a stash against real repositories in
//! temporary directories (`024-graph-stashes-tags`).
#![cfg(unix)]

mod common;

use common::Fixture;
use coris_git::{CommitId, GitError, RefKind, Repository, StashApplied, StashRef};

/// `main` with `a.txt`; one stash that appends `wip` to it.
fn one_stash() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    f.write("a.txt", "a\nwip\n");
    f.git(&["stash", "push", "-q", "-m", "wip on a"]);
    f
}

fn stash(f: &Fixture, index: usize) -> StashRef {
    StashRef {
        index,
        id: CommitId(f.git(&["rev-parse", &format!("stash@{{{index}}}")])),
    }
}

fn count(f: &Fixture) -> usize {
    f.repo.refs(RefKind::Stash).unwrap().len()
}

/// Commits a change to the same line the stash changes.
fn clash(f: &Fixture) {
    f.write("a.txt", "a\nother\n");
    f.commit_all("other change");
}

fn conflicted(f: &Fixture) -> bool {
    !f.git(&["diff", "--name-only", "--diff-filter=U"])
        .is_empty()
}

#[test]
fn a_clean_apply_keeps_the_stash() {
    let f = one_stash();
    let s = stash(&f, 0);
    assert_eq!(f.repo.apply_stash(&s), Ok(StashApplied::Clean));
    assert_eq!(f.read("a.txt"), "a\nwip\n");
    assert_eq!(count(&f), 1);
}

#[test]
fn a_clean_pop_removes_the_stash() {
    let f = one_stash();
    let s = stash(&f, 0);
    assert_eq!(f.repo.pop_stash(&s), Ok(StashApplied::Clean));
    assert_eq!(f.read("a.txt"), "a\nwip\n");
    assert_eq!(count(&f), 0);
}

#[test]
fn drop_removes_the_stash_and_leaves_the_files() {
    let f = one_stash();
    let s = stash(&f, 0);
    f.repo.drop_stash(&s).unwrap();
    assert_eq!(count(&f), 0);
    assert_eq!(f.read("a.txt"), "a\n");
}

#[test]
fn a_conflicting_apply_or_pop_keeps_the_stash() {
    for pop in [false, true] {
        let f = one_stash();
        clash(&f);
        let s = stash(&f, 0);
        let result = if pop {
            f.repo.pop_stash(&s)
        } else {
            f.repo.apply_stash(&s)
        };
        assert_eq!(result, Ok(StashApplied::Conflicts), "pop: {pop}");
        assert_eq!(count(&f), 1, "pop: {pop}");
        assert!(conflicted(&f), "pop: {pop}");
    }
}

#[test]
fn an_overlapping_local_change_refuses_and_changes_nothing() {
    let f = one_stash();
    f.write("a.txt", "a\nlocal\n");
    let s = stash(&f, 0);
    let error = f.repo.apply_stash(&s).unwrap_err();
    assert!(matches!(error, GitError::Command(_)), "{error:?}");
    assert_eq!(f.read("a.txt"), "a\nlocal\n");
    assert_eq!(count(&f), 1);
    assert!(!conflicted(&f));
}

#[test]
fn a_stale_stash_ref_runs_nothing() {
    let f = one_stash();
    let s = stash(&f, 0);
    f.write("b.txt", "b\n");
    f.git(&["add", "b.txt"]);
    f.git(&["stash", "push", "-q", "-m", "newer"]);
    assert_eq!(f.repo.drop_stash(&s), Err(GitError::StashMoved));
    assert_eq!(f.repo.pop_stash(&s), Err(GitError::StashMoved));
    assert_eq!(count(&f), 2);
    let missing = StashRef {
        index: 5,
        id: s.id.clone(),
    };
    assert_eq!(f.repo.apply_stash(&missing), Err(GitError::StashMoved));
}

#[test]
fn branch_from_stash_starts_at_the_base_and_drops_the_stash() {
    let f = one_stash();
    let base = f.head();
    clash(&f);
    let s = stash(&f, 0);
    assert_eq!(
        f.repo.branch_from_stash(&s, "from-stash"),
        Ok(StashApplied::Clean)
    );
    assert_eq!(f.git(&["branch", "--show-current"]), "from-stash");
    assert_eq!(f.head(), base);
    assert_eq!(f.read("a.txt"), "a\nwip\n");
    assert_eq!(count(&f), 0);
}

#[test]
fn branch_from_stash_refuses_a_bad_or_taken_name() {
    let f = one_stash();
    let s = stash(&f, 0);
    assert!(matches!(
        f.repo.branch_from_stash(&s, "a b"),
        Err(GitError::InvalidBranchName(_))
    ));
    let error = f.repo.branch_from_stash(&s, "main").unwrap_err();
    assert!(matches!(error, GitError::Command(_)), "{error:?}");
    assert_eq!(count(&f), 1);
    assert_eq!(f.git(&["branch", "--show-current"]), "main");
}
