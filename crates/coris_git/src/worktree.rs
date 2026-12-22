//! Worktrees for agent sessions (027 research R11): the reads through
//! `git2`, the checks made before a write. The writes themselves run the
//! `git` CLI in `repo.rs`.

use std::path::{Path, PathBuf};

use git2::BranchType;

use crate::status::git_error;
use crate::{CommitId, GitError, WorktreeInfo};

/// The branch new work starts from: what `origin/HEAD` points at, else
/// `main` or `master` when it exists, else the current branch.
pub(crate) fn default_branch(repo: &git2::Repository) -> Result<Option<String>, GitError> {
    if let Ok(reference) = repo.find_reference("refs/remotes/origin/HEAD")
        && let Ok(Some(target)) = reference.symbolic_target()
        && let Some(name) = target.strip_prefix("refs/remotes/origin/")
    {
        return Ok(Some(name.to_owned()));
    }
    for name in ["main", "master"] {
        if repo.find_branch(name, BranchType::Local).is_ok() {
            return Ok(Some(name.to_owned()));
        }
    }
    let head = repo.head().ok();
    Ok(head
        .filter(|h| h.is_branch())
        .and_then(|h| h.shorthand().ok().map(str::to_owned)))
}

/// The main working tree first, then every linked worktree by name.
pub(crate) fn list(repo: &git2::Repository) -> Result<Vec<WorktreeInfo>, GitError> {
    let mut out = Vec::new();
    if let Some(workdir) = repo.workdir() {
        // A linked worktree's repository names its own directory; the main
        // one is the parent of the common git directory.
        let main = repo
            .commondir()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| workdir.to_path_buf());
        if let Ok(main_repo) = git2::Repository::open(&main) {
            out.push(info(&main_repo, main, false));
        }
    }
    // git keeps them in directory order, which differs between machines.
    let names = repo.worktrees().map_err(git_error)?;
    let mut names: Vec<&str> = names.iter().flatten().flatten().collect();
    names.sort_unstable();
    for name in names {
        let Ok(worktree) = repo.find_worktree(name) else {
            continue;
        };
        let locked = !matches!(worktree.is_locked(), Ok(git2::WorktreeLockStatus::Unlocked));
        let path = worktree.path().to_path_buf();
        match git2::Repository::open(&path) {
            Ok(linked) => out.push(info(&linked, path, locked)),
            Err(_) => out.push(WorktreeInfo {
                path,
                branch: None,
                head: CommitId(String::new()),
                locked,
            }),
        }
    }
    Ok(out)
}

fn info(repo: &git2::Repository, path: PathBuf, locked: bool) -> WorktreeInfo {
    let head = repo.head().ok();
    WorktreeInfo {
        path,
        branch: head
            .as_ref()
            .filter(|h| h.is_branch())
            .and_then(|h| h.shorthand().ok().map(str::to_owned)),
        head: CommitId(
            head.and_then(|h| h.target())
                .map(|oid| oid.to_string())
                .unwrap_or_default(),
        ),
        locked,
    }
}

/// What `add_worktree` checks before running git: the name is valid and
/// free, the directory is absent or empty, and the base resolves.
pub(crate) fn check_add(
    repo: &git2::Repository,
    path: &Path,
    branch: &str,
    base: &str,
) -> Result<(), GitError> {
    crate::branch::is_valid_branch_name(branch)?;
    if branch_exists(repo, branch) {
        return Err(GitError::InvalidBranchName(format!(
            "A branch named \u{201c}{branch}\u{201d} already exists"
        )));
    }
    if path.exists() && std::fs::read_dir(path).map_or(true, |mut d| d.next().is_some()) {
        return Err(GitError::Command(format!(
            "{} already exists and is not empty",
            path.display()
        )));
    }
    repo.revparse_single(base)
        .map_err(|_| GitError::Command(format!("the base \u{201c}{base}\u{201d} was not found")))?;
    Ok(())
}

pub(crate) fn branch_exists(repo: &git2::Repository, branch: &str) -> bool {
    repo.find_branch(branch, BranchType::Local).is_ok()
}

/// Whether the worktree at `path` has no change, untracked files included.
pub(crate) fn is_clean(path: &Path) -> Result<bool, GitError> {
    Ok(changed_files(path)? == 0)
}

/// How many files of the worktree at `path` have changes, untracked files
/// included: what removing it would lose (`065` US3.4).
pub fn changed_files(path: &Path) -> Result<usize, GitError> {
    let repo = git2::Repository::open(path).map_err(git_error)?;
    let mut options = git2::StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    Ok(repo.statuses(Some(&mut options)).map_err(git_error)?.len())
}
