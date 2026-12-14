//! The merge editor's model against conflicts made by real `git` (`032`).
//!
//! `git` runs with no global or system config, so the user's settings
//! (signing, conflict style) cannot change a result.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::Command;

use coris_git::{
    CommitId, ConflictKind, GitError, GitRepository, MergeDoc, MergeOperation, Repository, Side,
};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Coris",
            "-c",
            "user.email=coris@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A repository where `agent/refund` and `main` changed `path` from `base`
/// to `current` and `incoming`, with `git merge main` stopped on it.
fn conflicted(base: &[u8], current: &[u8], incoming: &[u8]) -> (TempDir, GitRepository) {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    let path = root.join("src/mod.rs");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, base).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["switch", "-qc", "agent/refund"]);
    fs::write(&path, current).unwrap();
    git(root, &["commit", "-qam", "refund"]);
    git(root, &["switch", "-q", "main"]);
    fs::write(&path, incoming).unwrap();
    git(root, &["commit", "-qam", "charge"]);
    git(root, &["switch", "-q", "agent/refund"]);
    git(root, &["merge", "main"]);
    let repo = GitRepository::open(root).unwrap();
    (dir, repo)
}

fn mod_rs() -> &'static Path {
    Path::new("src/mod.rs")
}

#[test]
fn a_merge_conflict_reads_its_stages_and_names() {
    let (_dir, repo) = conflicted(b"a\nb\nc\n", b"a\nB1\nc\n", b"a\nB2\nc\n");
    let file = repo.merge_file(mod_rs()).unwrap();
    assert_eq!(file.base, "a\nb\nc\n");
    assert_eq!(file.current, "a\nB1\nc\n");
    assert_eq!(file.incoming, "a\nB2\nc\n");
    assert_eq!(file.operation, MergeOperation::Merge);
    assert_eq!(
        file.operation
            .describe(&file.current_name, &file.incoming_name),
        "Merging main into agent/refund"
    );
    assert!(file.current_id.is_some() && file.incoming_id.is_some());
    assert!(file.working.contains("<<<<<<<"));
}

/// Coris's conflicts are git's marker blocks: opening git's working file
/// leaves each unhandled, and Save would write it back unchanged.
#[test]
fn conflicts_match_the_markers_git_wrote() {
    let cases: [(&str, &str, &str); 7] = [
        ("a\nb\nc\n", "a\nB1\nc\n", "a\nB2\nc\n"),
        // Joined: three lines apart.
        (
            "a\nb\nc\nd\ne\nf\n",
            "a\nB1\nc\nd\ne\nF1\n",
            "a\nB2\nc\nd\ne\nF2\n",
        ),
        // Apart: four lines between.
        (
            "a\nb\nc\nd\ne\nf\ng\n",
            "a\nB1\nc\nd\ne\nf\nG1\n",
            "a\nB2\nc\nd\ne\nf\nG2\n",
        ),
        // Trimmed where both sides agree.
        (
            "a\nb\nc\nd\ne\n",
            "a\nX\nY\nZ1\nV\nW\ne\n",
            "a\nX\nY\nZ2\nV\nW\ne\n",
        ),
        // Both add at the same place.
        ("a\nz\n", "a\nc1\nc2\nz\n", "a\ni1\nz\n"),
        // A clean change beside a conflict.
        (
            "a\nb\nc\nd\ne\nf\ng\nh\n",
            "A\nb\nc\nd\ne\nF1\ng\nh\n",
            "a\nb\nc\nd\ne\nF2\ng\nH\n",
        ),
        // One side deletes lines the other changes.
        ("a\nb\nc\nd\n", "a\nd\n", "a\nB\nc\nd\n"),
    ];
    for (base, current, incoming) in cases {
        let (_dir, repo) = conflicted(base.as_bytes(), current.as_bytes(), incoming.as_bytes());
        let file = repo.merge_file(mod_rs()).unwrap();
        let blocks = file.working.matches("<<<<<<<").count();
        let doc = MergeDoc::open(&file);
        assert_eq!(doc.conflicts().len(), blocks, "{current:?} / {incoming:?}");
        assert_eq!(doc.remaining(), blocks, "{current:?} / {incoming:?}");
        let ours: Vec<String> = doc
            .file_text()
            .lines()
            .map(|l| l.chars().take(7).collect())
            .collect();
        let gits: Vec<String> = file
            .working
            .lines()
            .map(|l| l.chars().take(7).collect())
            .collect();
        assert_eq!(ours, gits, "{current:?} / {incoming:?}");
    }
}

#[test]
fn complete_merge_writes_and_stages_the_file() {
    let (dir, repo) = conflicted(b"a\nb\nc\n", b"a\nB1\nc\n", b"a\nB2\nc\n");
    let file = repo.merge_file(mod_rs()).unwrap();
    let mut doc = MergeDoc::open(&file);
    doc.accept(0, Side::Incoming);
    fs::write(dir.path().join(mod_rs()), doc.complete_text()).unwrap();
    repo.stage(mod_rs()).unwrap();
    let status = git(dir.path(), &["diff", "--name-only", "--diff-filter=U"]);
    assert!(status.trim().is_empty());
    assert_eq!(
        fs::read_to_string(dir.path().join(mod_rs())).unwrap(),
        "a\nB2\nc\n"
    );
}

#[test]
fn files_the_editor_cannot_show_are_refused_with_their_kind() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::write(root.join("gone.rs"), "a\n").unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["switch", "-qc", "side"]);
    git(root, &["rm", "-q", "gone.rs"]);
    git(root, &["commit", "-qm", "delete"]);
    git(root, &["switch", "-q", "main"]);
    fs::write(root.join("gone.rs"), "b\n").unwrap();
    git(root, &["commit", "-qam", "change"]);
    git(root, &["merge", "side"]);
    let repo = GitRepository::open(root).unwrap();
    assert!(matches!(
        repo.merge_file(Path::new("gone.rs")),
        Err(GitError::Unmergeable(ConflictKind::DeletedOrRenamed))
    ));

    let (_dir, repo) = conflicted(b"\0a\n", b"\0b\n", b"\0c\n");
    assert!(matches!(
        repo.merge_file(mod_rs()),
        Err(GitError::Unmergeable(ConflictKind::Binary))
    ));
}

#[test]
fn a_stopped_rebase_names_the_commit_and_where_it_goes() {
    let (dir, _) = conflicted(b"a\nb\nc\n", b"a\nB1\nc\n", b"a\nB2\nc\n");
    let root = dir.path();
    git(root, &["merge", "--abort"]);
    git(root, &["rebase", "main"]);
    let repo = GitRepository::open(root).unwrap();
    let file = repo.merge_file(mod_rs()).unwrap();
    assert_eq!(
        file.operation,
        MergeOperation::Rebase {
            onto: "main".into()
        }
    );
    // During a rebase, Current is the branch replayed onto and Incoming the
    // commit being replayed.
    assert_eq!(file.current, "a\nB2\nc\n");
    assert_eq!(file.incoming, "a\nB1\nc\n");
    assert!(
        file.operation
            .describe(&file.current_name, &file.incoming_name)
            .starts_with("Rebasing ")
    );
}

#[test]
fn line_history_reads_at_each_sides_commit() {
    let (dir, repo) = conflicted(b"a\nb\nc\n", b"a\nB1\nc\n", b"a\nB2\nc\n");
    let root = dir.path();
    let file = repo.merge_file(mod_rs()).unwrap();
    let incoming = file.incoming_id.clone().unwrap();
    let current = file.current_id.clone().unwrap();
    let changed = 1;
    // The incoming line was last changed by main's tip; an untouched line
    // by the first commit.
    assert_eq!(
        repo.line_commit(mod_rs(), &incoming, changed).unwrap(),
        Some(incoming.clone())
    );
    let first = git(root, &["rev-list", "--max-parents=0", "HEAD"]);
    assert_eq!(
        repo.line_commit(mod_rs(), &current, 0).unwrap(),
        Some(CommitId(first.trim().to_owned()))
    );
    assert_eq!(repo.last_change(mod_rs(), &current).unwrap(), Some(current));
}

#[test]
fn blame_at_a_side_names_that_sides_commits() {
    let (_dir, repo) = conflicted(b"a\nb\nc\n", b"a\nB1\nc\n", b"a\nB2\nc\n");
    let file = repo.merge_file(mod_rs()).unwrap();
    let incoming = file.incoming_id.clone().unwrap();
    let blame = repo.blame_at(mod_rs(), &incoming).unwrap();
    assert_eq!(blame.commit(1).map(|c| c.id.clone()), Some(incoming));
    assert_ne!(
        blame.commit(0).map(|c| c.id.clone()),
        blame.commit(1).map(|c| c.id.clone())
    );
}
