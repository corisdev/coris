//! Reading a repository's head and changes with `git2`.

use std::path::{Path, PathBuf};

use git2::{BranchType, ErrorCode, Status, StatusOptions};

use crate::{ChangeKind, CommitId, FileChange, GitError, Head, RebaseProgress, RepoStatus, rebase};

pub(crate) fn git_error(error: git2::Error) -> GitError {
    GitError::Git(error.message().to_owned())
}

pub(crate) fn read(repo: &git2::Repository) -> Result<RepoStatus, GitError> {
    let changes = changes(repo)?;
    let conflicts = changes.iter().any(|c| c.kind == ChangeKind::Conflicted);
    Ok(RepoStatus {
        head: head(repo)?,
        rebase: rebase_progress(repo, conflicts),
        changes,
    })
}

/// The rebase in progress, read from `<gitdir>/rebase-merge` (`025`).
pub(crate) fn rebase_progress(repo: &git2::Repository, conflicts: bool) -> Option<RebaseProgress> {
    rebase::read_progress(&repo.path().join("rebase-merge"), conflicts, |id| {
        let commit = repo.revparse_single(id).ok()?.peel_to_commit().ok()?;
        Some((
            CommitId(commit.id().to_string()),
            commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or_default()
                .to_owned(),
        ))
    })
}

/// The checked-out branch, possibly unborn, or the detached commit.
pub(crate) fn head(repo: &git2::Repository) -> Result<Head, GitError> {
    if repo.head_detached().map_err(git_error)? {
        let id = repo
            .head()
            .ok()
            .and_then(|head| head.target())
            .map(|oid| oid.to_string()[..7].to_owned())
            .unwrap_or_default();
        return Ok(Head::Detached { short_id: id });
    }
    let name = match repo.head() {
        Ok(head) => head.shorthand().unwrap_or_default().to_owned(),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
            let head = repo.find_reference("HEAD").map_err(git_error)?;
            let target = head.symbolic_target().ok().flatten().unwrap_or_default();
            target
                .strip_prefix("refs/heads/")
                .unwrap_or(target)
                .to_owned()
        }
        Err(e) => return Err(git_error(e)),
    };
    let upstream = repo
        .find_branch(&name, BranchType::Local)
        .ok()
        .and_then(|branch| branch.upstream().ok())
        .and_then(|upstream| upstream.name().ok().flatten().map(str::to_owned));
    Ok(Head::Branch { name, upstream })
}

/// One entry per side: a file staged and modified again is two entries.
fn changes(repo: &git2::Repository) -> Result<Vec<FileChange>, GitError> {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .renames_head_to_index(true);
    let statuses = repo.statuses(Some(&mut options)).map_err(git_error)?;
    let mut out = Vec::new();
    for entry in statuses.iter() {
        let status = entry.status();
        let fallback = entry.path().ok().map(PathBuf::from);
        if status.is_conflicted() {
            if let Some(path) = fallback {
                out.push(FileChange::new(path, ChangeKind::Conflicted, false));
            }
            continue;
        }
        let index_path = entry
            .head_to_index()
            .and_then(|d| d.new_file().path().map(Path::to_path_buf))
            .or_else(|| fallback.clone());
        let work_path = entry
            .index_to_workdir()
            .and_then(|d| d.new_file().path().map(Path::to_path_buf))
            .or(fallback);
        if let (Some(kind), Some(path)) = (index_kind(status), index_path) {
            out.push(FileChange::new(path, kind, true));
        }
        if let (Some(kind), Some(path)) = (work_kind(status), work_path) {
            out.push(FileChange::new(path, kind, false));
        }
    }
    Ok(out)
}

/// Which of `paths` (relative to the root) are tracked, or are a folder
/// holding a tracked file.
pub(crate) fn tracked(repo: &git2::Repository, paths: &[&Path]) -> Result<Vec<bool>, GitError> {
    let index = repo.index().map_err(git_error)?;
    // Entries are sorted, so a file itself is the first with its prefix.
    let tracked = |path: &Path| {
        let own = index.find_prefix(path).ok().and_then(|ix| index.get(ix));
        own.is_some_and(|entry| Some(entry.path.as_slice()) == path.to_str().map(str::as_bytes))
            || index.find_prefix(path.join("")).is_ok()
    };
    Ok(paths.iter().map(|path| tracked(path)).collect())
}

fn index_kind(status: Status) -> Option<ChangeKind> {
    if status.is_index_new() {
        Some(ChangeKind::Added)
    } else if status.is_index_renamed() {
        Some(ChangeKind::Renamed)
    } else if status.is_index_deleted() {
        Some(ChangeKind::Deleted)
    } else if status.is_index_modified() || status.is_index_typechange() {
        Some(ChangeKind::Modified)
    } else {
        None
    }
}

fn work_kind(status: Status) -> Option<ChangeKind> {
    if status.is_wt_new() {
        Some(ChangeKind::Untracked)
    } else if status.is_wt_renamed() {
        Some(ChangeKind::Renamed)
    } else if status.is_wt_deleted() {
        Some(ChangeKind::Deleted)
    } else if status.is_wt_modified() || status.is_wt_typechange() {
        Some(ChangeKind::Modified)
    } else {
        None
    }
}
