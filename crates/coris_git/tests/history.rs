//! The history of one file (`034-timeline`): commits paged, merges
//! simplified, renames followed, shallow clones, text at a commit, and
//! nothing from the repository run.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use common::Fixture;
use coris_git::{CommitId, FileText, GitRepository, Repository};

fn summaries(repo: &dyn Repository, path: &str) -> Vec<String> {
    let mut log = repo.file_log(Path::new(path)).unwrap();
    let mut all = Vec::new();
    while !log.done() {
        all.extend(log.next_page(50).unwrap().into_iter().map(|c| c.summary));
    }
    all
}

#[test]
fn file_log_pages_by_fifty_newest_first() {
    let f = Fixture::new();
    f.write("other.rs", "x");
    f.commit_all("unrelated");
    for i in 1..=60 {
        f.write("src/orders.rs", &format!("// v{i}\n"));
        f.commit_all(&format!("orders v{i}"));
        if i % 20 == 0 {
            f.write("other.rs", &format!("{i}"));
            f.commit_all("other");
        }
    }
    let mut log = f.repo.file_log(Path::new("src/orders.rs")).unwrap();
    let first = log.next_page(50).unwrap();
    assert_eq!(first.len(), 50);
    assert_eq!(first[0].summary, "orders v60");
    assert_eq!(first[49].summary, "orders v11");
    assert!(first[0].you, "the configured user.email is You");
    assert_eq!(first[0].author, "Test");
    assert_eq!(first[0].short_id, &first[0].id.0[..7]);
    assert_eq!(first[0].path, Path::new("src/orders.rs"));
    assert!(!log.done());
    let rest = log.next_page(50).unwrap();
    assert_eq!(rest.len(), 10);
    assert_eq!(rest[9].summary, "orders v1");
    assert!(log.done());
    assert!(log.next_page(50).unwrap().is_empty());
}

#[test]
fn an_author_email_in_another_case_is_you_and_others_are_not() {
    let f = Fixture::new();
    f.write("a.rs", "1");
    f.git(&["add", "-A"]);
    f.git(&[
        "-c",
        "user.email=TEST@Example.com",
        "commit",
        "-q",
        "-m",
        "mine",
    ]);
    f.write("a.rs", "2");
    f.git(&["add", "-A"]);
    f.git(&[
        "-c",
        "user.email=mate@example.com",
        "-c",
        "user.name=Teammate",
        "commit",
        "-q",
        "-m",
        "theirs",
    ]);
    let commits = f
        .repo
        .file_log(Path::new("a.rs"))
        .unwrap()
        .next_page(50)
        .unwrap();
    let you: Vec<_> = commits.iter().map(|c| (c.author.as_str(), c.you)).collect();
    assert_eq!(you, [("Teammate", false), ("Test", true)]);
}

#[test]
fn a_merge_that_kept_one_side_is_left_out() {
    let f = Fixture::new();
    f.write("a.rs", "one\ntwo\nthree\nfour\nfive\nsix\n");
    f.commit_all("base");
    f.git(&["switch", "-q", "-c", "side"]);
    f.write("b.rs", "side");
    f.commit_all("side touches b");
    f.git(&["switch", "-q", "main"]);
    f.write("a.rs", "ONE\ntwo\nthree\nfour\nfive\nsix\n");
    f.commit_all("main edits a");
    f.git(&["merge", "-q", "--no-ff", "-m", "merge kept a", "side"]);
    assert_eq!(summaries(&f.repo, "a.rs"), ["main edits a", "base"]);

    // Both sides change the file: the merge differs from each.
    f.git(&["switch", "-q", "-c", "side2"]);
    f.write("a.rs", "ONE\ntwo\nthree\nfour\nfive\nSIX\n");
    f.commit_all("side2 edits a");
    f.git(&["switch", "-q", "main"]);
    f.write("a.rs", "ONE\nTWO\nthree\nfour\nfive\nsix\n");
    f.commit_all("main edits a again");
    f.git(&["merge", "-q", "--no-ff", "-m", "merge both", "side2"]);
    let all = summaries(&f.repo, "a.rs");
    assert_eq!(all[0], "merge both");
    assert!(all.contains(&"side2 edits a".to_owned()));
    assert!(!all.contains(&"merge kept a".to_owned()));
}

#[test]
fn a_rename_is_followed_under_the_old_path() {
    let f = Fixture::new();
    let body = "fn orders() {}\n".repeat(20);
    f.write("src/orders.rs", &body);
    f.commit_all("add orders");
    f.write("src/orders.rs", &format!("{body}// more\n"));
    f.commit_all("edit orders");
    f.git(&["mv", "src/orders.rs", "src/order.rs"]);
    f.commit_all("rename");
    f.write("src/order.rs", &format!("{body}// more\n// again\n"));
    f.commit_all("edit order");
    let commits = f
        .repo
        .file_log(Path::new("src/order.rs"))
        .unwrap()
        .next_page(50)
        .unwrap();
    let got: Vec<_> = commits
        .iter()
        .map(|c| (c.summary.as_str(), c.path.to_string_lossy().into_owned()))
        .collect();
    assert_eq!(
        got,
        [
            ("edit order", "src/order.rs".into()),
            ("rename", "src/order.rs".into()),
            ("edit orders", "src/orders.rs".into()),
            ("add orders", "src/orders.rs".into()),
        ]
    );
    let text = f
        .repo
        .file_at(&commits[3].id, &commits[3].path, 1 << 20)
        .unwrap();
    assert_eq!(text, FileText::Text(body));
}

#[test]
fn a_shallow_clone_stops_at_its_boundary() {
    let f = Fixture::new();
    for i in 1..=5 {
        f.write("a.rs", &format!("{i}"));
        f.commit_all(&format!("v{i}"));
    }
    let url = format!("file://{}", f.work.display());
    f.git_in(
        f.dir.path(),
        &["clone", "-q", "--depth", "2", &url, "shallow"],
    );
    let shallow = GitRepository::open(f.dir.path().join("shallow")).unwrap();
    assert_eq!(summaries(&shallow, "a.rs"), ["v5", "v4"]);
}

#[test]
fn file_at_tells_text_binary_too_large_and_missing() {
    let f = Fixture::new();
    f.write("a.txt", "hello\n");
    f.write("blob.bin", "a\0b");
    f.write("latin.txt", "");
    fs::write(f.work.join("latin.txt"), [0xE9u8, 0x41]).unwrap();
    f.commit_all("add");
    let id = CommitId(f.head());
    let at = |path: &str, max| f.repo.file_at(&id, Path::new(path), max).unwrap();
    assert_eq!(at("a.txt", 100), FileText::Text("hello\n".into()));
    assert_eq!(at("a.txt", 3), FileText::TooLarge);
    assert_eq!(at("blob.bin", 100), FileText::Binary);
    assert_eq!(at("latin.txt", 100), FileText::Binary);
    assert_eq!(at("gone.txt", 100), FileText::Missing);
    assert!(f.repo.file_at(&id, Path::new("../x"), 100).is_err());
}

#[test]
fn an_unborn_branch_has_no_history() {
    let f = Fixture::new();
    let log = f.repo.file_log(Path::new("a.rs")).unwrap();
    assert!(log.done());
}

/// SC-004: hooks and filters that would leave a mark are never run.
#[test]
fn reading_history_runs_nothing_from_the_repository() {
    let f = Fixture::new();
    let mark = f.dir.path().join("ran");
    let script = format!("#!/bin/sh\ntouch '{}'\ncat\n", mark.display());
    let hooks = f.work.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for name in ["post-checkout", "reference-transaction"] {
        let hook = hooks.join(name);
        fs::write(&hook, &script).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let filter = f.dir.path().join("filter.sh");
    fs::write(&filter, &script).unwrap();
    fs::set_permissions(&filter, fs::Permissions::from_mode(0o755)).unwrap();
    f.write("a.rs", "one\n");
    f.commit_all("one");
    f.write(".gitattributes", "*.rs filter=mark\n");
    f.write("a.rs", "two\n");
    f.commit_all("two");
    let _ = fs::remove_file(&mark);
    f.git(&["config", "filter.mark.smudge", filter.to_str().unwrap()]);
    f.git(&["config", "filter.mark.clean", filter.to_str().unwrap()]);

    let repo = GitRepository::open(&f.work).unwrap();
    let mut log = repo.file_log(Path::new("a.rs")).unwrap();
    let commits = log.next_page(50).unwrap();
    assert_eq!(commits.len(), 2);
    for c in &commits {
        assert!(matches!(
            repo.file_at(&c.id, &c.path, 1 << 20).unwrap(),
            FileText::Text(_)
        ));
    }
    assert!(!mark.exists(), "a hook or filter ran");
}
