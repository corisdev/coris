//! `GitRepository`: reads with `git2`, writes and the network through the
//! `git` CLI, so hooks, filters, signing and credential helpers behave as in
//! a terminal (research R2).

use std::ffi::{OsStr, OsString};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::status::git_error;
use crate::{
    BranchChoice, ChangeKind, CommitDiffs, CommitId, DiffSide, FileDiff, GitError, GraphOptions,
    Group, Head, Identity, IdentityField, PlannedCommit, RebaseOutcome, RebasePlan, RebaseTodo,
    RefEntry, RefKind, RemoteEdit, RemoteInfo, RepoStatus, Repository, ResetMode, StashApplied,
    StashRef, StashScope, StopReason, SwitchOutcome, WorktreeInfo, branch, diff, rebase, refs,
    remote, status, worktree,
};

/// A remote name for commands that take no `--` before it: one that starts
/// with `-` would be read as an option.
fn remote_name(name: &str) -> Result<&str, GitError> {
    if name.is_empty() || name.starts_with('-') {
        return Err(GitError::Command(format!(
            "'{name}' is not a valid remote name"
        )));
    }
    Ok(name)
}

/// The remote of remote-tracking branch `name` and the branch's name there.
/// The remote is looked up, since its name can hold a `/`.
fn remote_branch(repo: &git2::Repository, name: &str) -> Result<(String, String), GitError> {
    let found = repo
        .branch_remote_name(&format!("refs/remotes/{name}"))
        .map_err(git_error)?;
    let remote = found.as_str().map_err(git_error)?;
    name.strip_prefix(remote)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(|branch| (remote.to_owned(), branch.to_owned()))
        .ok_or_else(|| GitError::Command(format!("'{name}' is not a branch of '{remote}'")))
}

/// The id git gives a file with these bytes; two texts with one id are the
/// same.
pub fn blob_id(bytes: &[u8]) -> String {
    git2::Oid::hash_object(git2::ObjectType::Blob, bytes)
        .map(|id| id.to_string())
        .unwrap_or_default()
}

/// A repository on disk. Holds no open handle: every call opens it again, so
/// one instance can be shared across threads (research R3).
#[derive(Debug, Clone)]
pub struct GitRepository {
    root: PathBuf,
    git: PathBuf,
}

impl GitRepository {
    /// Opens the repository that contains `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GitError> {
        let path = path.as_ref();
        let not_a_repo = || GitError::NotARepository(path.to_path_buf());
        let repo = git2::Repository::discover(path).map_err(|_| not_a_repo())?;
        let root = repo.workdir().ok_or_else(not_a_repo)?.to_path_buf();
        Ok(Self {
            root,
            git: PathBuf::from("git"),
        })
    }

    /// Uses `git` as the program for writes instead of `git` on `PATH`.
    pub fn with_git(mut self, git: impl Into<PathBuf>) -> Self {
        self.git = git.into();
        self
    }

    /// The working tree's root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether each of `paths`, relative to the root, is tracked or a folder
    /// holding a tracked file: git ignores neither, whatever the rules say.
    pub fn tracked(&self, paths: &[&Path]) -> Result<Vec<bool>, GitError> {
        status::tracked(&self.repo()?, paths)
    }

    /// The repository's own ignore rules, shared by its worktrees.
    pub fn exclude_file(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo()?.commondir().join("info").join("exclude"))
    }

    fn repo(&self) -> Result<git2::Repository, GitError> {
        git2::Repository::open(&self.root).map_err(git_error)
    }

    /// Runs the git program in the root: no shell, no prompt for
    /// credentials. A non-zero exit returns its output, trimmed.
    fn run_git<S: AsRef<OsStr>>(
        &self,
        args: &[S],
        stdin: Option<&[u8]>,
    ) -> Result<String, GitError> {
        self.run_git_env(args, stdin, &[])
    }

    /// [`Self::run_git`] with extra environment variables.
    fn run_git_env<S: AsRef<OsStr>>(
        &self,
        args: &[S],
        stdin: Option<&[u8]>,
        envs: &[(&str, &OsStr)],
    ) -> Result<String, GitError> {
        let mut command = Command::new(&self.git);
        command
            .args(args)
            .envs(envs.iter().copied())
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => GitError::GitMissing,
            _ => GitError::Command(e.to_string()),
        })?;
        if let Some(input) = stdin
            && let Some(mut pipe) = child.stdin.take()
        {
            pipe.write_all(input)
                .map_err(|e| GitError::Command(e.to_string()))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|e| GitError::Command(e.to_string()))?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if output.status.success() {
            return Ok(stdout);
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let text = match (stderr.is_empty(), stdout.is_empty()) {
            (false, false) => format!("{stderr}\n{stdout}"),
            (false, true) => stderr,
            (true, _) => stdout,
        };
        Err(GitError::Command(text))
    }

    /// `git cherry-pick` or `git revert` of one commit (`-m 1` for a merge).
    /// A failure that leaves the operation in progress is aborted, so the
    /// repository is left as it was; one the user had already started is
    /// left alone.
    fn pick_or_revert(
        &self,
        id: &CommitId,
        command: &str,
        state_file: &str,
        extra: &[&str],
    ) -> Result<(), GitError> {
        let repo = self.repo()?;
        let oid = git2::Oid::from_str(&id.0).map_err(git_error)?;
        let merge = repo.find_commit(oid).map_err(git_error)?.parent_count() > 1;
        let mut args = vec![command];
        args.extend_from_slice(extra);
        if merge {
            args.extend(["-m", "1"]);
        }
        args.push(id.0.as_str());
        let started_before = repo.path().join(state_file).exists();
        let result = self.run_git(&args, None).map(drop);
        if result.is_err() && !started_before && repo.path().join(state_file).exists() {
            let _ = self.run_git(&[command, "--abort"], None);
        }
        result
    }

    fn run_on_path(&self, args: &[&str], path: &Path) -> Result<(), GitError> {
        inside(path)?;
        let mut all: Vec<OsString> = args.iter().map(OsString::from).collect();
        all.push("--".into());
        all.push(path.as_os_str().to_owned());
        self.run_git(&all, None).map(drop)
    }

    /// The paths of one group, NUL-separated for `--pathspec-from-file`, and
    /// the untracked ones among them.
    /// The changes of group `wanted` (under directory or file `under` when
    /// given): the tracked ones NUL-separated for `--pathspec-from-file`,
    /// the untracked ones apart.
    fn group_paths(
        &self,
        wanted: Group,
        under: Option<&Path>,
    ) -> Result<(Vec<u8>, Vec<PathBuf>), GitError> {
        let mut paths: Vec<u8> = Vec::new();
        let mut untracked = Vec::new();
        for change in self.status()?.changes {
            if crate::group(&change) != wanted
                || under.is_some_and(|under| !change.path.starts_with(under))
            {
                continue;
            }
            if change.kind == ChangeKind::Untracked {
                untracked.push(change.path);
            } else {
                paths.extend_from_slice(change.path.as_os_str().as_encoded_bytes());
                paths.push(0);
            }
        }
        Ok((paths, untracked))
    }

    /// Tracked files go back to their index version; untracked ones are
    /// deleted. Staged changes are kept.
    fn discard_paths(&self, tracked: Vec<u8>, untracked: Vec<PathBuf>) -> Result<(), GitError> {
        if !tracked.is_empty() {
            self.run_git(
                &["restore", "--pathspec-from-file=-", "--pathspec-file-nul"],
                Some(&tracked),
            )?;
        }
        if !untracked.is_empty() {
            let mut args: Vec<OsString> = ["clean", "-f", "-q", "--"]
                .iter()
                .map(OsString::from)
                .collect();
            args.extend(untracked.into_iter().map(PathBuf::into_os_string));
            self.run_git(&args, None)?;
        }
        Ok(())
    }

    fn head_is_unborn(&self) -> Result<bool, GitError> {
        Ok(self.repo()?.head().is_err())
    }

    /// Whether committing now would record anything: the index differs from
    /// HEAD (or, before the first commit, holds a file).
    fn index_differs_from_head(&self) -> Result<bool, GitError> {
        let repo = self.repo()?;
        let index = repo.index().map_err(git_error)?;
        let tree = match repo.head() {
            Ok(head) => Some(head.peel_to_tree().map_err(git_error)?),
            Err(_) => return Ok(!index.is_empty()),
        };
        let diff = repo
            .diff_tree_to_index(tree.as_ref(), Some(&index), None)
            .map_err(git_error)?;
        Ok(diff.deltas().len() > 0)
    }

    /// Checks that `stash` still names the same commit: entry `index` of
    /// the `refs/stash` reflog, read with `git2` (research R3).
    fn check_stash(&self, stash: &StashRef) -> Result<(), GitError> {
        let repo = self.repo()?;
        let reflog = repo.reflog("refs/stash").map_err(git_error)?;
        match reflog.get(stash.index) {
            Some(entry) if entry.id_new().to_string() == stash.id.0 => Ok(()),
            _ => Err(GitError::StashMoved),
        }
    }

    /// Runs a `git stash` command that applies a stash. A failure that
    /// leaves new conflicts in the index is `Conflicts`: git kept the stash.
    fn run_stash_apply(&self, args: &[String]) -> Result<StashApplied, GitError> {
        let conflicted_before = self.has_conflicts()?;
        match self.run_git(args, None) {
            Ok(_) => Ok(StashApplied::Clean),
            Err(GitError::Command(text)) => {
                if !conflicted_before && self.has_conflicts()? {
                    Ok(StashApplied::Conflicts)
                } else {
                    Err(GitError::Command(text))
                }
            }
            Err(error) => Err(error),
        }
    }

    /// The commit `refs/stash` points to, if any stash exists.
    fn stash_tip(&self) -> Result<Option<String>, GitError> {
        match self.run_git(&["rev-parse", "-q", "--verify", "refs/stash"], None) {
            Ok(id) => Ok(Some(id)),
            Err(GitError::Command(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Runs `git switch` for a choice; a refusal for colliding files comes
    /// back as `WouldOverwrite`.
    fn run_switch(&self, branch: &BranchChoice, discard: bool) -> Result<(), GitError> {
        let mut args: Vec<String> = vec!["switch".into()];
        if discard {
            args.push("--discard-changes".into());
        }
        if branch.remote {
            let local = branch
                .name
                .split_once('/')
                .map_or(branch.name.as_str(), |(_, rest)| rest);
            let exists = self
                .repo()?
                .find_branch(local, git2::BranchType::Local)
                .is_ok();
            if exists {
                args.push(local.to_owned());
            } else {
                args.push("--track".into());
                args.push(branch.name.clone());
            }
        } else {
            args.push(branch.name.clone());
        }
        self.run_git(&args, None)
            .map(drop)
            .map_err(|error| match error {
                GitError::Command(text) => match branch::parse_would_overwrite(&text) {
                    Some(files) => GitError::WouldOverwrite { files },
                    None => GitError::Command(text),
                },
                other => other,
            })
    }

    /// Stashes everything (tracked and untracked). `true` when a stash entry
    /// was created.
    fn stash_for_switch(&self) -> Result<bool, GitError> {
        let from = status::head(&self.repo()?)?.label().to_owned();
        let before = self.stash_tip()?;
        self.run_git(
            &[
                "stash".to_owned(),
                "push".into(),
                "-q".into(),
                "--include-untracked".into(),
                "-m".into(),
                format!("Coris: changes from {from}"),
            ],
            None,
        )?;
        Ok(self.stash_tip()? != before)
    }

    fn apply_hunk(
        &self,
        diff: &FileDiff,
        hunk: usize,
        side: DiffSide,
        args: &[&str],
    ) -> Result<(), GitError> {
        if diff.side != side {
            return Err(GitError::Command(
                "fatal: this hunk is on the other side of the index".into(),
            ));
        }
        if hunk >= diff.hunks.len() {
            return Err(GitError::Command(format!(
                "fatal: the file has no hunk {hunk}"
            )));
        }
        inside(&diff.path)?;
        let patch = diff::hunk_patch(diff, hunk);
        let mut all = vec!["apply"];
        all.extend_from_slice(args);
        all.extend(["--whitespace=nowarn", "-"]);
        self.run_git(&all, Some(patch.as_bytes())).map(drop)
    }

    /// `<gitdir>/rebase-merge`: present while a rebase is in progress.
    fn rebase_dir(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo()?.path().join("rebase-merge"))
    }

    /// `<gitdir>/coris-rebase`: Coris's todo and messages.
    fn rebase_work_dir(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo()?.path().join(rebase::WORK_DIR))
    }

    fn rebase_in_progress(&self) -> Result<bool, GitError> {
        let repo = self.repo()?;
        Ok(repo.path().join("rebase-merge").exists() || repo.path().join("rebase-apply").exists())
    }

    /// After `git rebase` (start or continue) returned `result`: `Done` when
    /// git left no rebase in progress, `Stopped` at a new stop, else git's
    /// refusal. `step_before` is the step of the stop it continued from.
    fn rebase_outcome(
        &self,
        result: Result<String, GitError>,
        step_before: Option<usize>,
    ) -> Result<RebaseOutcome, GitError> {
        let repo = self.repo()?;
        let conflicts = repo.index().map_err(git_error)?.has_conflicts();
        let Some(mut progress) = status::rebase_progress(&repo, conflicts) else {
            let _ = std::fs::remove_dir_all(self.rebase_work_dir()?);
            return result.map(|_| RebaseOutcome::Done);
        };
        let output = match result {
            Ok(text) => text,
            Err(GitError::Command(text)) => {
                if step_before == Some(progress.step) && progress.reason != StopReason::Edit {
                    return Err(GitError::Command(text));
                }
                text
            }
            Err(error) => return Err(error),
        };
        match &mut progress.reason {
            StopReason::Message(text) | StopReason::Other(text) => *text = output,
            StopReason::Conflict | StopReason::Edit => {}
        }
        Ok(RebaseOutcome::Stopped(progress))
    }

    /// How `git pull` should join the remote's commits, as the user's git
    /// configuration says: `branch.<name>.rebase`, else `pull.rebase`, else
    /// a merge (FR-017). `interactive` rebases without an editor.
    fn pull_mode(&self, branch: &str) -> Result<&'static str, GitError> {
        let config = self
            .repo()?
            .config()
            .and_then(|mut c| c.snapshot())
            .map_err(git_error)?;
        let value = config
            .get_string(&format!("branch.{branch}.rebase"))
            .or_else(|_| config.get_string("pull.rebase"));
        Ok(
            match value.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Ok("merges" | "m") => "--rebase=merges",
                Ok("true" | "yes" | "on" | "1" | "interactive" | "i") => "--rebase",
                _ => "--no-rebase",
            },
        )
    }

    /// `git pull` into the current branch, `current`, from its upstream or
    /// from the remote and ref in `source`.
    fn run_pull(&self, current: &str, source: &[&str]) -> Result<(), GitError> {
        let mut args = vec!["pull", self.pull_mode(current)?, "--no-edit"];
        args.extend_from_slice(source);
        if let Err(error) = self.run_git(&args, None) {
            return Err(if self.has_conflicts()? {
                GitError::Conflict
            } else {
                error
            });
        }
        Ok(())
    }

    /// `git merge --no-ff` of `rev`, whose commit is `oid`. A conflict is
    /// aborted and returned as `MergeConflict`.
    fn merge(&self, oid: git2::Oid, rev: &str) -> Result<(), GitError> {
        let repo = self.repo()?;
        let head =
            repo.head().ok().and_then(|h| h.target()).ok_or_else(|| {
                GitError::Command("fatal: HEAD has no commit to merge into".into())
            })?;
        if head == oid || repo.graph_descendant_of(head, oid).map_err(git_error)? {
            return Err(GitError::AlreadyMerged);
        }
        let merge_head = repo.path().join("MERGE_HEAD");
        let started_before = merge_head.exists();
        match self.run_git(&["merge", "--no-ff", "--no-edit", rev], None) {
            Ok(_) => Ok(()),
            Err(GitError::Command(output)) if !started_before && merge_head.exists() => {
                let _ = self.run_git(&["merge", "--abort"], None);
                Err(GitError::MergeConflict(output))
            }
            Err(error) => Err(error),
        }
    }

    fn has_conflicts(&self) -> Result<bool, GitError> {
        let repo = self.repo()?;
        let index = repo.index().map_err(git_error)?;
        Ok(index.has_conflicts())
    }
}

/// A path must be relative and stay inside the repository.
pub(crate) fn inside(path: &Path) -> Result<(), GitError> {
    let ok = path.components().next().is_some()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if ok {
        Ok(())
    } else {
        Err(GitError::Command(format!(
            "fatal: {}: is outside repository",
            path.display()
        )))
    }
}

impl Repository for GitRepository {
    fn status(&self) -> Result<RepoStatus, GitError> {
        status::read(&self.repo()?)
    }

    fn stage(&self, path: &Path) -> Result<(), GitError> {
        self.run_on_path(&["add", "-A"], path)
    }

    fn unstage(&self, path: &Path) -> Result<(), GitError> {
        if self.head_is_unborn()? {
            // `-r`: the path may be a directory of the tree view.
            self.run_on_path(&["rm", "--cached", "-r", "-q"], path)
        } else {
            self.run_on_path(&["restore", "--staged"], path)
        }
    }

    fn stage_all(&self) -> Result<(), GitError> {
        let status = self.status()?;
        let mut paths: Vec<u8> = Vec::new();
        for change in &status.changes {
            if crate::group(change) == Group::Unstaged {
                paths.extend_from_slice(change.path.as_os_str().as_encoded_bytes());
                paths.push(0);
            }
        }
        if paths.is_empty() {
            return Ok(());
        }
        self.run_git(
            &["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"],
            Some(&paths),
        )
        .map(drop)
    }

    fn discard(&self, path: &Path) -> Result<(), GitError> {
        inside(path)?;
        let (tracked, untracked) = self.group_paths(Group::Unstaged, Some(path))?;
        self.discard_paths(tracked, untracked)
    }

    fn unstage_all(&self) -> Result<(), GitError> {
        let (paths, _) = self.group_paths(Group::Staged, None)?;
        if paths.is_empty() {
            return Ok(());
        }
        let args: &[&str] = if self.head_is_unborn()? {
            &[
                "rm",
                "--cached",
                "-q",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ]
        } else {
            &[
                "restore",
                "--staged",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ]
        };
        self.run_git(args, Some(&paths)).map(drop)
    }

    fn discard_all(&self) -> Result<(), GitError> {
        let (tracked, untracked) = self.group_paths(Group::Unstaged, None)?;
        self.discard_paths(tracked, untracked)
    }

    fn stash(&self, scope: StashScope, message: Option<&str>) -> Result<(), GitError> {
        let mut args = vec![
            "stash",
            "push",
            "-q",
            match scope {
                StashScope::All => "--include-untracked",
                StashScope::Staged => "--staged",
            },
        ];
        if let Some(message) = message.map(str::trim).filter(|m| !m.is_empty()) {
            // `-m` takes the next argument as it is, even one starting with `-`.
            args.extend(["-m", message]);
        }
        self.run_git(&args, None).map(drop)
    }

    fn commit(&self, message: &str) -> Result<CommitId, GitError> {
        if !self.index_differs_from_head()? {
            return Err(GitError::NothingToCommit);
        }
        self.run_git(&["commit", "-q", "-F", "-"], Some(message.as_bytes()))?;
        let repo = self.repo()?;
        let id = repo.refname_to_id("HEAD").map_err(git_error)?;
        Ok(CommitId(id.to_string()))
    }

    fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError> {
        refs::read(&mut self.repo()?, kind)
    }

    fn sync(&self) -> Result<(), GitError> {
        self.pull()?;
        self.run_git(&["push"], None).map(drop)
    }

    fn pull(&self) -> Result<(), GitError> {
        let branch = match status::head(&self.repo()?)? {
            Head::Detached { .. } => {
                return Err(GitError::Command("fatal: not on a branch".into()));
            }
            Head::Branch {
                upstream: None,
                name,
            } => {
                return Err(GitError::Command(format!(
                    "fatal: the branch {name} has no upstream branch"
                )));
            }
            Head::Branch { name, .. } => name,
        };
        self.run_pull(&branch, &[])
    }

    fn pull_branch(&self, name: &str) -> Result<(), GitError> {
        let repo = self.repo()?;
        let Head::Branch { name: current, .. } = status::head(&repo)? else {
            return Err(GitError::Command("fatal: not on a branch".into()));
        };
        let (remote, branch) = remote_branch(&repo, name)?;
        let source = format!("refs/heads/{branch}");
        self.run_pull(&current, &[remote_name(&remote)?, &source])
    }

    fn diff(&self, path: &Path, side: DiffSide) -> Result<FileDiff, GitError> {
        diff::read(&self.repo()?, &self.root, path, side)
    }

    fn diff_to(&self, rev: &str) -> Result<Vec<FileDiff>, GitError> {
        diff::to_rev(&self.repo()?, &self.root, rev)
    }

    fn branch_choices(&self) -> Result<Vec<BranchChoice>, GitError> {
        branch::choices(&self.repo()?)
    }

    fn stage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError> {
        if diff.side == DiffSide::Unstaged
            && diff.status == ChangeKind::Untracked
            && hunk < diff.hunks.len()
        {
            return self.run_on_path(&["add"], &diff.path);
        }
        self.apply_hunk(diff, hunk, DiffSide::Unstaged, &["--cached"])
    }

    fn unstage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError> {
        self.apply_hunk(diff, hunk, DiffSide::Staged, &["--cached", "--reverse"])
    }

    fn discard_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError> {
        if diff.side == DiffSide::Unstaged
            && diff.status == ChangeKind::Untracked
            && hunk < diff.hunks.len()
        {
            return self.discard(&diff.path);
        }
        self.apply_hunk(diff, hunk, DiffSide::Unstaged, &["--reverse"])
    }

    fn switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        if branch.current {
            return Ok(SwitchOutcome::Switched);
        }
        self.run_switch(branch, false)?;
        Ok(SwitchOutcome::Switched)
    }

    fn create_branch(&self, name: &str, start: Option<&str>) -> Result<(), GitError> {
        branch::is_valid_branch_name(name)?;
        let mut args = vec!["switch", "-c", name];
        if let Some(start) = start {
            args.push(start);
        }
        self.run_git(&args, None).map(drop)
    }

    fn stash_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        let stashed = self.stash_for_switch()?;
        if let Err(error) = self.run_switch(branch, false) {
            if stashed {
                let _ = self.run_git(&["stash", "pop", "-q"], None);
            }
            return Err(error);
        }
        Ok(SwitchOutcome::Switched)
    }

    fn migrate_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        let stashed = self.stash_for_switch()?;
        if let Err(error) = self.run_switch(branch, false) {
            if stashed {
                let _ = self.run_git(&["stash", "pop", "-q"], None);
            }
            return Err(error);
        }
        if stashed && let Err(error) = self.run_git(&["stash", "pop", "-q"], None) {
            return if self.has_conflicts()? {
                Ok(SwitchOutcome::MigratedWithConflicts)
            } else {
                Err(error)
            };
        }
        Ok(SwitchOutcome::Switched)
    }

    fn graph(&self, options: &GraphOptions) -> Result<crate::GraphWalker, GitError> {
        crate::GraphWalker::open(&mut self.repo()?, &self.root, options)
    }

    fn merge_file(&self, path: &Path) -> Result<crate::MergeFile, GitError> {
        inside(path)?;
        crate::merge::read(&self.repo()?, &self.root, path)
    }

    fn blame(&self, path: &Path, buffer: Option<&str>) -> Result<crate::Blame, GitError> {
        inside(path)?;
        crate::blame::read(&self.repo()?, path, buffer)
    }

    fn blame_at(&self, path: &Path, at: &CommitId) -> Result<crate::Blame, GitError> {
        inside(path)?;
        crate::blame::read_at(&self.repo()?, path, at)
    }

    fn line_commit(
        &self,
        path: &Path,
        at: &CommitId,
        line: usize,
    ) -> Result<Option<CommitId>, GitError> {
        inside(path)?;
        crate::blame::line_commit(&self.repo()?, path, at, line)
    }

    fn last_change(&self, path: &Path, from: &CommitId) -> Result<Option<CommitId>, GitError> {
        inside(path)?;
        crate::blame::last_change(&self.repo()?, path, from)
    }

    fn head_commit(&self) -> Result<Option<CommitId>, GitError> {
        crate::blame::head_commit(&self.repo()?)
    }

    fn file_log(&self, path: &Path) -> Result<crate::FileLog, GitError> {
        inside(path)?;
        crate::FileLog::new(&self.repo()?, &self.root, path)
    }

    fn file_at(
        &self,
        id: &CommitId,
        path: &Path,
        max_bytes: u64,
    ) -> Result<crate::FileText, GitError> {
        inside(path)?;
        crate::history::file_at(&self.repo()?, id, path, max_bytes)
    }

    fn first_parent(&self, id: &CommitId) -> Result<Option<CommitId>, GitError> {
        crate::blame::first_parent(&self.repo()?, id)
    }

    fn next_change(&self, path: &Path, after: &CommitId) -> Result<Option<CommitId>, GitError> {
        inside(path)?;
        crate::blame::next_change(&self.repo()?, path, after)
    }

    fn commit_diffs(&self, id: &CommitId) -> Result<CommitDiffs, GitError> {
        diff::commit(&self.repo()?, &self.root, id)
    }

    fn checkout_commit(&self, id: &CommitId) -> Result<(), GitError> {
        self.run_git(&["switch", "--detach", id.0.as_str()], None)
            .map(drop)
            .map_err(|error| match error {
                GitError::Command(text) => match branch::parse_would_overwrite(&text) {
                    Some(files) => GitError::WouldOverwrite { files },
                    None => GitError::Command(text),
                },
                other => other,
            })
    }

    fn cherry_pick(&self, id: &CommitId) -> Result<(), GitError> {
        self.pick_or_revert(id, "cherry-pick", "CHERRY_PICK_HEAD", &[])
    }

    fn revert_commit(&self, id: &CommitId) -> Result<(), GitError> {
        self.pick_or_revert(id, "revert", "REVERT_HEAD", &["--no-edit"])
    }

    fn create_tag(&self, id: &CommitId, name: &str, message: Option<&str>) -> Result<(), GitError> {
        branch::is_valid_tag_name(name)?;
        let message = message.map(str::trim).filter(|m| !m.is_empty());
        match message {
            None => self.run_git(&["tag", name, id.0.as_str()], None),
            Some(message) => self.run_git(
                &["tag", "-a", "-F", "-", name, id.0.as_str()],
                Some(message.as_bytes()),
            ),
        }
        .map(drop)
    }

    fn merge_commit(&self, id: &CommitId) -> Result<(), GitError> {
        let oid = git2::Oid::from_str(&id.0).map_err(git_error)?;
        self.merge(oid, &id.0)
    }

    fn reset(&self, id: &CommitId, mode: ResetMode) -> Result<(), GitError> {
        self.run_git(&["reset", "-q", mode.flag(), id.0.as_str()], None)
            .map(drop)
    }

    fn fetch(&self, prune: bool) -> Result<(), GitError> {
        let mut args = vec!["fetch", "--all", "-q"];
        if prune {
            args.push("--prune");
        }
        self.run_git(&args, None).map(drop)
    }

    fn apply_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError> {
        self.check_stash(stash)?;
        self.run_stash_apply(&["stash".into(), "apply".into(), "-q".into(), stash.name()])
    }

    fn pop_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError> {
        self.check_stash(stash)?;
        self.run_stash_apply(&["stash".into(), "pop".into(), "-q".into(), stash.name()])
    }

    fn drop_stash(&self, stash: &StashRef) -> Result<(), GitError> {
        self.check_stash(stash)?;
        self.run_git(
            &["stash".into(), "drop".into(), "-q".into(), stash.name()],
            None,
        )
        .map(drop)
    }

    fn branch_from_stash(&self, stash: &StashRef, name: &str) -> Result<StashApplied, GitError> {
        branch::is_valid_branch_name(name)?;
        self.check_stash(stash)?;
        self.run_stash_apply(&[
            "stash".into(),
            "branch".into(),
            name.to_owned(),
            stash.name(),
        ])
    }

    fn rebase_plan(&self, onto: &CommitId) -> Result<RebasePlan, GitError> {
        let repo = self.repo()?;
        let head = repo
            .head()
            .ok()
            .and_then(|h| h.target())
            .ok_or_else(|| GitError::Command("fatal: HEAD has no commit to rebase".into()))?;
        let onto_oid = git2::Oid::from_str(&onto.0).map_err(git_error)?;
        let onto_commit = repo.find_commit(onto_oid).map_err(git_error)?;

        let mut walk = repo.revwalk().map_err(git_error)?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::REVERSE)
            .map_err(git_error)?;
        walk.push(head).map_err(git_error)?;
        walk.hide(onto_oid).map_err(git_error)?;
        let mut merges_skipped = 0;
        let mut oids = Vec::new();
        for oid in walk {
            let oid = oid.map_err(git_error)?;
            if repo.find_commit(oid).map_err(git_error)?.parent_count() > 1 {
                merges_skipped += 1;
            } else {
                oids.push(oid);
            }
        }

        // Remote branches that already hold a planned commit (research R6):
        // one walk from every remote tip down to `onto`, children before
        // parents, each commit handing the branches that reach it (a bit
        // each) to its parents. A walk per branch took seconds in a
        // repository with hundreds of them.
        let mut published = std::collections::HashSet::new();
        let mut published_on = Vec::new();
        if !oids.is_empty() {
            let planned: std::collections::HashSet<git2::Oid> = oids.iter().copied().collect();
            let mut tips = Vec::new();
            for reference in repo.references_glob("refs/remotes/*").map_err(git_error)? {
                let reference = reference.map_err(git_error)?;
                if matches!(reference.symbolic_target(), Ok(Some(_))) {
                    continue;
                }
                if let (Some(tip), Ok(name)) = (reference.target(), reference.shorthand()) {
                    tips.push((tip, name.to_owned()));
                }
            }
            let words = tips.len().div_ceil(64);
            let mut reach = std::collections::HashMap::<git2::Oid, Vec<u64>>::new();
            let mut walk = repo.revwalk().map_err(git_error)?;
            walk.set_sorting(git2::Sort::TOPOLOGICAL)
                .map_err(git_error)?;
            for (i, (tip, _)) in tips.iter().enumerate() {
                // A remote ref that is not a commit holds nothing planned.
                if walk.push(*tip).is_ok() {
                    reach.entry(*tip).or_insert_with(|| vec![0; words])[i / 64] |= 1 << (i % 64);
                }
            }
            walk.hide(onto_oid).map_err(git_error)?;
            let mut holders = vec![0u64; words];
            for oid in walk {
                let oid = oid.map_err(git_error)?;
                let Some(bits) = reach.remove(&oid) else {
                    continue;
                };
                if planned.contains(&oid) {
                    published.insert(oid);
                    for (all, own) in holders.iter_mut().zip(&bits) {
                        *all |= own;
                    }
                }
                for parent in repo.find_commit(oid).map_err(git_error)?.parent_ids() {
                    let seen = reach.entry(parent).or_insert_with(|| vec![0; words]);
                    for (theirs, own) in seen.iter_mut().zip(&bits) {
                        *theirs |= own;
                    }
                }
            }
            published_on = tips
                .into_iter()
                .enumerate()
                .filter(|(i, _)| holders[i / 64] & (1 << (i % 64)) != 0)
                .map(|(_, (_, name))| name)
                .collect();
        }

        let planned = |commit: &git2::Commit<'_>, published: bool| {
            let id = commit.id().to_string();
            PlannedCommit {
                short_id: id[..7].to_owned(),
                id: CommitId(id),
                summary: commit
                    .summary()
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .to_owned(),
                message: commit.message().unwrap_or_default().trim_end().to_owned(),
                time: commit.author().when().seconds(),
                published,
            }
        };
        let mut commits = Vec::with_capacity(oids.len());
        for oid in &oids {
            let commit = repo.find_commit(*oid).map_err(git_error)?;
            commits.push(planned(&commit, published.contains(oid)));
        }

        let head_name = match status::head(&repo)? {
            Head::Branch { name, .. } => Some(name),
            Head::Detached { .. } => None,
        };
        let (upstream, ahead) = match &head_name {
            Some(name) => match repo
                .find_branch(name, git2::BranchType::Local)
                .ok()
                .and_then(|b| b.upstream().ok())
            {
                Some(up) => {
                    let ahead = up
                        .get()
                        .target()
                        .and_then(|theirs| repo.graph_ahead_behind(head, theirs).ok())
                        .map_or(0, |(ahead, _)| ahead);
                    (up.name().ok().flatten().map(str::to_owned), ahead)
                }
                None => (None, 0),
            },
            None => (None, 0),
        };

        let mut onto_labels = Vec::new();
        for reference in repo.references().map_err(git_error)? {
            let reference = reference.map_err(git_error)?;
            if matches!(reference.symbolic_target(), Ok(Some(_))) {
                continue;
            }
            let is_label = reference.is_branch() || reference.is_remote() || reference.is_tag();
            let at_onto = reference.peel_to_commit().is_ok_and(|c| c.id() == onto_oid);
            if is_label
                && at_onto
                && let Ok(name) = reference.shorthand()
            {
                onto_labels.push(name.to_owned());
            }
        }

        Ok(RebasePlan {
            head: CommitId(head.to_string()),
            head_name,
            onto: planned(&onto_commit, false),
            onto_labels,
            commits,
            merges_skipped,
            upstream,
            ahead,
            published_on,
        })
    }

    fn start_rebase(
        &self,
        plan: &RebasePlan,
        todo: &RebaseTodo,
    ) -> Result<RebaseOutcome, GitError> {
        let repo = self.repo()?;
        if self.rebase_in_progress()? {
            return Err(GitError::Command(
                "fatal: a rebase is already in progress".into(),
            ));
        }
        let head = repo.head().ok().and_then(|h| h.target());
        if head.map(|h| h.to_string()) != Some(plan.head.0.clone()) || !todo.is_permutation_of(plan)
        {
            return Err(GitError::HeadMoved);
        }
        if let Some(problem) = todo.problem(plan) {
            return Err(GitError::Command(problem.text()));
        }
        let dir = self.rebase_work_dir()?;
        let _ = std::fs::remove_dir_all(&dir);
        let io = |e: io::Error| GitError::Command(e.to_string());
        std::fs::create_dir_all(&dir).map_err(io)?;
        let (script, files) = rebase::script(plan, todo, &self.git, &dir);
        for (path, text) in files {
            std::fs::write(path, text).map_err(io)?;
        }
        let todo_path = dir.join("todo");
        std::fs::write(&todo_path, script).map_err(io)?;
        let editor = format!("cp {}", rebase::sh_quote(&todo_path.to_string_lossy()));
        let result = self.run_git_env(
            &["rebase", "-i", "--empty=drop", plan.onto.id.0.as_str()],
            None,
            &[
                ("GIT_SEQUENCE_EDITOR", OsStr::new(&editor)),
                ("GIT_EDITOR", OsStr::new(":")),
            ],
        );
        if result.is_err() && !self.rebase_in_progress()? {
            let _ = std::fs::remove_dir_all(&dir);
        }
        self.rebase_outcome(result, None)
    }

    fn continue_rebase(&self) -> Result<RebaseOutcome, GitError> {
        let repo = self.repo()?;
        let conflicts = repo.index().map_err(git_error)?.has_conflicts();
        let Some(before) = status::rebase_progress(&repo, conflicts) else {
            return Err(GitError::Command("fatal: no rebase in progress".into()));
        };
        let result = self.run_git_env(
            &["rebase", "--continue"],
            None,
            &[("GIT_EDITOR", OsStr::new(":"))],
        );
        self.rebase_outcome(result, Some(before.step))
    }

    fn abort_rebase(&self) -> Result<(), GitError> {
        if !self.rebase_dir()?.exists() {
            return Err(GitError::Command("fatal: no rebase in progress".into()));
        }
        self.run_git(&["rebase", "--abort"], None)?;
        let _ = std::fs::remove_dir_all(self.rebase_work_dir()?);
        Ok(())
    }

    fn force_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        if branch.current {
            return Ok(SwitchOutcome::Switched);
        }
        self.run_switch(branch, true)?;
        Ok(SwitchOutcome::Switched)
    }

    fn default_branch(&self) -> Result<Option<String>, GitError> {
        worktree::default_branch(&self.repo()?)
    }

    fn worktrees(&self) -> Result<Vec<WorktreeInfo>, GitError> {
        worktree::list(&self.repo()?)
    }

    fn add_worktree(&self, path: &Path, branch: &str, base: &str) -> Result<(), GitError> {
        let repo = self.repo()?;
        worktree::check_add(&repo, path, branch, base)?;
        let args = [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-q"),
            OsStr::new("-b"),
            OsStr::new(branch),
            path.as_os_str(),
            OsStr::new(base),
        ];
        if let Err(error) = self.run_git(&args, None) {
            if worktree::branch_exists(&repo, branch) {
                // The directory was absent or empty before: what is there
                // now is git's half-made worktree.
                let remove = [
                    OsStr::new("worktree"),
                    OsStr::new("remove"),
                    OsStr::new("--force"),
                    path.as_os_str(),
                ];
                let _ = self.run_git(&remove, None);
                let _ = self.run_git(&["worktree", "prune"], None);
                let _ = self.run_git(&["branch", "-D", branch], None);
            }
            return Err(error);
        }
        Ok(())
    }

    fn remove_worktree(&self, path: &Path) -> Result<(), GitError> {
        if !worktree::is_clean(path)? {
            return Err(GitError::Command(
                "the worktree has changes; commit or discard them first".into(),
            ));
        }
        let args = [
            OsStr::new("worktree"),
            OsStr::new("remove"),
            path.as_os_str(),
        ];
        self.run_git(&args, None).map(drop)
    }

    fn attach_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        let args = [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-q"),
            path.as_os_str(),
            OsStr::new(branch),
        ];
        self.run_git(&args, None).map(drop)
    }

    fn discard_worktree(&self, path: &Path) -> Result<(), GitError> {
        let args = [
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            path.as_os_str(),
        ];
        self.run_git(&args, None).map(drop)
    }

    fn rename_branch(&self, old: &str, new: &str) -> Result<(), GitError> {
        branch::is_valid_branch_name(new)?;
        self.run_git(&["branch", "-m", "--", old, new], None)
            .map(drop)
    }

    fn delete_branch(&self, name: &str, force: bool) -> Result<(), GitError> {
        let flag = if force { "-D" } else { "-d" };
        match self.run_git(&["branch", flag, "--", name], None) {
            Err(GitError::Command(output)) if !force && output.contains("not fully merged") => {
                Err(GitError::NotFullyMerged(name.to_owned()))
            }
            result => result.map(drop),
        }
    }

    fn delete_remote_branch(&self, name: &str) -> Result<(), GitError> {
        let (remote, branch) = remote_branch(&self.repo()?, name)?;
        let target = format!("refs/heads/{branch}");
        self.run_git(&["push", "--delete", remote_name(&remote)?, &target], None)
            .map(drop)
    }

    fn archive(&self, id: &CommitId, path: &Path) -> Result<(), GitError> {
        let oid = git2::Oid::from_str(&id.0).map_err(git_error)?.to_string();
        let args = [
            OsStr::new("archive"),
            OsStr::new("-o"),
            path.as_os_str(),
            OsStr::new(&oid),
        ];
        self.run_git(&args, None).map(drop)
    }

    fn push_branch(&self, name: &str) -> Result<(), GitError> {
        let repo = self.repo()?;
        let local = repo
            .find_branch(name, git2::BranchType::Local)
            .map_err(git_error)?;
        let source = format!("refs/heads/{name}");
        if local.upstream().is_err() {
            let spec = format!("{source}:{source}");
            return self
                .run_git(&["push", "-u", "origin", spec.as_str()], None)
                .map(drop);
        }
        let config = repo
            .config()
            .and_then(|mut c| c.snapshot())
            .map_err(git_error)?;
        let remote = config
            .get_string(&format!("branch.{name}.remote"))
            .map_err(git_error)?;
        let target = config
            .get_string(&format!("branch.{name}.merge"))
            .map_err(git_error)?;
        let spec = format!("{source}:{target}");
        self.run_git(&["push", remote_name(&remote)?, spec.as_str()], None)
            .map(drop)
    }

    fn merge_branch(&self, name: &str) -> Result<(), GitError> {
        let oid = self
            .repo()?
            .revparse_single(name)
            .and_then(|o| o.peel_to_commit())
            .map_err(git_error)?
            .id();
        self.merge(oid, name)
    }

    fn merge_keeping_conflicts(&self, name: &str) -> Result<bool, GitError> {
        let refuse = |text: &str| Err(GitError::Command(text.to_owned()));
        if self.repo()?.state() != git2::RepositoryState::Clean {
            return refuse("Another merge or rebase is not finished. Finish it first.");
        }
        let changes = self.status()?.changes;
        if changes.iter().any(|c| c.kind != ChangeKind::Untracked) {
            return refuse("Files are changed. Commit or stash them first.");
        }
        match self.run_git(&["merge", "--no-ff", "--no-edit", name], None) {
            Ok(_) => Ok(false),
            Err(_) if self.has_conflicts()? => Ok(true),
            Err(error) => Err(error),
        }
    }

    fn drop_commit(&self, id: &CommitId) -> Result<(), GitError> {
        let refuse = |text: &str| Err(GitError::Command(text.to_owned()));
        if self.rebase_in_progress()? {
            return refuse("fatal: a rebase is already in progress");
        }
        let repo = self.repo()?;
        let oid = git2::Oid::from_str(&id.0).map_err(git_error)?;
        let commit = repo.find_commit(oid).map_err(git_error)?;
        if commit.parent_count() != 1 {
            return refuse("Only a commit with one parent can be dropped.");
        }
        let Some(head) = repo.head().ok().and_then(|h| h.target()) else {
            return refuse("fatal: HEAD has no commit");
        };
        if head != oid && !repo.graph_descendant_of(head, oid).map_err(git_error)? {
            return refuse("The current branch does not contain this commit.");
        }
        let mut walk = repo.revwalk().map_err(git_error)?;
        walk.push(head).map_err(git_error)?;
        walk.hide(oid).map_err(git_error)?;
        for later in walk {
            let later = repo
                .find_commit(later.map_err(git_error)?)
                .map_err(git_error)?;
            if later.parent_count() > 1 {
                return refuse("A merge commit follows this commit on the current branch.");
            }
        }
        let parent = commit.parent_id(0).map_err(git_error)?.to_string();
        let result = self.run_git(&["rebase", "-q", "--onto", parent.as_str(), &id.0], None);
        match result {
            Err(GitError::Command(output)) if self.rebase_in_progress()? => {
                let _ = self.run_git(&["rebase", "--abort"], None);
                Err(GitError::MergeConflict(output))
            }
            result => result.map(drop),
        }
    }

    fn is_merged(&self, branch: &str, into: &str) -> Result<bool, GitError> {
        let repo = self.repo()?;
        let tip = |name: &str| {
            repo.revparse_single(name)
                .and_then(|o| o.peel_to_commit())
                .map(|c| c.id())
                .ok()
        };
        let (Some(ours), Some(theirs)) = (tip(branch), tip(into)) else {
            return Ok(false);
        };
        Ok(ours != theirs && repo.graph_descendant_of(theirs, ours).map_err(git_error)?)
    }

    fn merged_at(&self, branch: &str, into: &str) -> Result<Option<i64>, GitError> {
        if !self.is_merged(branch, into)? {
            return Ok(None);
        }
        let repo = self.repo()?;
        let tip = |name: &str| {
            repo.revparse_single(name)
                .and_then(|o| o.peel_to_commit())
                .map_err(git_error)
        };
        let ours = tip(branch)?.id();
        let mut commit = tip(into)?;
        let mut when = None;
        loop {
            let holds = commit.id() == ours
                || repo
                    .graph_descendant_of(commit.id(), ours)
                    .map_err(git_error)?;
            if !holds || commit.id() == ours {
                break;
            }
            when = Some(commit.time().seconds());
            match commit.parent(0) {
                Ok(parent) => commit = parent,
                Err(_) => break,
            }
        }
        Ok(when)
    }

    fn left_over(&self, tip: &str, merged: &CommitId) -> Result<Option<usize>, GitError> {
        let repo = self.repo()?;
        let merged = git2::Oid::from_str(&merged.0).map_err(git_error)?;
        if repo.find_commit(merged).is_err() {
            return Ok(None);
        }
        let ours = repo
            .find_branch(tip, git2::BranchType::Local)
            .and_then(|b| b.get().peel_to_commit())
            .or_else(|_| repo.find_commit(git2::Oid::from_str(tip)?))
            .map_err(git_error)?;
        let (ahead, _) = repo
            .graph_ahead_behind(ours.id(), merged)
            .map_err(git_error)?;
        Ok(Some(ahead))
    }

    fn identity(&self) -> Result<Identity, GitError> {
        remote::identity(&self.repo()?)
    }

    fn set_identity(&self, field: IdentityField, value: Option<&str>) -> Result<(), GitError> {
        let key = field.key();
        match value {
            Some(value) => self.run_git(&["config", "--local", key, value], None)?,
            None if !self.identity()?.get(field).local => return Ok(()),
            None => self.run_git(&["config", "--local", "--unset-all", key], None)?,
        };
        Ok(())
    }

    fn remotes(&self) -> Result<Vec<RemoteInfo>, GitError> {
        remote::remotes(&self.repo()?)
    }

    fn commit_draft_input(&self, limit: usize) -> Result<crate::CommitDraftSource, GitError> {
        crate::drafts::commit_source(&self.repo()?, &self.root, limit)
    }

    fn pull_request_source(
        &self,
        head: &str,
        base: &str,
        limit: usize,
    ) -> Result<crate::PullRequestSource, GitError> {
        crate::drafts::pull_request_source(&self.repo()?, &self.root, head, base, limit)
    }

    fn remote_default_branch(&self, remote: &str) -> Result<Option<String>, GitError> {
        Ok(crate::refs::default_branch(&self.repo()?, remote).map(|(name, _)| name))
    }

    fn push_to(&self, remote: &str, branch: &str) -> Result<crate::Pushed, GitError> {
        let repo = self.repo()?;
        let ours = repo
            .refname_to_id(&format!("refs/heads/{branch}"))
            .map_err(git_error)?;
        if let Ok(theirs) = repo.refname_to_id(&format!("refs/remotes/{remote}/{branch}"))
            && (theirs == ours || repo.graph_descendant_of(theirs, ours).unwrap_or(false))
        {
            return Ok(crate::Pushed::UpToDate);
        }
        let spec = format!("refs/heads/{branch}:refs/heads/{branch}");
        self.run_git(&["push", "-u", remote_name(remote)?, spec.as_str()], None)?;
        Ok(crate::Pushed::Pushed)
    }

    fn add_remote(&self, remote: &RemoteEdit) -> Result<(), GitError> {
        self.run_git(
            &["remote", "add", "--", &remote.name, &remote.fetch_url],
            None,
        )?;
        if let Some(push) = &remote.push_url {
            self.run_git(
                &["remote", "set-url", "--push", "--", &remote.name, push],
                None,
            )?;
        }
        Ok(())
    }

    fn edit_remote(&self, old: &str, remote: &RemoteEdit) -> Result<(), GitError> {
        let current = self
            .remotes()?
            .into_iter()
            .find(|r| r.name == old)
            .ok_or_else(|| GitError::Command(format!("No such remote '{old}'")))?;
        let name = remote.name.as_str();
        if name != old {
            self.run_git(&["remote", "rename", "--", old, name], None)?;
        }
        if remote.fetch_url != current.fetch_url {
            self.run_git(&["remote", "set-url", "--", name, &remote.fetch_url], None)?;
        }
        match (&remote.push_url, &current.push_url) {
            (Some(push), was) if Some(push) != was.as_ref() => {
                self.run_git(&["remote", "set-url", "--push", "--", name, push], None)?;
            }
            (None, Some(_)) => {
                let key = format!("remote.{name}.pushurl");
                self.run_git(&["config", "--local", "--unset-all", &key], None)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn remove_remote(&self, name: &str) -> Result<(), GitError> {
        self.run_git(&["remote", "remove", "--", name], None)
            .map(drop)
    }

    fn fetch_remote(&self, name: &str) -> Result<(), GitError> {
        let name = remote_name(name)?;
        self.run_git(&["fetch", "--quiet", name], None).map(drop)
    }

    fn prune_remote(&self, name: &str) -> Result<(), GitError> {
        let name = remote_name(name)?;
        self.run_git(&["remote", "prune", name], None).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, GitRepository) {
        let dir = tempfile::tempdir().unwrap();
        git2::Repository::init(dir.path()).unwrap();
        let repo = GitRepository::open(dir.path()).unwrap();
        (dir, repo)
    }

    /// The ids of `git hash-object`.
    #[test]
    fn a_blobs_id_is_gits() {
        assert_eq!(blob_id(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(
            blob_id(b"a\r\nb\r\n"),
            "c30dea8a3641ea99b125d04d599d843712292759"
        );
    }

    #[test]
    fn a_missing_git_is_reported() {
        let (_dir, repo) = repo();
        let repo = repo.with_git("/nonexistent/bin/git");
        std::fs::write(repo.root().join("a.txt"), "a").unwrap();
        assert_eq!(repo.stage(Path::new("a.txt")), Err(GitError::GitMissing));
    }

    #[cfg(unix)]
    #[test]
    fn git_never_prompts() {
        use std::os::unix::fs::PermissionsExt as _;

        let (dir, repo) = repo();
        let script = dir.path().join("fake-git");
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"prompt=$GIT_TERMINAL_PROMPT\" >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = repo.with_git(&script);
        let Err(GitError::Command(output)) = repo.stage(Path::new("a.txt")) else {
            panic!("the script exits 1");
        };
        assert_eq!(output, "prompt=0");
    }

    #[test]
    fn paths_must_stay_inside() {
        assert!(inside(Path::new("src/a.rs")).is_ok());
        assert!(inside(Path::new("../a.rs")).is_err());
        assert!(inside(Path::new("/etc/hosts")).is_err());
        assert!(inside(Path::new("")).is_err());
    }
}
