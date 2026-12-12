//! Shared fixture: a real repository in a temporary directory, with `git`
//! run through a wrapper that ignores the user's own configuration.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use coris_git::{ChangeKind, GitRepository, Repository};
use tempfile::TempDir;

pub struct Fixture {
    /// Keeps the directories alive.
    pub dir: TempDir,
    pub git: PathBuf,
    pub work: PathBuf,
    pub repo: GitRepository,
}

pub fn require_git() {
    let found = Command::new("git").arg("--version").output();
    assert!(
        found.is_ok_and(|o| o.status.success()),
        "these tests run the `git` executable; install git and put it on PATH"
    );
}

impl Fixture {
    pub fn new() -> Self {
        Self::with_head("main")
    }

    pub fn with_head(branch: &str) -> Self {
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

    pub fn configure(&self, dir: &Path) {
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
    pub fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let out = self.try_git_in(dir, args);
        out.unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
    }

    pub fn try_git_in(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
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

    pub fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.work, args)
    }

    pub fn write(&self, path: &str, content: &str) {
        let path = self.work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.work.join(path)).unwrap()
    }

    pub fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn changes(&self) -> Vec<(String, ChangeKind, bool)> {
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
    pub fn with_origin(&self) -> PathBuf {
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
    pub fn other_clone(&self, origin: &Path) -> PathBuf {
        let other = self.dir.path().join("other");
        self.git_in(
            self.dir.path(),
            &["clone", "-q", origin.to_str().unwrap(), "other"],
        );
        self.configure(&other);
        other
    }

    pub fn commit_in(&self, dir: &Path, path: &str, content: &str, message: &str) {
        fs::write(dir.join(path), content).unwrap();
        self.git_in(dir, &["add", "-A"]);
        self.git_in(dir, &["commit", "-q", "-m", message]);
    }
}
