//! Diffs and hunk writes against real repositories in temporary directories.
#![cfg(unix)]

mod common;

use std::path::Path;

use common::Fixture;
use coris_git::{ChangeKind, DiffSide, GitError, LineKind, Repository, hunk_patch};

fn numbered(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

/// A committed 40-line file with changes near both ends: two hunks.
fn two_hunks() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", &numbered(40));
    f.commit_all("init");
    let changed = numbered(40)
        .replace("line 2\n", "line two\n")
        .replace("line 38\n", "line thirty-eight\n");
    f.write("a.txt", &changed);
    f
}

#[test]
fn a_modified_file_has_two_hunks_with_line_numbers_and_ranges() {
    let f = two_hunks();
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    assert_eq!(d.status, ChangeKind::Modified);
    assert_eq!(d.hunks.len(), 2);
    assert_eq!((d.added, d.removed), (2, 2));
    assert_eq!(d.hunks[0].index, 0);
    assert_eq!(d.hunks[0].old_start, 1);
    assert!(d.hunks[0].header.starts_with("@@ -1,"));
    assert!(d.hunks[1].new_start > 30);
    let removed = d.hunks[0]
        .lines
        .iter()
        .find(|l| l.kind == LineKind::Removed)
        .unwrap();
    assert_eq!(removed.text, "line 2");
    assert_eq!((removed.old_no, removed.new_no), (Some(2), None));
    let old = d.old_text.as_deref().unwrap();
    let new = d.new_text.as_deref().unwrap();
    for h in &d.hunks {
        for l in &h.lines {
            if let Some(r) = &l.old_range {
                assert_eq!(&old[r.clone()], l.text);
            }
            if let Some(r) = &l.new_range {
                assert_eq!(&new[r.clone()], l.text);
            }
        }
    }
}

#[test]
fn added_deleted_and_untracked_files() {
    let f = Fixture::new();
    f.write("gone.txt", "bye\n");
    f.commit_all("init");
    f.write("new.txt", "hello\nworld\n");
    f.git(&["add", "new.txt"]);
    std::fs::remove_file(f.work.join("gone.txt")).unwrap();
    f.write("loose.txt", "x\ny\n");

    let staged = f.repo.diff(Path::new("new.txt"), DiffSide::Staged).unwrap();
    assert_eq!(staged.status, ChangeKind::Added);
    assert!(staged.new_file);
    assert_eq!(staged.hunks.len(), 1);
    assert_eq!(staged.old_text, None);

    let gone = f
        .repo
        .diff(Path::new("gone.txt"), DiffSide::Unstaged)
        .unwrap();
    assert_eq!(gone.status, ChangeKind::Deleted);
    assert!(gone.deleted_file);
    assert_eq!(gone.new_text, None);
    assert_eq!(gone.removed, 1);

    let loose = f
        .repo
        .diff(Path::new("loose.txt"), DiffSide::Unstaged)
        .unwrap();
    assert_eq!(loose.status, ChangeKind::Untracked);
    assert_eq!(loose.hunks.len(), 1);
    assert_eq!(loose.added, 2);
    assert_eq!(loose.old_text, None);
    assert_eq!(loose.new_text.as_deref(), Some("x\ny\n"));
}

#[test]
fn a_rename_with_edits_keeps_the_old_path() {
    let f = Fixture::new();
    f.write("old.txt", &numbered(20));
    f.commit_all("init");
    f.git(&["mv", "old.txt", "new.txt"]);
    f.write("new.txt", &numbered(20).replace("line 10\n", "line ten\n"));
    f.git(&["add", "-A"]);
    let d = f.repo.diff(Path::new("new.txt"), DiffSide::Staged).unwrap();
    assert_eq!(d.status, ChangeKind::Renamed);
    assert_eq!(d.old_path.as_deref(), Some(Path::new("old.txt")));
    assert_eq!(d.hunks.len(), 1);
}

#[test]
fn binary_files_have_no_hunks() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    std::fs::write(f.work.join("img.bin"), [0u8, 1, 2, 0, 255, 0]).unwrap();
    let d = f
        .repo
        .diff(Path::new("img.bin"), DiffSide::Unstaged)
        .unwrap();
    assert!(d.binary);
    assert!(d.hunks.is_empty());
    assert_eq!(d.new_text, None);
}

#[test]
fn a_missing_newline_at_the_end_is_marked() {
    let f = Fixture::new();
    f.write("a.txt", "one\ntwo\n");
    f.commit_all("init");
    f.write("a.txt", "one\ntwo!");
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    let lines = &d.hunks[0].lines;
    let added = lines.iter().find(|l| l.kind == LineKind::Added).unwrap();
    assert!(added.no_newline);
    assert_eq!(added.text, "two!");
    let removed = lines.iter().find(|l| l.kind == LineKind::Removed).unwrap();
    assert!(!removed.no_newline);
    // And the hunk still stages.
    f.repo.stage_hunk(&d, 0).unwrap();
    assert_eq!(f.git(&["show", ":a.txt"]), "one\ntwo!");
}

#[test]
fn crlf_lines_lose_the_carriage_return_in_text_but_patches_keep_it() {
    let f = Fixture::new();
    f.write("a.txt", "one\r\ntwo\r\n");
    f.commit_all("init");
    f.write("a.txt", "one\r\nTWO\r\n");
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    let added = d.hunks[0]
        .lines
        .iter()
        .find(|l| l.kind == LineKind::Added)
        .unwrap();
    assert_eq!(added.text, "TWO");
    assert_eq!(
        &d.new_text.as_deref().unwrap()[added.new_range.clone().unwrap()],
        "TWO"
    );
    f.repo.stage_hunk(&d, 0).unwrap();
    assert!(!f.git(&["diff", "--cached", "--stat"]).is_empty());
    assert!(
        f.repo
            .diff(Path::new("a.txt"), DiffSide::Unstaged)
            .unwrap()
            .hunks
            .is_empty()
    );
}

#[test]
fn a_path_without_changes_has_no_hunks() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    assert!(d.hunks.is_empty());
    assert!(!d.binary);
}

#[test]
fn the_staged_side_works_before_the_first_commit() {
    let f = Fixture::new();
    f.write("a.txt", "a\nb\n");
    f.git(&["add", "a.txt"]);
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Staged).unwrap();
    assert_eq!(d.status, ChangeKind::Added);
    assert_eq!(d.added, 2);
    assert_eq!(d.new_text.as_deref(), Some("a\nb\n"));
}

#[test]
fn a_path_outside_the_root_is_refused() {
    let f = Fixture::new();
    assert!(matches!(
        f.repo.diff(Path::new("../x"), DiffSide::Unstaged),
        Err(GitError::Command(_))
    ));
}

#[test]
fn reading_a_diff_runs_nothing_from_the_repository() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    let marker = f.dir.path().join("marker");
    let script = f.dir.path().join("evil.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\ncat \"$1\"\n", marker.display()),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.git(&["config", "diff.external", script.to_str().unwrap()]);
    f.git(&["config", "diff.evil.textconv", script.to_str().unwrap()]);
    f.write(".gitattributes", "*.txt diff=evil\n");
    f.write("a.txt", "b\n");
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    assert_eq!(d.hunks.len(), 1);
    assert!(!marker.exists());
}

#[test]
fn every_hunk_patch_passes_git_apply_check() {
    let f = two_hunks();
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    for i in 0..d.hunks.len() {
        let patch = f.dir.path().join(format!("h{i}.patch"));
        std::fs::write(&patch, hunk_patch(&d, i)).unwrap();
        f.git(&["apply", "--cached", "--check", patch.to_str().unwrap()]);
    }
}

#[test]
fn staging_unstaging_and_discarding_hunks() {
    let f = two_hunks();
    let path = Path::new("a.txt");
    let d = f.repo.diff(path, DiffSide::Unstaged).unwrap();
    f.repo.stage_hunk(&d, 0).unwrap();

    let staged = f.repo.diff(path, DiffSide::Staged).unwrap();
    assert_eq!(staged.hunks.len(), 1);
    assert_eq!(
        staged.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == LineKind::Added)
            .count(),
        1
    );
    assert!(staged.new_text.as_deref().unwrap().contains("line two"));
    assert!(!staged.new_text.as_deref().unwrap().contains("thirty-eight"));
    let rest = f.repo.diff(path, DiffSide::Unstaged).unwrap();
    assert_eq!(rest.hunks.len(), 1);
    assert!(
        rest.hunks[0]
            .lines
            .iter()
            .any(|l| l.text == "line thirty-eight")
    );

    f.repo.unstage_hunk(&staged, 0).unwrap();
    assert!(
        f.repo
            .diff(path, DiffSide::Staged)
            .unwrap()
            .hunks
            .is_empty()
    );
    assert_eq!(f.git(&["diff", "--cached"]), "");

    let d = f.repo.diff(path, DiffSide::Unstaged).unwrap();
    assert_eq!(d.hunks.len(), 2);
    f.repo.discard_hunk(&d, 1).unwrap();
    let text = f.read("a.txt");
    assert!(text.contains("line two"));
    assert!(text.contains("line 38\n"));
}

#[test]
fn untracked_files_stage_and_discard_whole() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    f.write("n.txt", "1\n2\n");
    f.write("m.txt", "3\n");
    let n = f.repo.diff(Path::new("n.txt"), DiffSide::Unstaged).unwrap();
    f.repo.stage_hunk(&n, 0).unwrap();
    assert_eq!(f.git(&["show", ":n.txt"]), "1\n2");
    let m = f.repo.diff(Path::new("m.txt"), DiffSide::Unstaged).unwrap();
    f.repo.discard_hunk(&m, 0).unwrap();
    assert!(!f.work.join("m.txt").exists());
}

#[test]
fn an_added_file_leaves_the_index_with_its_only_hunk() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("init");
    f.write("n.txt", "1\n");
    f.git(&["add", "n.txt"]);
    let d = f.repo.diff(Path::new("n.txt"), DiffSide::Staged).unwrap();
    f.repo.unstage_hunk(&d, 0).unwrap();
    assert_eq!(f.git(&["ls-files", "n.txt"]), "");
    assert!(f.work.join("n.txt").exists());
}

#[test]
fn a_stale_hunk_is_refused_and_nothing_changes() {
    let f = two_hunks();
    let path = Path::new("a.txt");
    let d = f.repo.diff(path, DiffSide::Unstaged).unwrap();
    f.write("a.txt", &numbered(40).replace("line 2\n", "line deux\n"));
    f.git(&["add", "a.txt"]);
    let staged_before = f.git(&["diff", "--cached"]);
    let before = f.read("a.txt");
    assert!(matches!(
        f.repo.stage_hunk(&d, 0),
        Err(GitError::Command(_))
    ));
    assert_eq!(f.git(&["diff", "--cached"]), staged_before);
    assert!(matches!(
        f.repo.discard_hunk(&d, 0),
        Err(GitError::Command(_))
    ));
    assert_eq!(f.read("a.txt"), before);
}

#[test]
fn a_wrong_side_or_index_is_refused_without_running_git() {
    let f = two_hunks();
    let path = Path::new("a.txt");
    let d = f.repo.diff(path, DiffSide::Unstaged).unwrap();
    f.repo.stage_hunk(&d, 0).unwrap();
    let staged = f.repo.diff(path, DiffSide::Staged).unwrap();
    assert!(matches!(
        f.repo.stage_hunk(&staged, 0),
        Err(GitError::Command(_))
    ));
    assert!(matches!(
        f.repo.discard_hunk(&staged, 0),
        Err(GitError::Command(_))
    ));
    assert!(matches!(
        f.repo.unstage_hunk(&d, 0),
        Err(GitError::Command(_))
    ));
    assert!(matches!(
        f.repo.stage_hunk(&d, 9),
        Err(GitError::Command(_))
    ));
}

#[test]
fn diff_to_head_lists_staged_unstaged_and_untracked_changes() {
    let f = Fixture::new();
    f.write("a.txt", "one\n");
    f.write("b.txt", "keep\n");
    f.commit_all("init");
    f.write("a.txt", "one\ntwo\n");
    f.git(&["add", "a.txt"]);
    f.write("a.txt", "one\ntwo\nthree\n");
    f.write("c.txt", "new\n");
    let diffs = f.repo.diff_to("HEAD").unwrap();
    let mut names: Vec<_> = diffs.iter().map(|d| d.path.display().to_string()).collect();
    names.sort();
    assert_eq!(names, ["a.txt", "c.txt"]);
    let a = diffs.iter().find(|d| d.path == Path::new("a.txt")).unwrap();
    assert_eq!((a.added, a.removed), (2, 0));
    let patch = coris_git::patch_text(&diffs, 10_000);
    assert!(
        patch.contains("+three") && patch.contains("+new"),
        "{patch}"
    );
}

#[test]
fn diff_to_a_missing_revision_is_an_error() {
    let f = Fixture::new();
    f.write("a.txt", "one\n");
    f.commit_all("init");
    assert!(f.repo.diff_to("no-such-branch").is_err());
}

/// Without whitespace differences, a re-indented line and trailing spaces
/// are no change; a real change stays (`041`).
#[test]
fn ignoring_whitespace_keeps_only_real_changes() {
    let f = Fixture::new();
    f.write("a.txt", "fn a() {\n  one();\n  two();\n}\n");
    f.commit_all("init");
    f.write(
        "a.txt",
        "fn a() {\n    one();\n  two();   \n  three();\n}\n",
    );
    let d = f.repo.diff(Path::new("a.txt"), DiffSide::Unstaged).unwrap();
    assert_eq!((d.added, d.removed), (3, 2));
    let quiet = d.ignoring_whitespace();
    assert_eq!((quiet.added, quiet.removed), (1, 0));
    let added: Vec<&str> = quiet.hunks[0]
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Added)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(added, ["  three();"]);
    assert_eq!(
        (quiet.path.as_path(), quiet.side),
        (d.path.as_path(), d.side)
    );
}

/// Previous and next revisions of a file along HEAD's first-parent line,
/// skipping commits that left it alone (`041`).
#[test]
fn head_parent_and_next_change_walk_a_files_revisions() {
    let f = Fixture::new();
    let path = Path::new("a.txt");
    assert_eq!(f.repo.head_commit().unwrap(), None, "unborn");
    f.write("a.txt", "one\n");
    f.commit_all("first");
    let first = coris_git::CommitId(f.head());
    f.write("b.txt", "other\n");
    f.commit_all("leaves a.txt alone");
    let untouched = coris_git::CommitId(f.head());
    f.write("a.txt", "two\n");
    f.commit_all("second");
    let second = coris_git::CommitId(f.head());

    assert_eq!(f.repo.head_commit().unwrap(), Some(second.clone()));
    assert_eq!(
        f.repo.first_parent(&second).unwrap(),
        Some(untouched.clone())
    );
    assert_eq!(f.repo.first_parent(&first).unwrap(), None, "root");
    assert_eq!(
        f.repo.next_change(path, &first).unwrap(),
        Some(second.clone())
    );
    assert_eq!(
        f.repo.next_change(path, &untouched).unwrap(),
        Some(second.clone())
    );
    assert_eq!(f.repo.next_change(path, &second).unwrap(), None, "newest");
    assert_eq!(f.repo.last_change(path, &untouched).unwrap(), Some(first));
}
