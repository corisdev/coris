//! Branch listing, switching and creating against real repositories.
#![cfg(unix)]

mod common;

use std::path::PathBuf;

use common::Fixture;
use coris_git::{BranchChoice, GitError, Head, Repository, SwitchOutcome, is_valid_branch_name};

fn choice(f: &Fixture, name: &str) -> BranchChoice {
    f.repo
        .branch_choices()
        .unwrap()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no branch {name}"))
}

fn head(f: &Fixture) -> String {
    match f.repo.status().unwrap().head {
        Head::Branch { name, .. } => name,
        Head::Detached { short_id } => short_id,
    }
}

/// `main` with two files, a `topic` branch that changes `a.txt`, `main` checked out.
fn with_topic() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "base\n");
    f.write("b.txt", "other\n");
    f.commit_all("init");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("a.txt", "topic\n");
    f.commit_all("topic change");
    f.git(&["switch", "-q", "main"]);
    f
}

#[test]
fn choices_come_current_first_then_local_then_remote_without_origin_head() {
    let f = with_topic();
    let origin = f.with_origin();
    f.git(&["push", "-q", "origin", "topic"]);
    f.git(&["fetch", "-q", "origin"]);
    f.git(&["remote", "set-head", "origin", "main"]);
    let _ = origin;
    let names: Vec<(String, bool)> = f
        .repo
        .branch_choices()
        .unwrap()
        .into_iter()
        .map(|c| (c.name, c.remote))
        .collect();
    assert_eq!(names[0], ("main".into(), false));
    assert!(names.iter().any(|(n, r)| n == "topic" && !r));
    assert!(names.iter().any(|(n, r)| n == "origin/topic" && *r));
    assert!(!names.iter().any(|(n, _)| n == "origin/HEAD"));
    let first_remote = names.iter().position(|(_, r)| *r).unwrap();
    assert!(names[..first_remote].iter().all(|(_, r)| !r));
    assert!(names[first_remote..].iter().all(|(_, r)| *r));
    assert_eq!(
        f.repo.branch_choices().unwrap()[0].upstream.as_deref(),
        Some("origin/main")
    );
}

#[test]
fn switching_a_local_branch() {
    let f = with_topic();
    let outcome = f.repo.switch(&choice(&f, "topic")).unwrap();
    assert_eq!(outcome, SwitchOutcome::Switched);
    assert_eq!(head(&f), "topic");
    assert_eq!(f.read("a.txt"), "topic\n");
}

#[test]
fn switching_to_the_current_branch_runs_nothing() {
    let f = with_topic();
    let broken = f.repo.clone().with_git("/nonexistent/git");
    assert_eq!(
        broken.switch(&choice(&f, "main")),
        Ok(SwitchOutcome::Switched)
    );
}

#[test]
fn a_remote_branch_creates_a_tracking_branch() {
    let f = with_topic();
    f.with_origin();
    f.git(&["push", "-q", "origin", "topic"]);
    f.git(&["branch", "-q", "-D", "topic"]);
    f.git(&["fetch", "-q", "origin"]);
    f.repo.switch(&choice(&f, "origin/topic")).unwrap();
    assert_eq!(head(&f), "topic");
    assert!(f.git(&["branch", "-vv"]).contains("[origin/topic]"));
}

#[test]
fn a_remote_branch_with_an_existing_local_one_switches_to_it() {
    let f = with_topic();
    f.with_origin();
    f.git(&["push", "-q", "origin", "topic"]);
    f.git(&["fetch", "-q", "origin"]);
    f.repo.switch(&choice(&f, "origin/topic")).unwrap();
    assert_eq!(head(&f), "topic");
    assert_eq!(f.git(&["branch", "--list", "topic"]).lines().count(), 1);
}

#[test]
fn creating_a_branch_keeps_local_changes() {
    let f = with_topic();
    f.write("b.txt", "edited\n");
    f.repo.create_branch("fix/x", None).unwrap();
    assert_eq!(head(&f), "fix/x");
    assert_eq!(f.read("b.txt"), "edited\n");
}

#[test]
fn creating_a_branch_from_another() {
    let f = with_topic();
    f.repo.create_branch("from-topic", Some("topic")).unwrap();
    assert_eq!(head(&f), "from-topic");
    assert_eq!(f.read("a.txt"), "topic\n");
}

#[test]
fn bad_and_existing_names_are_refused() {
    let f = with_topic();
    for bad in ["", "bad..name", "a b", "-x"] {
        assert!(matches!(
            f.repo.create_branch(bad, None),
            Err(GitError::InvalidBranchName(_))
        ));
        assert!(is_valid_branch_name(bad).is_err());
    }
    assert!(is_valid_branch_name("fix/x").is_ok());
    assert!(matches!(
        f.repo.create_branch("topic", None),
        Err(GitError::Command(_))
    ));
    assert_eq!(head(&f), "main");
}

#[test]
fn a_refused_switch_lists_the_files_and_changes_nothing() {
    let f = with_topic();
    f.write("a.txt", "mine\n");
    f.write("b.txt", "keep\n");
    let Err(GitError::WouldOverwrite { files }) = f.repo.switch(&choice(&f, "topic")) else {
        panic!("a.txt collides");
    };
    assert_eq!(files, vec![PathBuf::from("a.txt")]);
    assert_eq!(head(&f), "main");
    assert_eq!(f.read("a.txt"), "mine\n");
}

#[test]
fn an_untracked_collision_is_refused_too() {
    let f = Fixture::new();
    f.write("a.txt", "base\n");
    f.commit_all("init");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("new.txt", "tracked on topic\n");
    f.commit_all("add new");
    f.git(&["switch", "-q", "main"]);
    f.write("new.txt", "untracked on main\n");
    let Err(GitError::WouldOverwrite { files }) = f.repo.switch(&choice(&f, "topic")) else {
        panic!("new.txt collides");
    };
    assert_eq!(files, vec![PathBuf::from("new.txt")]);
}

#[test]
fn stash_and_switch_leaves_one_stash_and_a_clean_tree() {
    let f = with_topic();
    f.write("a.txt", "mine\n");
    f.write("loose.txt", "u\n");
    f.repo.stash_and_switch(&choice(&f, "topic")).unwrap();
    assert_eq!(head(&f), "topic");
    assert_eq!(f.git(&["status", "--porcelain"]), "");
    let list = f.git(&["stash", "list"]);
    assert_eq!(list.lines().count(), 1);
    assert!(list.contains("Coris: changes from main"));
}

#[test]
fn migrate_brings_the_changes_over() {
    let f = with_topic();
    f.write("b.txt", "migrated\n");
    let outcome = f.repo.migrate_and_switch(&choice(&f, "topic")).unwrap();
    assert_eq!(outcome, SwitchOutcome::Switched);
    assert_eq!(head(&f), "topic");
    assert_eq!(f.read("b.txt"), "migrated\n");
    assert_eq!(f.git(&["stash", "list"]), "");
}

#[test]
fn migrate_with_conflicts_keeps_the_stash() {
    let f = with_topic();
    f.write("a.txt", "mine\n");
    let outcome = f.repo.migrate_and_switch(&choice(&f, "topic")).unwrap();
    assert_eq!(outcome, SwitchOutcome::MigratedWithConflicts);
    assert_eq!(head(&f), "topic");
    assert_eq!(f.git(&["stash", "list"]).lines().count(), 1);
}

#[test]
fn force_switch_discards() {
    let f = with_topic();
    f.write("a.txt", "mine\n");
    f.repo.force_switch(&choice(&f, "topic")).unwrap();
    assert_eq!(head(&f), "topic");
    assert_eq!(f.read("a.txt"), "topic\n");
    assert_eq!(f.git(&["stash", "list"]), "");
}
