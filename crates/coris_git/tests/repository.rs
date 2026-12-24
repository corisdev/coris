//! `GitRepository` against real repositories in temporary directories.
//!
//! Writes run `git` through a wrapper script that points `HOME` at a
//! temporary directory and skips the system and global config, so the
//! user's own settings (signing, hooks, aliases) cannot change a result.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use coris_git::{
    ChangeKind, ChangeView, FileChange, GitError, GitRepository, Group, Head, RefEntry, RefKind,
    Repository, Row, StashScope,
};
use tempfile::TempDir;

struct Fixture {
    /// Keeps the directories alive.
    dir: TempDir,
    git: PathBuf,
    work: PathBuf,
    repo: GitRepository,
}

fn require_git() {
    let found = Command::new("git").arg("--version").output();
    assert!(
        found.is_ok_and(|o| o.status.success()),
        "these tests run the `git` executable; install git and put it on PATH"
    );
}

impl Fixture {
    fn new() -> Self {
        Self::with_head("main")
    }

    fn with_head(branch: &str) -> Self {
        require_git();
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir(&home).unwrap();
        let git = dir.path().join("git");
        fs::write(
            &git,
            format!(
                "#!/bin/sh\nexport HOME='{}'\nexport GIT_CONFIG_NOSYSTEM=1\nexport GIT_CONFIG_GLOBAL=/dev/null\nexec git \"$@\"\n",
                home.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let work = dir.path().join("work");
        fs::create_dir(&work).unwrap();
        let mut options = git2::RepositoryInitOptions::new();
        options.initial_head(branch);
        git2::Repository::init_opts(&work, &options).unwrap();
        let repo = GitRepository::open(&work).unwrap().with_git(&git);
        let fixture = Self {
            dir,
            git,
            work,
            repo,
        };
        fixture.configure(&fixture.work);
        fixture
    }

    fn configure(&self, dir: &Path) {
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/hooks"),
            ("pull.rebase", "false"),
        ] {
            self.git_in(dir, &["config", key, value]);
        }
    }

    /// Runs git in `dir`; panics with its output when it fails.
    fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.try_git_in(dir, args);
        out.unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
    }

    fn try_git_in(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        let output = Command::new(&self.git)
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(format!("{}{}", text(&output.stderr), text(&output.stdout)))
        }
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.work, args)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.work.join(path)).unwrap()
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn changes(&self) -> Vec<(String, ChangeKind, bool)> {
        let mut out: Vec<_> = self
            .repo
            .status()
            .unwrap()
            .changes
            .into_iter()
            .map(|c| (c.path.to_string_lossy().into_owned(), c.kind, c.staged))
            .collect();
        out.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
        out
    }

    /// A bare `origin` with `main` pushed and tracked.
    fn with_origin(&self) -> PathBuf {
        let origin = self.dir.path().join("origin.git");
        self.git_in(
            self.dir.path(),
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        self.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
        self.git(&["push", "-q", "-u", "origin", "main"]);
        origin
    }

    /// A second clone of `origin`, for commits the first one does not have.
    fn other_clone(&self, origin: &Path) -> PathBuf {
        let other = self.dir.path().join("other");
        self.git_in(
            self.dir.path(),
            &["clone", "-q", origin.to_str().unwrap(), "other"],
        );
        self.configure(&other);
        other
    }

    fn commit_in(&self, dir: &Path, path: &str, content: &str, message: &str) {
        fs::write(dir.join(path), content).unwrap();
        self.git_in(dir, &["add", "-A"]);
        self.git_in(dir, &["commit", "-q", "-m", message]);
    }

    fn origin_main(&self, origin: &Path) -> String {
        self.git_in(origin, &["rev-parse", "main"])
    }

    /// Leaves `f.txt` conflicted by a merge of `other` into `main`.
    fn conflict(&self) {
        self.write("f.txt", "base\n");
        self.commit_all("base");
        self.git(&["checkout", "-q", "-b", "other"]);
        self.write("f.txt", "theirs\n");
        self.commit_all("theirs");
        self.git(&["checkout", "-q", "main"]);
        self.write("f.txt", "ours\n");
        self.commit_all("ours");
        assert!(self.try_git_in(&self.work, &["merge", "other"]).is_err());
    }

    fn hook(&self, name: &str, script: &str) {
        let path = self.work.join(".git/hooks").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn change(path: &str, kind: ChangeKind, staged: bool) -> (String, ChangeKind, bool) {
    (path.to_owned(), kind, staged)
}

fn refs(repo: &GitRepository, kind: RefKind) -> Vec<RefEntry> {
    repo.refs(kind).unwrap()
}

fn find<'a>(refs: &'a [RefEntry], name: &str) -> &'a RefEntry {
    refs.iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no ref {name} in {refs:?}"))
}

// Status

#[test]
fn status_maps_each_kind_of_change() {
    let f = Fixture::new();
    for name in ["a.txt", "b.txt", "c.txt"] {
        f.write(name, name);
    }
    f.commit_all("init");
    f.write("a.txt", "changed");
    fs::remove_file(f.work.join("b.txt")).unwrap();
    f.git(&["mv", "c.txt", "c2.txt"]);
    f.write("e.txt", "e");
    f.git(&["add", "e.txt"]);
    f.write("new.txt", "n");
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, false),
            change("b.txt", ChangeKind::Deleted, false),
            change("c2.txt", ChangeKind::Renamed, true),
            change("e.txt", ChangeKind::Added, true),
            change("new.txt", ChangeKind::Untracked, false),
        ]
    );
}

#[test]
fn a_file_staged_and_modified_again_appears_twice() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    f.git(&["add", "a.txt"]);
    f.write("a.txt", "3");
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, false),
            change("a.txt", ChangeKind::Modified, true),
        ]
    );
}

#[test]
fn head_is_a_branch_an_unborn_branch_or_a_detached_commit() {
    let f = Fixture::new();
    let branch = |upstream: Option<&str>| Head::Branch {
        name: "main".into(),
        upstream: upstream.map(str::to_owned),
    };
    assert_eq!(f.repo.status().unwrap().head, branch(None));
    f.write("a.txt", "1");
    f.commit_all("init");
    assert_eq!(f.repo.status().unwrap().head, branch(None));
    f.git(&["checkout", "-q", "--detach"]);
    let Head::Detached { short_id } = f.repo.status().unwrap().head else {
        panic!("HEAD is detached");
    };
    assert_eq!(short_id.len(), 7);
    assert!(f.head().starts_with(&short_id));
}

#[test]
fn opening_a_plain_directory_fails() {
    require_git();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        GitRepository::open(dir.path()).unwrap_err(),
        GitError::NotARepository(dir.path().to_path_buf())
    );
}

// Writes

#[test]
fn stage_and_unstage() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    fs::remove_file(f.work.join("b.txt")).unwrap();
    f.write("n.txt", "n");
    for path in ["a.txt", "b.txt", "n.txt"] {
        f.repo.stage(Path::new(path)).unwrap();
    }
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, true),
            change("b.txt", ChangeKind::Deleted, true),
            change("n.txt", ChangeKind::Added, true),
        ]
    );
    f.repo.unstage(Path::new("a.txt")).unwrap();
    f.repo.unstage(Path::new("n.txt")).unwrap();
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, false),
            change("b.txt", ChangeKind::Deleted, true),
            change("n.txt", ChangeKind::Untracked, false),
        ]
    );
}

#[test]
fn unstage_before_the_first_commit() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.repo.stage(Path::new("a.txt")).unwrap();
    assert_eq!(f.changes(), vec![change("a.txt", ChangeKind::Added, true)]);
    f.repo.unstage(Path::new("a.txt")).unwrap();
    assert_eq!(
        f.changes(),
        vec![change("a.txt", ChangeKind::Untracked, false)]
    );
}

#[test]
fn stage_all_leaves_conflicts_alone() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    f.conflict();
    f.repo.stage_all().unwrap();
    assert_eq!(
        f.changes(),
        vec![change("f.txt", ChangeKind::Conflicted, false)]
    );

    f.write("a.txt", "2");
    f.write("n.txt", "n");
    f.repo.stage_all().unwrap();
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, true),
            change("f.txt", ChangeKind::Conflicted, false),
            change("n.txt", ChangeKind::Added, true),
        ]
    );
}

#[test]
fn discard_restores_the_index_version() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    f.write("n.txt", "n");
    f.repo.discard(Path::new("a.txt")).unwrap();
    f.repo.discard(Path::new("n.txt")).unwrap();
    assert_eq!(f.read("a.txt"), "1");
    assert!(!f.work.join("n.txt").exists());
    assert_eq!(f.changes(), vec![]);

    // The staged side stays.
    f.write("b.txt", "2");
    f.git(&["add", "b.txt"]);
    f.write("b.txt", "3");
    f.repo.discard(Path::new("b.txt")).unwrap();
    assert_eq!(f.read("b.txt"), "2");
    assert_eq!(
        f.changes(),
        vec![change("b.txt", ChangeKind::Modified, true)]
    );
}

#[test]
fn a_directory_stages_unstages_and_discards_as_a_whole() {
    let f = Fixture::new();
    f.write("src/a.txt", "1");
    f.write("src/deep/b.txt", "1");
    f.write("srcs.txt", "1");
    f.commit_all("init");
    f.write("src/a.txt", "2");
    f.write("src/deep/b.txt", "2");
    f.write("src/n.txt", "n");
    f.write("srcs.txt", "2");

    f.repo.stage(Path::new("src")).unwrap();
    assert_eq!(
        f.changes(),
        vec![
            change("src/a.txt", ChangeKind::Modified, true),
            change("src/deep/b.txt", ChangeKind::Modified, true),
            change("src/n.txt", ChangeKind::Added, true),
            change("srcs.txt", ChangeKind::Modified, false),
        ]
    );

    f.repo.unstage(Path::new("src")).unwrap();
    assert_eq!(
        f.changes(),
        vec![
            change("src/a.txt", ChangeKind::Modified, false),
            change("src/deep/b.txt", ChangeKind::Modified, false),
            change("src/n.txt", ChangeKind::Untracked, false),
            change("srcs.txt", ChangeKind::Modified, false),
        ]
    );

    // A sibling whose name only starts the same stays.
    f.repo.discard(Path::new("src")).unwrap();
    assert_eq!(f.read("src/a.txt"), "1");
    assert_eq!(f.read("src/deep/b.txt"), "1");
    assert!(!f.work.join("src/n.txt").exists());
    assert_eq!(
        f.changes(),
        vec![change("srcs.txt", ChangeKind::Modified, false)]
    );
}

#[test]
fn a_directory_unstages_before_the_first_commit() {
    let f = Fixture::new();
    f.write("src/a.txt", "1");
    f.repo.stage(Path::new("src")).unwrap();
    f.repo.unstage(Path::new("src")).unwrap();
    assert_eq!(
        f.changes(),
        vec![change("src/a.txt", ChangeKind::Untracked, false)]
    );
}

#[test]
fn unstage_all_and_discard_all_act_on_their_group() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    f.write("b.txt", "2");
    f.write("n.txt", "n");
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.repo.stage(Path::new("n.txt")).unwrap();
    f.repo.unstage_all().unwrap();
    assert_eq!(
        f.changes(),
        vec![
            change("a.txt", ChangeKind::Modified, false),
            change("b.txt", ChangeKind::Modified, false),
            change("n.txt", ChangeKind::Untracked, false),
        ]
    );

    // The staged side stays; tracked files go back, untracked ones go away.
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.write("u.txt", "u");
    f.repo.discard_all().unwrap();
    assert_eq!(f.read("a.txt"), "2");
    assert_eq!(f.read("b.txt"), "1");
    assert!(!f.work.join("n.txt").exists());
    assert!(!f.work.join("u.txt").exists());
    assert_eq!(
        f.changes(),
        vec![change("a.txt", ChangeKind::Modified, true)]
    );
}

#[test]
fn unstage_all_before_the_first_commit() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.repo.unstage_all().unwrap();
    assert_eq!(
        f.changes(),
        vec![change("a.txt", ChangeKind::Untracked, false)]
    );
}

#[test]
fn stash_all_or_only_the_staged_changes() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    f.write("b.txt", "2");
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.repo.stash(StashScope::Staged, None).unwrap();
    assert_eq!(
        f.changes(),
        vec![change("b.txt", ChangeKind::Modified, false)]
    );
    f.write("n.txt", "n");
    f.repo.stash(StashScope::All, None).unwrap();
    assert_eq!(f.changes(), vec![]);
    assert_eq!(refs(&f.repo, RefKind::Stash).len(), 2);
}

#[test]
fn a_stash_message_names_the_entry_and_a_blank_one_is_git_default() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    f.write("a.txt", "2");
    f.repo
        .stash(StashScope::All, Some("  -spike on a  "))
        .unwrap();
    f.write("a.txt", "3");
    f.repo.stash(StashScope::All, Some("   ")).unwrap();
    let stashes = refs(&f.repo, RefKind::Stash);
    let message = |i: usize| stashes[i].detail.message.clone().unwrap_or_default();
    assert!(message(0).starts_with("WIP on "), "{}", message(0));
    assert_eq!(message(1), "On main: -spike on a");
}

#[test]
fn commit_records_only_staged_files() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    assert_eq!(f.repo.commit("nothing"), Err(GitError::NothingToCommit));
    f.write("a.txt", "2");
    f.write("b.txt", "2");
    f.repo.stage(Path::new("a.txt")).unwrap();
    let id = f.repo.commit("Change a").unwrap();
    assert_eq!(id.0, f.head());
    assert_eq!(f.git(&["log", "-1", "--format=%s"]), "Change a");
    assert_eq!(
        f.changes(),
        vec![change("b.txt", ChangeKind::Modified, false)]
    );
}

#[test]
fn the_first_commit_works() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    assert_eq!(f.repo.commit("empty"), Err(GitError::NothingToCommit));
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.repo.commit("First").unwrap();
    assert_eq!(f.changes(), vec![]);
}

#[test]
fn paths_outside_the_repository_are_refused() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let outside = f.dir.path().join("outside.txt");
    fs::write(&outside, "x").unwrap();
    assert!(f.repo.stage(Path::new("../outside.txt")).is_err());
    assert!(f.repo.stage(&outside).is_err());
    assert!(f.repo.discard(&outside).is_err());
    assert!(outside.exists());
    assert_eq!(f.changes(), vec![]);
}

// Hooks

#[test]
fn a_failing_pre_commit_hook_stops_the_commit() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let before = f.head();
    f.hook(
        "pre-commit",
        "#!/bin/sh\necho 'lint failed: a.txt'\nexit 1\n",
    );
    f.write("a.txt", "2");
    f.repo.stage(Path::new("a.txt")).unwrap();
    let Err(GitError::Command(output)) = f.repo.commit("Change a") else {
        panic!("the hook rejects the commit");
    };
    assert!(output.contains("lint failed: a.txt"), "{output}");
    assert_eq!(f.head(), before);
    assert_eq!(
        f.changes(),
        vec![change("a.txt", ChangeKind::Modified, true)]
    );
}

#[test]
fn a_commit_msg_hook_can_change_the_message() {
    let f = Fixture::new();
    f.hook(
        "commit-msg",
        "#!/bin/sh\necho 'Signed-off-by: Hook' >> \"$1\"\n",
    );
    f.write("a.txt", "1");
    f.repo.stage(Path::new("a.txt")).unwrap();
    f.repo.commit("First").unwrap();
    assert!(
        f.git(&["log", "-1", "--format=%B"])
            .contains("Signed-off-by: Hook")
    );
}

// Refs

#[test]
fn branches_carry_upstream_ahead_and_merged() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("one");
    f.git(&["branch", "done"]);
    f.write("a.txt", "2");
    f.commit_all("two");
    f.with_origin();
    f.write("a.txt", "3");
    f.commit_all("three");
    f.git(&["branch", "topic"]);
    f.git(&["checkout", "-q", "-b", "ahead-of-main"]);
    f.write("b.txt", "b");
    f.commit_all("four");
    f.git(&["checkout", "-q", "main"]);

    let branches = refs(&f.repo, RefKind::Branch);
    let main = find(&branches, "main");
    assert!(main.current);
    assert_eq!(branches[0].name, "main", "the current branch comes first");
    assert_eq!(main.detail.upstream.as_deref(), Some("origin/main"));
    assert_eq!(main.detail.ahead, 1);
    assert!(!main.detail.merged);
    assert!(main.detail.time.is_some());
    assert!(find(&branches, "done").detail.merged);
    // Same tip as the default branch: not merged.
    assert!(!find(&branches, "topic").detail.merged);
    assert!(!find(&branches, "ahead-of-main").detail.merged);
}

#[test]
fn the_default_branch_comes_from_the_remote_head() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("one");
    f.git(&["branch", "old"]);
    f.write("a.txt", "2");
    f.commit_all("two");
    f.git(&["checkout", "-q", "-b", "trunk"]);
    f.write("a.txt", "3");
    f.commit_all("three");
    f.git(&["checkout", "-q", "main"]);
    f.with_origin();
    f.git(&["push", "-q", "origin", "trunk"]);
    f.git(&["remote", "set-head", "origin", "trunk"]);

    let branches = refs(&f.repo, RefKind::Branch);
    assert!(
        find(&branches, "main").detail.merged,
        "main is in trunk's history"
    );
    assert!(!find(&branches, "trunk").detail.merged);
    assert!(find(&branches, "old").detail.merged);
}

#[test]
fn master_is_the_default_without_main() {
    let f = Fixture::with_head("master");
    f.write("a.txt", "1");
    f.commit_all("one");
    f.git(&["branch", "old"]);
    f.write("a.txt", "2");
    f.commit_all("two");
    let branches = refs(&f.repo, RefKind::Branch);
    assert!(find(&branches, "old").detail.merged);
    assert!(!find(&branches, "master").detail.merged);
}

#[test]
fn remotes_stashes_and_tags() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    f.git(&[
        "remote",
        "add",
        "origin",
        "https://user:token@github.com/acme/api.git",
    ]);
    let remotes = refs(&f.repo, RefKind::Remote);
    assert_eq!(
        find(&remotes, "origin").detail.url.as_deref(),
        Some("github.com/acme/api")
    );

    f.write("a.txt", "2");
    f.git(&["stash", "push", "-q", "-m", "wip refund"]);
    let stashes = refs(&f.repo, RefKind::Stash);
    let stash = find(&stashes, "stash@{0}");
    assert!(
        stash
            .detail
            .message
            .as_deref()
            .unwrap()
            .contains("wip refund")
    );
    assert!(stash.detail.time.is_some());

    f.git(&["tag", "v1.0.0"]);
    f.git(&["tag", "-a", "v1.0.1", "-m", "release"]);
    let tags = refs(&f.repo, RefKind::Tag);
    assert!(find(&tags, "v1.0.0").detail.time.is_some());
    assert!(find(&tags, "v1.0.1").detail.time.is_some());
}

// Sync

#[test]
fn sync_pushes_local_commits() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    assert_eq!(
        f.repo.status().unwrap().head,
        Head::Branch {
            name: "main".into(),
            upstream: Some("origin/main".into())
        }
    );
    // Nothing to pull or push.
    f.repo.sync().unwrap();
    f.write("a.txt", "2");
    f.commit_all("two");
    f.repo.sync().unwrap();
    assert_eq!(f.origin_main(&origin), f.head());
}

#[test]
fn pull_takes_remote_commits_and_pushes_nothing() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "b.txt", "2", "remote change");
    f.git_in(&other, &["push", "-q"]);
    let theirs = f.origin_main(&origin);
    f.write("a.txt", "2");
    f.commit_all("local change");

    f.repo.pull().unwrap();
    assert_eq!(f.read("b.txt"), "2");
    assert_eq!(f.origin_main(&origin), theirs, "nothing pushed");
}

#[test]
fn sync_fast_forwards_and_merges() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);

    f.commit_in(&other, "b.txt", "2", "remote change");
    f.git_in(&other, &["push", "-q"]);
    f.repo.sync().unwrap();
    assert_eq!(f.read("b.txt"), "2");

    f.commit_in(&other, "b.txt", "3", "remote again");
    f.git_in(&other, &["push", "-q"]);
    f.write("a.txt", "2");
    f.commit_all("local change");
    f.repo.sync().unwrap();
    assert_eq!(f.read("a.txt"), "2");
    assert_eq!(f.read("b.txt"), "3");
    assert_eq!(f.origin_main(&origin), f.head());
    let parents = f.git(&["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "a merge commit");
}

#[test]
fn sync_stops_on_conflicts_without_pushing() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "a.txt", "theirs", "remote");
    f.git_in(&other, &["push", "-q"]);
    let remote = f.origin_main(&origin);
    f.write("a.txt", "ours");
    f.commit_all("local");

    assert_eq!(f.repo.sync(), Err(GitError::Conflict));
    assert_eq!(f.origin_main(&origin), remote);
    let status = f.repo.status().unwrap();
    let rows = coris_git::rows(&status.changes, ChangeView::List);
    assert!(rows.contains(&Row::GroupHeader {
        group: Group::Merge,
        count: 1
    }));
}

/// A local and a remote commit on different files, then a sync with
/// `config` set: the local commit lands on top of the remote one.
fn sync_rebases_with(config: &[&str]) {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "b.txt", "2", "remote change");
    f.git_in(&other, &["push", "-q"]);
    let remote = f.origin_main(&origin);
    f.write("a.txt", "2");
    f.commit_all("local change");
    f.git(config);

    f.repo.sync().unwrap();
    assert_eq!((f.read("a.txt"), f.read("b.txt")), ("2".into(), "2".into()));
    let parents = f.git(&["log", "-1", "--format=%P"]);
    assert_eq!(
        parents.trim(),
        remote,
        "replayed on the remote commit, no merge"
    );
    assert_eq!(f.git(&["log", "-1", "--format=%s"]).trim(), "local change");
    assert_eq!(f.origin_main(&origin), f.head());
}

#[test]
fn sync_rebases_when_pull_rebase_is_set() {
    sync_rebases_with(&["config", "pull.rebase", "true"]);
}

#[test]
fn sync_rebases_when_the_branch_asks_for_it() {
    sync_rebases_with(&["config", "branch.main.rebase", "true"]);
}

#[test]
fn the_branch_setting_wins_over_pull_rebase() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.write("b.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "b.txt", "2", "remote change");
    f.git_in(&other, &["push", "-q"]);
    f.write("a.txt", "2");
    f.commit_all("local change");
    f.git(&["config", "pull.rebase", "true"]);
    f.git(&["config", "branch.main.rebase", "false"]);

    f.repo.sync().unwrap();
    let parents = f.git(&["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "a merge commit");
    assert_eq!(f.origin_main(&origin), f.head());
}

#[test]
fn a_rebasing_sync_stops_on_conflicts_without_pushing() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.commit_in(&other, "a.txt", "theirs", "remote");
    f.git_in(&other, &["push", "-q"]);
    let remote = f.origin_main(&origin);
    f.write("a.txt", "ours");
    f.commit_all("local");
    let local = f.head();
    f.git(&["config", "pull.rebase", "true"]);

    assert_eq!(f.repo.sync(), Err(GitError::Conflict));
    assert_eq!(f.origin_main(&origin), remote, "nothing pushed");
    assert!(
        f.work.join(".git/rebase-merge").exists(),
        "a rebase is in progress"
    );
    f.repo.abort_rebase().unwrap();
    assert_eq!(f.head(), local, "the abort of 025 puts the branch back");
}

#[test]
fn sync_reports_an_unreachable_remote() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    f.with_origin();
    f.git(&["remote", "set-url", "origin", "/nonexistent/origin.git"]);
    f.write("a.txt", "2");
    f.commit_all("two");
    let before = f.head();
    assert!(matches!(f.repo.sync(), Err(GitError::Command(_))));
    assert_eq!(f.head(), before);
}

#[test]
fn sync_needs_a_branch_with_an_upstream() {
    let f = Fixture::new();
    f.write("a.txt", "1");
    f.commit_all("init");
    let before = f.head();
    assert!(matches!(f.repo.sync(), Err(GitError::Command(_))));
    f.git(&["checkout", "-q", "--detach"]);
    assert!(matches!(f.repo.sync(), Err(GitError::Command(_))));
    assert_eq!(f.head(), before);
}

/// Prints the status of the current directory grouped as the panel groups it
/// (quickstart.md step 3): `cargo test -p coris_git --test repository -- --ignored --nocapture`.
#[test]
#[ignore]
fn print_status_of_current_dir() {
    let repo = GitRepository::open(std::env::current_dir().unwrap()).unwrap();
    let status = repo.status().unwrap();
    println!("{:?}", status.head);
    for row in coris_git::rows(&status.changes, ChangeView::List) {
        match row {
            Row::GroupHeader { group, count } => println!("{} ({count})", group.title()),
            Row::Dir { label, .. } => println!("  {label}"),
            Row::File { change, .. } => {
                let FileChange { path, kind, .. } = change;
                println!("  {} {}", coris_git::status_letter(kind), path.display());
            }
        }
    }
}

#[test]
fn tracked_paths_are_files_in_the_index_and_their_folders() {
    let fx = Fixture::new();
    fx.write(".gitignore", "*.log\nout/\n");
    for file in ["a.log", "a.log.log", "out/tracked", "out/new"] {
        fx.write(file, "x\n");
    }
    fx.git(&["add", "-f", "a.log.log", "out/tracked"]);
    let paths = ["a.log", "a.log.log", "out", "out/tracked", "out/new", "ou"];
    assert_eq!(
        fx.repo.tracked(&paths.map(Path::new)).unwrap(),
        [false, true, true, true, false, false]
    );
}

#[test]
fn a_worktree_has_the_exclude_file_of_its_repository() {
    let fx = Fixture::new();
    fx.write("a", "x\n");
    fx.commit_all("one");
    let tree = fx.dir.path().join("tree");
    fx.git(&["worktree", "add", "-q", tree.to_str().unwrap()]);
    let file = GitRepository::open(&tree).unwrap().exclude_file().unwrap();
    let expected = fx.work.join(".git/info/exclude");
    assert_eq!(
        std::fs::canonicalize(file).unwrap(),
        std::fs::canonicalize(expected).unwrap()
    );
}
