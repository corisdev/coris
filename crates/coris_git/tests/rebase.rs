//! Interactive rebase against real repositories in temporary directories
//! (`025-interactive-rebase`). Every fixture sets `core.editor` and
//! `sequence.editor` to `false`, so an editor git opened would fail the
//! rebase (FR-004).
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use common::Fixture;
use coris_git::{
    CommitId, GitError, RebaseAction, RebaseOutcome, RebasePlan, RebaseTodo, Repository, StopReason,
};

use RebaseAction::*;

/// `main` at "base" (`a.txt`), then `topic` with `one.rs`, `two.rs` and
/// `three.rs`, one commit each. Returns the base's id.
fn topic() -> (Fixture, CommitId) {
    let f = Fixture::new();
    f.git(&["config", "core.editor", "false"]);
    f.git(&["config", "sequence.editor", "false"]);
    f.write("a.txt", "a\n");
    f.commit_all("base");
    let base = CommitId(f.head());
    f.git(&["switch", "-q", "-c", "topic"]);
    for (file, message) in [
        ("one.rs", "Add one\n\nThe first file."),
        ("two.rs", "Add two"),
        ("three.rs", "Add three"),
    ] {
        f.write(file, file);
        f.git(&["add", "-A"]);
        f.git(&["commit", "-q", "-m", message]);
    }
    (f, base)
}

fn todo(plan: &RebasePlan, actions: &[RebaseAction]) -> RebaseTodo {
    let mut todo = RebaseTodo::new(plan);
    for (i, action) in actions.iter().enumerate() {
        todo.set_action(i, *action);
    }
    todo
}

/// Subjects from the base up, oldest first.
fn subjects(f: &Fixture, base: &CommitId) -> Vec<String> {
    let out = f.git(&[
        "log",
        "--reverse",
        "--format=%s",
        &format!("{}..HEAD", base.0),
    ]);
    out.lines().map(str::to_owned).collect()
}

fn message(f: &Fixture, rev: &str) -> String {
    f.git(&["log", "-1", "--format=%B", rev])
}

/// What FR-001 compares: HEAD, the branch it is on, every ref, the status.
fn snapshot(f: &Fixture) -> String {
    let symbolic = f.try_git_in(&f.work, &["symbolic-ref", "-q", "HEAD"]);
    format!(
        "{}\n{:?}\n{}\n{}",
        f.head(),
        symbolic,
        f.git(&["for-each-ref"]),
        f.git(&["status", "--porcelain"])
    )
}

fn stopped(outcome: Result<RebaseOutcome, GitError>) -> coris_git::RebaseProgress {
    match outcome {
        Ok(RebaseOutcome::Stopped(progress)) => progress,
        other => panic!("expected a stop, got {other:?}"),
    }
}

fn no_work_dir(f: &Fixture) -> bool {
    !f.work.join(".git/coris-rebase").exists()
}

// ── Plan ─────────────────────────────────────────────────────────────

#[test]
fn the_plan_lists_commits_oldest_first() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    let summaries: Vec<_> = plan.commits.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(summaries, ["Add one", "Add two", "Add three"]);
    assert_eq!(plan.commits[0].message, "Add one\n\nThe first file.");
    assert_eq!(plan.commits[0].short_id, &plan.commits[0].id.0[..7]);
    assert_eq!(plan.head, CommitId(f.head()));
    assert_eq!(plan.head_name.as_deref(), Some("topic"));
    assert_eq!(plan.onto.summary, "base");
    assert_eq!(plan.onto_labels, ["main"]);
    assert_eq!(plan.merges_skipped, 0);
    assert!(plan.published_on.is_empty());
    assert!(plan.commits.iter().all(|c| !c.published));
}

#[test]
fn onto_head_or_a_descendant_lists_nothing() {
    let (f, base) = topic();
    let head = CommitId(f.head());
    assert!(f.repo.rebase_plan(&head).unwrap().commits.is_empty());
    f.git(&["switch", "-q", "main"]);
    assert!(f.repo.rebase_plan(&head).unwrap().commits.is_empty());
    assert!(f.repo.rebase_plan(&base).unwrap().commits.is_empty());
}

#[test]
fn merges_are_skipped_and_counted() {
    let (f, base) = topic();
    f.git(&["switch", "-q", "-c", "side", "main"]);
    f.write("side.rs", "side");
    f.commit_all("Side work");
    f.git(&["switch", "-q", "topic"]);
    f.git(&["merge", "-q", "--no-ff", "--no-edit", "side"]);
    let plan = f.repo.rebase_plan(&base).unwrap();
    assert_eq!(plan.merges_skipped, 1);
    assert_eq!(plan.commits.len(), 4);
    assert!(plan.commits.iter().any(|c| c.summary == "Side work"));
}

#[test]
fn a_detached_head_has_no_name_and_an_unborn_head_is_an_error() {
    let (f, base) = topic();
    f.git(&["switch", "-q", "--detach"]);
    let plan = f.repo.rebase_plan(&base).unwrap();
    assert_eq!(plan.head_name, None);
    assert_eq!(plan.commits.len(), 3);

    let empty = Fixture::new();
    assert!(matches!(
        empty.repo.rebase_plan(&base),
        Err(GitError::Command(_))
    ));
}

#[test]
fn pushed_commits_are_published() {
    let (f, base) = topic();
    f.with_origin();
    f.git(&["push", "-q", "-u", "origin", "HEAD~1:refs/heads/topic"]);
    f.git(&["branch", "-q", "--set-upstream-to", "origin/topic"]);
    let plan = f.repo.rebase_plan(&base).unwrap();
    let published: Vec<_> = plan.commits.iter().map(|c| c.published).collect();
    assert_eq!(published, [true, true, false]);
    assert_eq!(plan.upstream.as_deref(), Some("origin/topic"));
    assert_eq!(plan.ahead, 1);
    assert_eq!(plan.published_on, ["origin/topic"]);
}

#[test]
fn a_commit_on_another_remote_branch_is_published_without_upstream() {
    let (f, base) = topic();
    f.with_origin();
    f.git(&["push", "-q", "origin", "HEAD~2:refs/heads/elsewhere"]);
    let plan = f.repo.rebase_plan(&base).unwrap();
    assert_eq!(plan.upstream, None);
    assert_eq!(plan.published_on, ["origin/elsewhere"]);
    assert!(plan.commits[0].published);
    assert!(!plan.commits[1].published);
}

// ── Start ────────────────────────────────────────────────────────────

#[test]
fn reorder_drop_and_fixup_in_one_run() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut t = todo(&plan, &[Pick, Drop, Pick]);
    t.move_to(2, 0);
    // three, one, two(drop)
    assert_eq!(f.repo.start_rebase(&plan, &t), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &base), ["Add three", "Add one"]);
    assert!(!f.work.join("two.rs").exists());
    assert!(no_work_dir(&f));

    let plan = f.repo.rebase_plan(&base).unwrap();
    let t = todo(&plan, &[Pick, Fixup]);
    assert_eq!(f.repo.start_rebase(&plan, &t), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &base), ["Add three"]);
    assert!(f.work.join("one.rs").exists());
    assert_eq!(f.git(&["rev-parse", "--abbrev-ref", "HEAD"]), "topic");
}

#[test]
fn squash_takes_the_message_from_the_screen() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut t = todo(&plan, &[Pick, Squash, Pick]);
    assert_eq!(
        t.default_message(0, &plan),
        "Add one\n\nThe first file.\n\nAdd two"
    );
    t.set_message(0, "One and two\n\nTogether.");
    assert_eq!(f.repo.start_rebase(&plan, &t), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &base), ["One and two", "Add three"]);
    assert_eq!(message(&f, "HEAD~1"), "One and two\n\nTogether.");
}

#[test]
fn reword_sets_the_new_message_and_keeps_the_author() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut t = todo(&plan, &[Pick, Reword, Pick]);
    t.set_message(1, "Add two, reworded");
    assert_eq!(f.repo.start_rebase(&plan, &t), Ok(RebaseOutcome::Done));
    assert_eq!(
        subjects(&f, &base),
        ["Add one", "Add two, reworded", "Add three"]
    );
    assert_eq!(f.git(&["log", "-1", "--format=%an", "HEAD~1"]), "Test");
}

#[test]
fn everything_in_one_run() {
    let (f, base) = topic();
    f.write("four.rs", "four");
    f.commit_all("Add four");
    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut t = todo(&plan, &[Reword, Squash, Drop, Pick]);
    t.set_message(0, "Combined");
    t.move_to(3, 0);
    assert_eq!(f.repo.start_rebase(&plan, &t), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &base), ["Add four", "Combined"]);
    assert_eq!(message(&f, "HEAD"), "Combined");
    assert!(f.work.join("two.rs").exists() && !f.work.join("three.rs").exists());
}

// ── Stops ────────────────────────────────────────────────────────────

/// `main` gets its own `one.rs`, so replaying "Add one" onto it conflicts.
fn conflicting() -> (Fixture, CommitId) {
    let (f, _) = topic();
    f.git(&["switch", "-q", "main"]);
    f.write("one.rs", "main's one");
    f.commit_all("One on main");
    let onto = CommitId(f.head());
    f.git(&["switch", "-q", "topic"]);
    (f, onto)
}

#[test]
fn a_conflict_stops_and_continue_needs_it_resolved() {
    let (f, onto) = conflicting();
    let plan = f.repo.rebase_plan(&onto).unwrap();
    let progress = stopped(f.repo.start_rebase(&plan, &RebaseTodo::new(&plan)));
    assert_eq!(progress.reason, StopReason::Conflict);
    assert_eq!((progress.step, progress.total), (1, 3));
    assert_eq!(progress.head_name.as_deref(), Some("topic"));
    assert_eq!(progress.stopped_at.as_ref().unwrap().summary, "Add one");
    let status = f.repo.status().unwrap();
    assert_eq!(status.rebase, Some(progress.clone()));
    assert!(
        status
            .changes
            .iter()
            .any(|c| c.kind == coris_git::ChangeKind::Conflicted)
    );

    // Continue with the conflict left is refused and changes nothing.
    assert!(matches!(
        f.repo.continue_rebase(),
        Err(GitError::Command(_))
    ));
    assert_eq!(f.repo.status().unwrap().rebase, Some(progress));

    f.write("one.rs", "resolved");
    f.git(&["add", "one.rs"]);
    assert_eq!(f.repo.continue_rebase(), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &onto), ["Add one", "Add two", "Add three"]);
    assert_eq!(f.read("one.rs"), "resolved");
    assert_eq!(f.repo.status().unwrap().rebase, None);
}

#[test]
fn an_edit_stops_and_continue_folds_staged_changes_in() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    let t = todo(&plan, &[Pick, Edit, Pick]);
    let progress = stopped(f.repo.start_rebase(&plan, &t));
    assert_eq!(progress.reason, StopReason::Edit);
    assert_eq!((progress.step, progress.total), (2, 3));
    assert_eq!(progress.stopped_at.unwrap().summary, "Add two");

    f.write("two.rs", "amended");
    f.git(&["add", "two.rs"]);
    assert_eq!(f.repo.continue_rebase(), Ok(RebaseOutcome::Done));
    assert_eq!(subjects(&f, &base), ["Add one", "Add two", "Add three"]);
    assert_eq!(f.git(&["show", "HEAD~1:two.rs"]), "amended");
}

fn refusing_hook(f: &Fixture) {
    let hook = f.work.join(".git/hooks/commit-msg");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'messages are frozen' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_refused_message_stops_with_the_hook_output() {
    let (f, base) = topic();
    refusing_hook(&f);
    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut t = todo(&plan, &[Reword, Pick, Pick]);
    t.set_message(0, "New");
    let progress = stopped(f.repo.start_rebase(&plan, &t));
    let StopReason::Message(output) = &progress.reason else {
        panic!("expected a message stop, got {:?}", progress.reason);
    };
    assert!(output.contains("messages are frozen"), "{output}");
    assert_eq!(progress.stopped_at.unwrap().summary, "Add one");
}

// ── Abort (FR-001) ───────────────────────────────────────────────────

#[test]
fn abort_restores_everything_after_each_kind_of_stop() {
    // Conflict.
    let (f, onto) = conflicting();
    f.write("untracked.txt", "kept");
    let before = snapshot(&f);
    let plan = f.repo.rebase_plan(&onto).unwrap();
    stopped(f.repo.start_rebase(&plan, &RebaseTodo::new(&plan)));
    f.repo.abort_rebase().unwrap();
    assert_eq!(snapshot(&f), before);
    assert!(no_work_dir(&f));

    // Edit, after amending something.
    let (f, base) = topic();
    let before = snapshot(&f);
    let plan = f.repo.rebase_plan(&base).unwrap();
    stopped(
        f.repo
            .start_rebase(&plan, &todo(&plan, &[Drop, Edit, Pick])),
    );
    f.write("two.rs", "changed");
    f.git(&["commit", "-q", "-a", "--amend", "--no-edit"]);
    f.repo.abort_rebase().unwrap();
    assert_eq!(snapshot(&f), before);
    assert!(no_work_dir(&f));

    // A refused message.
    let (f, base) = topic();
    refusing_hook(&f);
    let before = snapshot(&f);
    let plan = f.repo.rebase_plan(&base).unwrap();
    stopped(
        f.repo
            .start_rebase(&plan, &todo(&plan, &[Pick, Squash, Pick])),
    );
    f.repo.abort_rebase().unwrap();
    assert_eq!(snapshot(&f), before);

    assert!(matches!(f.repo.abort_rebase(), Err(GitError::Command(_))));
    assert!(matches!(
        f.repo.continue_rebase(),
        Err(GitError::Command(_))
    ));
}

// ── Guards ───────────────────────────────────────────────────────────

#[test]
fn a_moved_head_or_a_foreign_list_runs_nothing() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    f.write("four.rs", "four");
    f.commit_all("Add four");
    let before = snapshot(&f);
    assert_eq!(
        f.repo.start_rebase(&plan, &RebaseTodo::new(&plan)),
        Err(GitError::HeadMoved)
    );
    assert_eq!(snapshot(&f), before);

    let plan = f.repo.rebase_plan(&base).unwrap();
    let mut short = plan.clone();
    short.commits.pop();
    assert_eq!(
        f.repo.start_rebase(&plan, &RebaseTodo::new(&short)),
        Err(GitError::HeadMoved)
    );
    assert_eq!(snapshot(&f), before);
}

#[test]
fn a_dirty_tree_or_a_problem_is_refused_with_nothing_changed() {
    let (f, base) = topic();
    let plan = f.repo.rebase_plan(&base).unwrap();
    f.write("one.rs", "edited");
    let before = snapshot(&f);
    let refused = f
        .repo
        .start_rebase(&plan, &todo(&plan, &[Pick, Drop, Pick]));
    assert!(matches!(refused, Err(GitError::Command(_))), "{refused:?}");
    assert_eq!(snapshot(&f), before);
    assert_eq!(f.repo.status().unwrap().rebase, None);
    assert!(no_work_dir(&f));

    f.git(&["checkout", "--", "one.rs"]);
    let refused = f
        .repo
        .start_rebase(&plan, &todo(&plan, &[Squash, Pick, Pick]));
    assert!(matches!(refused, Err(GitError::Command(_))), "{refused:?}");
    assert_eq!(subjects(&f, &base).len(), 3);
}
