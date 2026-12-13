//! The commit graph, commit diffs and commit operations against real
//! repositories in temporary directories.
#![cfg(unix)]

mod common;

use std::path::Path;

use common::Fixture;
use coris_git::{
    AuthorKind, ChangeKind, CommitId, GitError, GraphOptions, GraphRow, RefKind, RefLabelKind,
    Repository, STASH_COLOR, SegmentKind,
};

fn opts(filter: Option<&str>, remotes: bool) -> GraphOptions {
    GraphOptions {
        filter: filter.map(str::to_owned).into_iter().collect(),
        remotes,
        ..GraphOptions::default()
    }
}

/// `main`: base, a, merge of `topic` (t1); a tag on base. Returns the fixture.
fn forked() -> Fixture {
    let f = Fixture::new();
    f.write("f.txt", "base\n");
    f.commit_all("base");
    f.git(&["tag", "v1.0.0"]);
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "topic\n");
    f.commit_all("topic work");
    f.git(&["switch", "-q", "main"]);
    f.write("f.txt", "base\nmain\n");
    f.commit_all("main work");
    f.git(&["merge", "-q", "--no-ff", "-m", "merge topic", "topic"]);
    f
}

fn all(f: &Fixture, filter: Option<&str>) -> Vec<GraphRow> {
    let mut walker = f.repo.graph(&opts(filter, true)).unwrap();
    let rows = walker.next_page(1000).unwrap();
    assert!(walker.done());
    rows
}

fn summaries(rows: &[GraphRow]) -> Vec<&str> {
    rows.iter().map(|r| r.commit.summary.as_str()).collect()
}

#[test]
fn history_comes_children_first_with_parents_in_order() {
    let f = forked();
    let rows = all(&f, None);
    assert_eq!(rows[0].commit.summary, "merge topic");
    assert_eq!(rows.last().unwrap().commit.summary, "base");
    assert_eq!(rows.len(), 4);
    let merge = &rows[0].commit;
    assert_eq!(merge.parents.len(), 2);
    assert_eq!(merge.parents[0].0, f.git(&["rev-parse", "main^1"]));
    assert_eq!(merge.parents[1].0, f.git(&["rev-parse", "topic"]));
    assert_eq!(merge.short_id.len(), 7);
    assert!(merge.id.0.starts_with(&merge.short_id));
    // The merge forks into a second lane, which is joined again later.
    assert!(
        rows[0]
            .segments
            .iter()
            .any(|s| s.kind == SegmentKind::Leave && s.to == 1)
    );
    assert_eq!(rows[0].lane, 0);
    assert_eq!(rows[0].color, 0, "HEAD's chain has color 0");
}

#[test]
fn ref_labels_sit_on_their_commits_in_a_fixed_order() {
    let f = forked();
    f.with_origin();
    f.git(&["fetch", "-q", "origin"]);
    let rows = all(&f, None);
    let names = |row: &GraphRow| -> Vec<(String, RefLabelKind)> {
        row.refs.iter().map(|r| (r.name.clone(), r.kind)).collect()
    };
    assert_eq!(
        names(&rows[0]),
        vec![
            ("HEAD".to_owned(), RefLabelKind::Head),
            ("main".to_owned(), RefLabelKind::Branch),
            ("origin/main".to_owned(), RefLabelKind::Remote),
        ]
    );
    let topic = rows
        .iter()
        .find(|r| r.commit.summary == "topic work")
        .unwrap();
    assert_eq!(
        names(topic),
        vec![("topic".to_owned(), RefLabelKind::Branch)]
    );
    let base = rows.last().unwrap();
    assert_eq!(names(base), vec![("v1.0.0".to_owned(), RefLabelKind::Tag)]);
    assert!(
        rows.iter()
            .flat_map(|r| &r.refs)
            .all(|r| r.name != "origin/HEAD")
    );
}

#[test]
fn an_annotated_tag_is_labelled_on_the_commit_it_points_at() {
    let f = forked();
    f.git(&["tag", "-a", "-m", "release", "v2", "topic"]);
    let rows = all(&f, None);
    let topic = rows
        .iter()
        .find(|r| r.commit.summary == "topic work")
        .unwrap();
    assert!(
        topic
            .refs
            .iter()
            .any(|r| r.name == "v2" && r.kind == RefLabelKind::Tag)
    );
}

#[test]
fn the_author_is_you_when_the_email_is_the_configured_one() {
    let f = Fixture::new();
    f.write("a", "1\n");
    f.commit_all("mine");
    f.write("a", "2\n");
    f.git(&["add", "-A"]);
    f.git(&[
        "commit",
        "-q",
        "-m",
        "theirs",
        "--author=Other <other@example.com>",
    ]);
    let rows = all(&f, None);
    assert_eq!(rows[0].commit.author, "Other");
    assert_eq!(rows[0].commit.author_kind, AuthorKind::Other);
    assert_eq!(rows[1].commit.author_kind, AuthorKind::You);
}

#[test]
fn pages_have_boundaries_and_the_walker_knows_when_it_is_done() {
    let f = Fixture::new();
    for i in 0..5 {
        f.write("a", &format!("{i}\n"));
        f.commit_all(&format!("c{i}"));
    }
    let mut walker = f.repo.graph(&opts(None, true)).unwrap();
    assert_eq!(
        (walker.shown(), walker.total(), walker.done()),
        (0, 5, false)
    );
    let first = walker.next_page(2).unwrap();
    assert_eq!(summaries(&first), ["c4", "c3"]);
    assert_eq!((walker.shown(), walker.done()), (2, false));
    let second = walker.next_page(2).unwrap();
    assert_eq!(summaries(&second), ["c2", "c1"]);
    let last = walker.next_page(2).unwrap();
    assert_eq!(summaries(&last), ["c0"]);
    assert!(walker.done());
    assert!(walker.next_page(2).unwrap().is_empty());
    assert_eq!(walker.shown(), 5);
}

#[test]
fn an_empty_repository_has_no_commits() {
    let f = Fixture::new();
    let mut walker = f.repo.graph(&opts(None, true)).unwrap();
    assert_eq!(walker.total(), 0);
    assert!(walker.done());
    assert!(walker.next_page(10).unwrap().is_empty());
}

#[test]
fn reading_the_graph_runs_no_hook() {
    let f = forked();
    let marker = f.dir.path().join("hook-ran");
    let hook = f.work.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = all(&f, None);
    let _ = f.repo.commit_diffs(&CommitId(f.head())).unwrap();
    assert!(!marker.exists());
}

#[test]
fn a_branch_filter_shows_only_what_the_branch_reaches() {
    let f = forked();
    let rows = all(&f, Some("topic"));
    assert_eq!(summaries(&rows), ["topic work", "base"]);
    let err = f.repo.graph(&opts(Some("nope"), true)).unwrap_err();
    assert!(matches!(err, GitError::Git(_)));
}

// ---- commit diffs ----

#[test]
fn a_commit_shows_its_changes_against_its_first_parent() {
    let f = Fixture::new();
    f.write("mod.txt", "a\nb\n");
    f.write("gone.txt", "bye\n");
    f.write("old.txt", "same content\nmore content\nthird\n");
    f.write("bin.dat", "x");
    f.commit_all("init");
    f.write("mod.txt", "a\nB\n");
    f.write("new.txt", "hello\n");
    std::fs::remove_file(f.work.join("gone.txt")).unwrap();
    f.git(&["mv", "old.txt", "renamed.txt"]);
    std::fs::write(f.work.join("bin.dat"), [0u8, 159, 146, 150, 0]).unwrap();
    f.commit_all("change");
    let diffs = f.repo.commit_diffs(&CommitId(f.head())).unwrap();
    assert_eq!(diffs.total_files, 5);
    let by = |p: &str| diffs.files.iter().find(|d| d.path == Path::new(p)).unwrap();
    assert_eq!(by("mod.txt").status, ChangeKind::Modified);
    assert_eq!(by("mod.txt").new_text.as_deref(), Some("a\nB\n"));
    assert_eq!(by("mod.txt").old_text.as_deref(), Some("a\nb\n"));
    assert_eq!(by("new.txt").status, ChangeKind::Added);
    assert_eq!(by("gone.txt").status, ChangeKind::Deleted);
    let renamed = by("renamed.txt");
    assert_eq!(renamed.status, ChangeKind::Renamed);
    assert_eq!(renamed.old_path.as_deref(), Some(Path::new("old.txt")));
    assert!(by("bin.dat").binary);
    assert!(
        diffs
            .files
            .iter()
            .all(|d| d.side == coris_git::DiffSide::Commit)
    );
}

#[test]
fn a_root_commit_is_compared_with_the_empty_tree() {
    let f = Fixture::new();
    f.write("a.txt", "one\ntwo\n");
    f.commit_all("root");
    let diffs = f.repo.commit_diffs(&CommitId(f.head())).unwrap();
    assert_eq!(diffs.total_files, 1);
    assert_eq!(diffs.files[0].status, ChangeKind::Added);
    assert_eq!(diffs.files[0].added, 2);
}

#[test]
fn a_merge_commit_is_compared_with_its_first_parent() {
    let f = forked();
    let diffs = f.repo.commit_diffs(&CommitId(f.head())).unwrap();
    assert_eq!(diffs.total_files, 1);
    assert_eq!(diffs.files[0].path, Path::new("t.txt"));
}

#[test]
fn a_commit_of_310_files_reads_300() {
    let f = Fixture::new();
    f.write("seed", "x\n");
    f.commit_all("seed");
    for i in 0..310 {
        f.write(&format!("d/f{i:03}.txt"), "x\n");
    }
    f.commit_all("many");
    let diffs = f.repo.commit_diffs(&CommitId(f.head())).unwrap();
    assert_eq!(diffs.files.len(), 300);
    assert_eq!(diffs.total_files, 310);
}

// ---- operations ----

fn two_commits() -> (Fixture, CommitId, CommitId) {
    let f = Fixture::new();
    f.write("a.txt", "1\n");
    f.commit_all("first");
    let first = CommitId(f.head());
    f.write("b.txt", "2\n");
    f.commit_all("second");
    let second = CommitId(f.head());
    (f, first, second)
}

#[test]
fn checkout_detaches_head_at_the_commit() {
    let (f, first, _) = two_commits();
    f.repo.checkout_commit(&first).unwrap();
    assert_eq!(f.head(), first.0);
    assert!(f.git(&["branch", "--show-current"]).is_empty());
}

#[test]
fn a_refused_checkout_names_the_files() {
    let (f, first, _) = two_commits();
    f.write("b.txt", "local edit\n");
    let err = f.repo.checkout_commit(&first).unwrap_err();
    assert!(
        matches!(&err, GitError::WouldOverwrite { files } if files.iter().any(|p| p == Path::new("b.txt"))),
        "{err:?}"
    );
}

#[test]
fn cherry_pick_adds_a_commit_with_the_same_change() {
    let f = Fixture::new();
    f.write("a.txt", "1\n");
    f.commit_all("base");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("t.txt", "topic\n");
    f.commit_all("topic work");
    let pick = CommitId(f.head());
    f.git(&["switch", "-q", "main"]);
    f.write("m.txt", "main\n");
    f.commit_all("main work");
    f.repo.cherry_pick(&pick).unwrap();
    assert_eq!(f.read("t.txt"), "topic\n");
    assert_eq!(f.git(&["log", "-1", "--format=%s"]), "topic work");
    assert_ne!(f.head(), pick.0);
}

#[test]
fn revert_adds_the_inverse_commit() {
    let (f, _, second) = two_commits();
    f.repo.revert_commit(&second).unwrap();
    assert!(!f.work.join("b.txt").exists());
    assert!(f.git(&["log", "-1", "--format=%s"]).starts_with("Revert"));
}

#[test]
fn a_conflicting_pick_or_revert_leaves_the_repository_as_it_was() {
    let f = Fixture::new();
    f.write("a.txt", "base\n");
    f.commit_all("base");
    f.git(&["switch", "-q", "-c", "topic"]);
    f.write("a.txt", "topic\n");
    f.commit_all("topic edit");
    let topic = CommitId(f.head());
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "main\n");
    f.commit_all("main edit");
    let head = f.head();

    let err = f.repo.cherry_pick(&topic).unwrap_err();
    assert!(matches!(err, GitError::Command(_)));
    assert_eq!(f.git(&["status", "--porcelain"]), "");
    assert_eq!(f.head(), head);

    // Reverting the first main commit conflicts with the later edit.
    f.write("a.txt", "later\n");
    f.commit_all("later edit");
    let before = f.head();
    let base_edit = CommitId(f.git(&["rev-parse", "HEAD~1"]));
    let err = f.repo.revert_commit(&base_edit).unwrap_err();
    assert!(matches!(err, GitError::Command(_)));
    assert_eq!(f.git(&["status", "--porcelain"]), "");
    assert_eq!(f.head(), before);
}

#[test]
fn a_merge_commit_is_cherry_picked_against_its_first_parent() {
    let f = forked();
    let merge = CommitId(f.head());
    f.git(&["switch", "-q", "-c", "other", "v1.0.0"]);
    f.repo.cherry_pick(&merge).unwrap();
    assert_eq!(f.read("t.txt"), "topic\n");
}

// ---- large histories ----

#[test]
#[ignore = "builds 100,000 commits; run with --ignored"]
fn a_history_of_100000_commits_opens_in_under_a_second() {
    let f = Fixture::new();
    let mut stream = String::new();
    for i in 1..=100_000u32 {
        stream.push_str(&format!(
            "commit refs/heads/main\nmark :{i}\ncommitter T <test@example.com> {} +0000\ndata 2\nc\n",
            1_700_000_000 + i
        ));
        if i > 1 {
            stream.push_str(&format!("from :{}\n", i - 1));
        }
        stream.push_str("M 100644 inline f\ndata 2\nx\n\n");
    }
    let mut child = std::process::Command::new(&f.git)
        .args(["fast-import", "--quiet"])
        .current_dir(&f.work)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), stream.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
    let start = std::time::Instant::now();
    let mut walker = f.repo.graph(&opts(None, true)).unwrap();
    let rows = walker.next_page(200).unwrap();
    let took = start.elapsed();
    assert_eq!(rows.len(), 200);
    assert_eq!(walker.total(), 100_000);
    assert!(took < std::time::Duration::from_secs(1), "took {took:?}");
}

#[test]
fn remote_branches_can_be_left_out_of_the_walk_and_the_labels() {
    let f = forked();
    f.with_origin();
    f.git(&["fetch", "-q", "origin"]);
    // A commit only a remote branch has.
    f.git(&["switch", "-q", "-c", "far", "main"]);
    f.write("far.txt", "far\n");
    f.commit_all("far work");
    f.git(&["push", "-q", "origin", "far"]);
    f.git(&["switch", "-q", "main"]);
    f.git(&["branch", "-q", "-D", "far"]);
    let walk = |remotes: bool| {
        let mut walker = f.repo.graph(&opts(None, remotes)).unwrap();
        walker.next_page(1000).unwrap()
    };
    let with = walk(true);
    assert!(summaries(&with).contains(&"far work"));
    assert!(
        with.iter()
            .flat_map(|r| &r.refs)
            .any(|r| r.name == "origin/far")
    );
    let without = walk(false);
    assert!(!summaries(&without).contains(&"far work"));
    assert!(
        without
            .iter()
            .flat_map(|r| &r.refs)
            .all(|r| r.kind != RefLabelKind::Remote)
    );
    assert_eq!(without[0].refs[0].name, "HEAD");
}

#[test]
fn a_commit_carries_its_people_its_offset_and_the_rest_of_its_message() {
    let f = Fixture::new();
    f.write("a", "1\n");
    f.git(&["add", "-A"]);
    f.git(&[
        "-c",
        "user.name=Committer",
        "-c",
        "user.email=c@example.com",
        "commit",
        "-q",
        "--author=Ann <ann@example.com>",
        "--date=2026-12-12T16:45:59+0700",
        "-m",
        "Subject line",
        "-m",
        "First paragraph.\n\nSecond.",
    ]);
    let rows = all(&f, None);
    let commit = &rows[0].commit;
    assert_eq!(commit.summary, "Subject line");
    assert_eq!(commit.body, "First paragraph.\n\nSecond.");
    assert_eq!(
        (commit.author.as_str(), commit.author_email.as_str()),
        ("Ann", "ann@example.com")
    );
    assert_eq!(
        (commit.committer.as_str(), commit.committer_email.as_str()),
        ("Committer", "c@example.com")
    );
    assert_eq!(commit.offset_minutes, 420);
    assert_eq!(commit.time, 1_797_068_759);
}

// --- 024: stashes and tags ---

/// `main`: base, then head; `side` off base. Two stashes on head:
/// `stash@{1}` tracked only, `stash@{0}` with an untracked file.
fn stashed() -> Fixture {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("base");
    f.git(&["tag", "-a", "v1", "-m", "Release one\n\nMore text"]);
    f.git(&["tag", "light"]);
    f.git(&["switch", "-q", "-c", "side"]);
    f.write("s.txt", "s\n");
    f.commit_all("side work");
    f.git(&["switch", "-q", "main"]);
    f.write("a.txt", "a\nhead\n");
    f.commit_all("head");
    f.write("a.txt", "a\nhead\nwip\n");
    f.git(&["stash", "push", "-q", "-m", "tracked"]);
    f.write("n.txt", "new\n");
    f.git(&["stash", "push", "-q", "-u", "-m", "untracked"]);
    f
}

fn walk_with(f: &Fixture, options: GraphOptions) -> Vec<GraphRow> {
    let mut walker = f.repo.graph(&options).unwrap();
    walker.next_page(1000).unwrap()
}

#[test]
fn stash_entries_carry_their_commit_base_and_untracked_files() {
    let f = stashed();
    let head = f.head();
    let stashes = f.repo.refs(RefKind::Stash).unwrap();
    assert_eq!(stashes.len(), 2);
    assert_eq!(stashes[0].name, "stash@{0}");
    assert!(stashes[0].detail.untracked);
    assert!(!stashes[1].detail.untracked);
    assert_eq!(
        stashes[1].detail.message.as_deref(),
        Some("On main: tracked")
    );
    for entry in &stashes {
        assert_eq!(entry.detail.base, Some(CommitId(head.clone())));
        assert!(entry.detail.commit.is_some());
        assert_ne!(entry.detail.commit, entry.detail.base);
    }
    assert_eq!(
        stashes[0].detail.commit.as_ref().unwrap().0,
        f.git(&["rev-parse", "stash@{0}"])
    );
}

#[test]
fn tag_entries_carry_their_commit_and_a_description() {
    let f = stashed();
    let base = f.git(&["rev-parse", "main~1"]);
    let tags = f.repo.refs(RefKind::Tag).unwrap();
    let find = |name: &str| tags.iter().find(|t| t.name == name).unwrap().clone();
    let annotated = find("v1");
    assert_eq!(annotated.detail.message.as_deref(), Some("Release one"));
    assert_eq!(annotated.detail.commit, Some(CommitId(base.clone())));
    let light = find("light");
    assert_eq!(light.detail.message.as_deref(), Some("base"));
    assert_eq!(light.detail.commit, Some(CommitId(base)));
}

#[test]
fn a_stash_row_sits_above_its_base_with_the_base_as_only_parent() {
    let f = stashed();
    let head = f.head();
    let rows = walk_with(&f, GraphOptions::default());
    let names: Vec<Option<&str>> = rows
        .iter()
        .map(|r| r.stash.as_ref().map(|s| s.name.as_str()))
        .collect();
    let at = rows.iter().position(|r| r.commit.id.0 == head).unwrap();
    assert_eq!(names[at - 2], Some("stash@{0}"));
    assert_eq!(names[at - 1], Some("stash@{1}"));
    for row in &rows[at - 2..at] {
        assert_eq!(row.commit.parents, vec![CommitId(head.clone())]);
        assert!(row.refs.is_empty());
        assert_eq!(row.color, STASH_COLOR);
    }
    assert!(rows[at - 2].stash.as_ref().unwrap().untracked);
    assert!(!rows[at - 1].stash.as_ref().unwrap().untracked);
    // The stash's index and untracked commits are not rows.
    let stash_rows = rows.iter().filter(|r| r.stash.is_some()).count();
    assert_eq!(stash_rows, 2);
    assert_eq!(rows.len(), 3 + 2, "base, side work, head and two stashes");
    assert!(
        !summaries(&rows)
            .iter()
            .any(|s| s.starts_with("index on") || s.starts_with("untracked files on"))
    );
}

#[test]
fn a_stash_on_a_commit_no_branch_reaches_still_shows_under_show_all() {
    let f = stashed();
    f.git(&["stash", "clear"]);
    f.git(&["switch", "-q", "--detach", "side"]);
    f.write("s.txt", "s\nwip\n");
    f.git(&["stash", "push", "-q", "-m", "lost"]);
    f.git(&["switch", "-q", "main"]);
    f.git(&["branch", "-q", "-D", "side"]);
    let rows = walk_with(&f, GraphOptions::default());
    assert!(summaries(&rows).contains(&"side work"));
    assert_eq!(rows.iter().filter(|r| r.stash.is_some()).count(), 1);
}

#[test]
fn a_branch_filter_leaves_out_stashes_on_other_branches() {
    let f = stashed();
    let rows = walk_with(
        &f,
        GraphOptions {
            filter: vec!["side".into()],
            ..GraphOptions::default()
        },
    );
    assert!(rows.iter().all(|r| r.stash.is_none()));
    let rows = walk_with(
        &f,
        GraphOptions {
            filter: vec!["main".into()],
            ..GraphOptions::default()
        },
    );
    assert_eq!(rows.iter().filter(|r| r.stash.is_some()).count(), 2);
}

#[test]
fn the_switches_hide_stash_rows_and_tag_labels_only() {
    let f = stashed();
    // The same commits; commits made in the same second may swap places.
    let commits = |rows: &[GraphRow]| -> Vec<String> {
        let mut ids: Vec<String> = rows
            .iter()
            .filter(|r| r.stash.is_none())
            .map(|r| r.commit.id.0.clone())
            .collect();
        ids.sort();
        ids
    };
    let all = walk_with(&f, GraphOptions::default());
    let bare = walk_with(
        &f,
        GraphOptions {
            stashes: false,
            tags: false,
            ..GraphOptions::default()
        },
    );
    assert!(bare.iter().all(|r| r.stash.is_none()));
    assert!(
        bare.iter()
            .flat_map(|r| &r.refs)
            .all(|l| l.kind != RefLabelKind::Tag)
    );
    assert!(
        all.iter()
            .flat_map(|r| &r.refs)
            .any(|l| l.kind == RefLabelKind::Tag)
    );
    assert_eq!(commits(&all), commits(&bare));
}

#[test]
fn position_matches_the_row_index_across_pages() {
    let f = stashed();
    for i in 0..5 {
        f.git(&["commit", "-q", "--allow-empty", "-m", &format!("more {i}")]);
    }
    let mut walker = f.repo.graph(&GraphOptions::default()).unwrap();
    let mut rows = walker.next_page(3).unwrap();
    while !walker.done() {
        rows.extend(walker.next_page(3).unwrap());
    }
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(walker.position(&row.commit.id), Some(i));
    }
    assert_eq!(walker.position(&CommitId("0".repeat(40))), None);
}

// ---- 026: walk options from the Git settings ----

fn walk(f: &Fixture, options: GraphOptions) -> Vec<GraphRow> {
    let mut walker = f.repo.graph(&options).unwrap();
    walker.next_page(1000).unwrap()
}

#[test]
fn a_filter_of_two_branches_walks_both_and_nothing_else() {
    let f = forked();
    f.git(&["switch", "-q", "-c", "other", "v1.0.0"]);
    f.write("o.txt", "other\n");
    f.commit_all("other work");
    f.git(&["switch", "-q", "-c", "lone", "v1.0.0"]);
    f.write("l.txt", "lone\n");
    f.commit_all("lone work");
    let rows = walk(
        &f,
        GraphOptions {
            filter: vec!["main".into(), "other".into()],
            ..GraphOptions::default()
        },
    );
    let names = summaries(&rows);
    assert!(names.contains(&"merge topic"));
    assert!(names.contains(&"other work"));
    assert!(!names.contains(&"lone work"));
}

#[test]
fn head_as_a_filter_walks_a_detached_head() {
    let f = forked();
    f.git(&["switch", "-q", "--detach", "main~1"]);
    let rows = walk(
        &f,
        GraphOptions {
            filter: vec!["HEAD".into()],
            ..GraphOptions::default()
        },
    );
    assert_eq!(summaries(&rows), ["main work", "base"]);
}

#[test]
fn reflog_adds_a_reset_away_commit_only_without_a_filter() {
    let f = forked();
    f.write("g.txt", "gone\n");
    f.commit_all("gone");
    f.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let plain = walk(&f, GraphOptions::default());
    assert!(!summaries(&plain).contains(&"gone"));
    let with = walk(
        &f,
        GraphOptions {
            reflog: true,
            ..GraphOptions::default()
        },
    );
    assert!(summaries(&with).contains(&"gone"));
    let filtered = walk(
        &f,
        GraphOptions {
            reflog: true,
            filter: vec!["main".into()],
            ..GraphOptions::default()
        },
    );
    assert!(!summaries(&filtered).contains(&"gone"));
}

#[test]
fn first_parent_hides_what_a_merge_brought_in() {
    let f = forked();
    f.git(&["branch", "-q", "-D", "topic"]);
    let rows = walk(
        &f,
        GraphOptions {
            first_parent: true,
            ..GraphOptions::default()
        },
    );
    assert_eq!(summaries(&rows), ["merge topic", "main work", "base"]);
    assert!(rows.iter().all(|r| r.commit.parents.len() <= 1));
    assert!(summaries(&walk(&f, GraphOptions::default())).contains(&"topic work"));
}
