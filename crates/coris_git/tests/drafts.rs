//! What drafts read, and the push before a pull request (`031`), against
//! real repositories and a local bare remote.
#![cfg(unix)]

mod common;

use common::Fixture;
use coris_git::{GitError, Pushed, Repository};

const LIMIT: usize = 16_000;

#[test]
fn a_commit_draft_reads_the_staged_changes_and_the_recent_subjects() {
    let f = Fixture::new();
    for i in 0..25 {
        f.write("log.txt", &format!("{i}\n"));
        f.commit_all(&format!("Commit {i}"));
    }
    f.write("a.txt", "a\n");
    f.write("b.txt", "b\n");
    f.write("c.txt", "not staged\n");
    f.git(&["add", "a.txt", "b.txt"]);
    let source = f.repo.commit_draft_input(LIMIT).unwrap();
    assert!(source.staged);
    assert_eq!(source.paths, ["a.txt", "b.txt"]);
    assert!(source.patch.contains("+a"));
    assert!(!source.patch.contains("not staged"));
    assert!(!source.cut);
    assert_eq!(source.subjects.len(), 20);
    assert_eq!(source.subjects[0], "Commit 24");
    assert_eq!(source.subjects[19], "Commit 5");
}

#[test]
fn with_nothing_staged_a_commit_draft_reads_every_change() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.write("b.txt", "b\n");
    f.commit_all("init");
    f.write("a.txt", "changed\n");
    f.git(&["rm", "-q", "b.txt"]);
    f.git(&["reset", "-q"]);
    f.write("new.txt", "new\n");
    let source = f.repo.commit_draft_input(LIMIT).unwrap();
    assert!(!source.staged);
    assert_eq!(source.paths, ["a.txt", "b.txt", "new.txt"]);
    assert_eq!(source.subjects, ["init"]);
}

#[test]
fn a_commit_draft_works_before_the_first_commit_and_cuts_a_large_diff() {
    let f = Fixture::new();
    f.write("big.txt", &"a line of text\n".repeat(3_000));
    f.write("small.txt", "small\n");
    let source = f.repo.commit_draft_input(LIMIT).unwrap();
    assert!(!source.staged);
    assert!(source.subjects.is_empty());
    assert!(source.cut);
    assert!(source.patch.len() < LIMIT + 100);
    assert!(source.patch.ends_with("[diff cut here]\n"));
    assert_eq!(source.paths, ["big.txt", "small.txt"]);
}

/// `main` pushed to a bare `origin`, then `feature` two commits ahead.
fn feature() -> (Fixture, std::path::PathBuf) {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    let origin = f.with_origin();
    f.git(&["switch", "-q", "-c", "feature"]);
    f.write("a.txt", "a\nb\n");
    f.commit_all("Add b\n\nBecause b matters.");
    f.write("c.txt", "c\n");
    f.commit_all("Add c");
    (f, origin)
}

#[test]
fn a_pull_request_reads_the_commits_and_diff_since_the_merge_base() {
    let (f, _origin) = feature();
    f.git(&["switch", "-q", "main"]);
    f.write("main.txt", "later on main\n");
    f.commit_all("Main moves on");
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert!(source.ahead());
    assert_eq!(
        source.commits,
        [
            ("Add b".to_owned(), "Because b matters.".to_owned()),
            ("Add c".to_owned(), String::new()),
        ]
    );
    assert_eq!(source.more, 0);
    assert_eq!(source.paths, ["a.txt", "c.txt"]);
    assert!(!source.patch.contains("main.txt"));
    assert_eq!(source.template, None);

    let behind = f
        .repo
        .pull_request_source("main", "feature", LIMIT)
        .unwrap();
    assert_eq!(
        behind.commits,
        [("Main moves on".to_owned(), String::new())]
    );
    let none = f
        .repo
        .pull_request_source("feature", "feature", LIMIT)
        .unwrap();
    assert!(!none.ahead());
    let remote = f
        .repo
        .pull_request_source("feature", "origin/main", LIMIT)
        .unwrap();
    assert_eq!(remote.commits.len(), 2);
}

#[test]
fn many_commits_are_counted_past_the_hundredth() {
    let (f, _origin) = feature();
    for i in 0..118 {
        f.write("n.txt", &format!("{i}\n"));
        f.commit_all(&format!("Step {i}"));
    }
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert_eq!(source.commits.len(), 100);
    assert_eq!(source.more, 20);
}

#[test]
fn the_template_comes_from_the_heads_tree_in_any_letter_case() {
    let (f, _origin) = feature();
    f.write(
        ".GitHub/Pull_Request_Template.md",
        "## What changed\n\n## How it was tested\n",
    );
    f.commit_all("Add a template");
    f.git(&["switch", "-q", "main"]);
    // Not checked out: still read from the head's tree.
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert_eq!(
        source.template.as_deref(),
        Some("## What changed\n\n## How it was tested\n")
    );
}

#[test]
fn several_templates_in_a_folder_give_none() {
    let (f, _origin) = feature();
    f.write(".github/PULL_REQUEST_TEMPLATE/bug.md", "## Bug\n");
    f.write(".github/PULL_REQUEST_TEMPLATE/feature.md", "## Feature\n");
    f.write("docs/pull_request_template.md", "## Docs\n");
    f.commit_all("Templates");
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert_eq!(source.template, None);
}

#[test]
fn the_gitlab_template_is_the_last_place_looked_at() {
    let (f, _origin) = feature();
    f.write(".gitlab/merge_request_templates/Default.md", "## GitLab\n");
    f.commit_all("Template");
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert_eq!(source.template.as_deref(), Some("## GitLab\n"));
    f.write("pull_request_template.md", "## Root\n");
    f.commit_all("Root template");
    let source = f
        .repo
        .pull_request_source("feature", "main", LIMIT)
        .unwrap();
    assert_eq!(source.template.as_deref(), Some("## Root\n"));
}

#[test]
fn the_default_branch_of_a_remote_follows_its_head() {
    let (f, _origin) = feature();
    assert_eq!(
        f.repo.remote_default_branch("origin").unwrap().as_deref(),
        Some("main")
    );
    f.git(&["push", "-q", "origin", "feature"]);
    f.git(&["remote", "set-head", "origin", "feature"]);
    assert_eq!(
        f.repo.remote_default_branch("origin").unwrap().as_deref(),
        Some("feature")
    );
}

fn remote_tip(f: &Fixture, origin: &std::path::Path, branch: &str) -> Option<String> {
    f.try_git_in(
        origin,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{branch}"),
        ],
    )
    .ok()
}

#[test]
fn push_to_pushes_once_and_never_forces() {
    let (f, origin) = feature();
    assert_eq!(remote_tip(&f, &origin, "feature"), None);
    assert_eq!(f.repo.push_to("origin", "feature").unwrap(), Pushed::Pushed);
    assert_eq!(remote_tip(&f, &origin, "feature"), Some(f.head()));
    assert_eq!(
        f.git(&["config", "branch.feature.remote"]),
        "origin",
        "the upstream is set"
    );
    assert_eq!(
        f.repo.push_to("origin", "feature").unwrap(),
        Pushed::UpToDate
    );

    f.write("d.txt", "d\n");
    f.commit_all("Add d");
    assert_eq!(f.repo.push_to("origin", "feature").unwrap(), Pushed::Pushed);
    assert_eq!(remote_tip(&f, &origin, "feature"), Some(f.head()));

    // The remote ahead of the local branch: nothing to push.
    let other = f.other_clone(&origin);
    f.git_in(&other, &["switch", "-q", "feature"]);
    f.commit_in(&other, "e.txt", "e\n", "Add e");
    f.git_in(&other, &["push", "-q", "origin", "feature"]);
    f.git(&["fetch", "-q", "origin"]);
    assert_eq!(
        f.repo.push_to("origin", "feature").unwrap(),
        Pushed::UpToDate
    );

    // Diverged: git refuses and the remote stays as it was.
    f.write("f.txt", "f\n");
    f.commit_all("Add f");
    let before = remote_tip(&f, &origin, "feature");
    let error = f.repo.push_to("origin", "feature").unwrap_err();
    assert!(
        matches!(&error, GitError::Command(out) if out.contains("rejected")),
        "{error:?}"
    );
    assert_eq!(remote_tip(&f, &origin, "feature"), before);
}

#[test]
fn push_to_reaches_a_second_remote() {
    let (f, _origin) = feature();
    let fork = f.dir.path().join("fork.git");
    f.git_in(f.dir.path(), &["init", "-q", "--bare", "fork.git"]);
    f.git(&["remote", "add", "fork", fork.to_str().unwrap()]);
    assert_eq!(f.repo.push_to("fork", "feature").unwrap(), Pushed::Pushed);
    assert_eq!(remote_tip(&f, &fork, "feature"), Some(f.head()));
    assert!(f.repo.push_to("-x", "feature").is_err());
}
