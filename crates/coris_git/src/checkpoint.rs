//! Checkpoints of a session's working copy (`064` research R3, R4).
//!
//! A checkpoint is a commit on `refs/coris/checkpoints/<session>` whose tree
//! is the working copy as it is: tracked and untracked files, not ignored
//! ones. It is written with `git2` and an in-memory copy of the index, so
//! HEAD, the branch, the index file and the stash are never touched, and
//! nothing from the repository runs: no hook, no filter driver, no
//! `core.fsmonitor`. This is the one place this crate writes with `git2`
//! rather than the `git` CLI, because running the repository's hooks is
//! exactly what a checkpoint must not do.
//!
//! Restoring writes the files that differ between two checkpoint trees
//! straight to the working copy; it never runs `git checkout`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::GitError;
use crate::status::git_error;

/// Where a session's checkpoints hang.
const REF_PREFIX: &str = "refs/coris/checkpoints/";

/// The author and committer of every checkpoint.
const NAME: &str = "Coris";
const EMAIL: &str = "checkpoint@coris.invalid";

/// A saved state of a working copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    /// The commit's id.
    pub id: String,
    /// The commit HEAD pointed at when it was saved; `None` on an unborn
    /// branch.
    pub head: Option<String>,
}

/// How a file differs between two checkpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChangeKind {
    Added,
    Modified,
    Deleted,
}

/// One file that differs between two checkpoints, with its line counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub kind: FileChangeKind,
    pub added: usize,
    pub removed: usize,
}

fn ref_name(session: &str) -> String {
    format!("{REF_PREFIX}{session}")
}

fn open(workdir: &Path) -> Result<git2::Repository, GitError> {
    let repo = git2::Repository::discover(workdir)
        .map_err(|_| GitError::NotARepository(workdir.to_path_buf()))?;
    if repo.is_bare() {
        return Err(GitError::NotARepository(workdir.to_path_buf()));
    }
    Ok(repo)
}

/// Whether `workdir` lies in a repository with a working tree, where
/// checkpoints can be saved.
pub fn available(workdir: &Path) -> bool {
    open(workdir).is_ok()
}

/// The root of the working copy `workdir` lies in: where the paths of its
/// checkpoints start.
pub fn work_root(workdir: &Path) -> Option<PathBuf> {
    open(workdir).ok()?.workdir().map(Path::to_path_buf)
}

/// The branch checked out in `workdir`, if any: a fork's base (`064` R7).
pub fn current_branch(workdir: &Path) -> Option<String> {
    let repo = open(workdir).ok()?;
    let head = repo.head().ok()?;
    head.is_branch()
        .then(|| head.shorthand().ok().map(str::to_owned))
        .flatten()
}

/// The working copy's root: where the paths of a checkpoint's tree start.
fn root(repo: &git2::Repository) -> Result<&Path, GitError> {
    repo.workdir()
        .ok_or_else(|| GitError::NotARepository(repo.path().to_path_buf()))
}

/// The HEAD recorded in a checkpoint's message.
fn recorded_head(commit: &git2::Commit) -> Option<String> {
    let message = commit.message().unwrap_or_default();
    message
        .lines()
        .find_map(|l| l.strip_prefix("Head: "))
        .filter(|h| *h != "none")
        .map(str::to_owned)
}

/// Saves the working copy of `workdir` as a checkpoint of `session`. When
/// nothing changed since the session's newest checkpoint (same files, same
/// HEAD) that one is returned and nothing is written (`064` US1.7).
pub fn save(workdir: &Path, session: &str) -> Result<Checkpoint, GitError> {
    let repo = open(workdir)?;
    // The index as git keeps it, read into memory and never written back:
    // its stat cache spares hashing the files that did not change.
    let index_path = repo.path().join("index");
    let mut index = if index_path.exists() {
        git2::Index::open(&index_path).map_err(git_error)?
    } else {
        git2::Index::new().map_err(git_error)?
    };
    repo.set_index(&mut index).map_err(git_error)?;
    index
        .add_all(
            std::iter::empty::<&str>(),
            git2::IndexAddOption::DEFAULT,
            None,
        )
        .map_err(git_error)?;
    index
        .update_all(std::iter::empty::<&str>(), None)
        .map_err(git_error)?;
    let tree = index.write_tree_to(&repo).map_err(git_error)?;
    let head = repo
        .head()
        .ok()
        .and_then(|h| h.target())
        .and_then(|oid| repo.find_commit(oid).ok());
    let name = ref_name(session);
    let previous = repo
        .find_reference(&name)
        .ok()
        .and_then(|r| r.target())
        .and_then(|oid| repo.find_commit(oid).ok());
    let head_id = head.as_ref().map(|c| c.id().to_string());
    if let Some(previous) = &previous
        && previous.tree_id() == tree
        && recorded_head(previous) == head_id
    {
        return Ok(Checkpoint {
            id: previous.id().to_string(),
            head: head_id,
        });
    }
    let tree = repo.find_tree(tree).map_err(git_error)?;
    let signature = git2::Signature::now(NAME, EMAIL).map_err(git_error)?;
    let message = format!(
        "coris checkpoint\n\nSession: {session}\nHead: {}\n",
        head_id.as_deref().unwrap_or("none")
    );
    // The previous checkpoint first keeps every older one reachable, so
    // `git gc` removes none while the ref exists.
    let parents: Vec<&git2::Commit> = previous.iter().chain(head.iter()).collect();
    let id = repo
        .commit(None, &signature, &signature, &message, &tree, &parents)
        .map_err(git_error)?;
    repo.reference(&name, id, true, "coris checkpoint")
        .map_err(git_error)?;
    Ok(Checkpoint {
        id: id.to_string(),
        head: head_id,
    })
}

/// The checkpoint `id`, when its commit is still in the repository.
pub fn find(workdir: &Path, id: &str) -> Option<Checkpoint> {
    let repo = open(workdir).ok()?;
    let commit = repo.find_commit(git2::Oid::from_str(id).ok()?).ok()?;
    Some(Checkpoint {
        id: commit.id().to_string(),
        head: recorded_head(&commit),
    })
}

fn tree_of<'r>(repo: &'r git2::Repository, id: &str) -> Result<git2::Tree<'r>, GitError> {
    let oid = git2::Oid::from_str(id).map_err(git_error)?;
    repo.find_commit(oid)
        .and_then(|c| c.tree())
        .map_err(git_error)
}

fn head_tree(repo: &git2::Repository) -> Result<Option<git2::Tree<'_>>, GitError> {
    match repo.head() {
        Ok(head) => Ok(Some(head.peel_to_tree().map_err(git_error)?)),
        Err(_) => Ok(None),
    }
}

/// The files that differ from checkpoint `from` to checkpoint `to`, by
/// path, with the lines added and removed going that way.
pub fn changes(workdir: &Path, from: &str, to: &str) -> Result<Vec<FileChange>, GitError> {
    let repo = open(workdir)?;
    let (old, new) = (tree_of(&repo, from)?, tree_of(&repo, to)?);
    let diff = repo
        .diff_tree_to_tree(Some(&old), Some(&new), None)
        .map_err(git_error)?;
    let mut out = Vec::new();
    for (i, delta) in diff.deltas().enumerate() {
        let kind = match delta.status() {
            git2::Delta::Added => FileChangeKind::Added,
            git2::Delta::Deleted => FileChangeKind::Deleted,
            _ => FileChangeKind::Modified,
        };
        let file = if kind == FileChangeKind::Deleted {
            delta.old_file()
        } else {
            delta.new_file()
        };
        let Some(path) = file.path() else { continue };
        let (added, removed) = git2::Patch::from_diff(&diff, i)
            .ok()
            .flatten()
            .and_then(|p| p.line_stats().ok())
            .map(|(_, a, r)| (a, r))
            .unwrap_or_default();
        out.push(FileChange {
            path: path.to_path_buf(),
            kind,
            added,
            removed,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Makes the working copy of `workdir` go from checkpoint `from` to
/// checkpoint `to`: files `to` holds differently are written, files it
/// lacks are removed. With `only`, just those paths (relative to the
/// working copy's root). Ignored files are in neither tree and stay.
pub fn restore(
    workdir: &Path,
    from: &str,
    to: &str,
    only: Option<&[PathBuf]>,
) -> Result<(), GitError> {
    let repo = open(workdir)?;
    let (old, new) = (tree_of(&repo, from)?, tree_of(&repo, to)?);
    apply(&repo, Some(&old), &new, only)
}

/// Writes checkpoint `to` over a working copy that equals its HEAD, such as
/// a worktree just made at the checkpoint's HEAD for a fork (`064` R7).
pub fn restore_onto_head(workdir: &Path, to: &str) -> Result<(), GitError> {
    let repo = open(workdir)?;
    let new = tree_of(&repo, to)?;
    let old = head_tree(&repo)?;
    apply(&repo, old.as_ref(), &new, None)
}

fn apply(
    repo: &git2::Repository,
    old: Option<&git2::Tree>,
    new: &git2::Tree,
    only: Option<&[PathBuf]>,
) -> Result<(), GitError> {
    let root = root(repo)?.to_path_buf();
    let diff = repo
        .diff_tree_to_tree(old, Some(new), None)
        .map_err(git_error)?;
    let wanted = |path: &Path| only.is_none_or(|only| only.iter().any(|p| p == path));
    let mut removals = Vec::new();
    let mut writes = Vec::new();
    for delta in diff.deltas() {
        // A file whose type changed (file ↔ link) is removed, then written.
        if let Some(path) = delta.old_file().path()
            && matches!(
                delta.status(),
                git2::Delta::Deleted | git2::Delta::Typechange
            )
            && wanted(path)
        {
            removals.push(path.to_path_buf());
        }
        if !matches!(delta.status(), git2::Delta::Deleted)
            && let Some(path) = delta.new_file().path()
            && wanted(path)
        {
            writes.push((
                path.to_path_buf(),
                delta.new_file().id(),
                delta.new_file().mode(),
            ));
        }
    }
    for path in &removals {
        let full = inside(&root, path)?;
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&full),
            Ok(_) => fs::remove_file(&full),
            Err(_) => Ok(()),
        }
        .map_err(|e| io_error(&full, e))?;
        prune_empty_parents(&root, &full);
    }
    for (path, id, mode) in writes {
        let full = inside(&root, &path)?;
        let blob = repo.find_blob(id).map_err(git_error)?;
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
        }
        if let Ok(meta) = fs::symlink_metadata(&full)
            && (meta.is_dir() || meta.file_type().is_symlink())
        {
            if meta.is_dir() {
                fs::remove_dir_all(&full)
            } else {
                fs::remove_file(&full)
            }
            .map_err(|e| io_error(&full, e))?;
        }
        match mode {
            git2::FileMode::Link => write_link(&full, blob.content())?,
            git2::FileMode::Commit => {} // a submodule: left as it is
            _ => {
                fs::write(&full, blob.content()).map_err(|e| io_error(&full, e))?;
                set_executable(&full, mode == git2::FileMode::BlobExecutable)?;
            }
        }
    }
    Ok(())
}

/// `root` joined with `path`, refusing a path that would leave the working
/// copy (`..`, an absolute path, or through a symbolic link).
fn inside(root: &Path, path: &Path) -> Result<PathBuf, GitError> {
    let escape = || GitError::Command(format!("{} is outside the working copy", path.display()));
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(escape());
    }
    let full = root.join(path);
    let mut at = root.to_path_buf();
    if let Some(parent) = path.parent() {
        for part in parent.components() {
            at.push(part);
            if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(escape());
            }
        }
    }
    Ok(full)
}

/// Removes the directories left empty above a removed file, up to `root`.
fn prune_empty_parents(root: &Path, file: &Path) {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d == root || fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

fn io_error(path: &Path, error: std::io::Error) -> GitError {
    GitError::Command(format!("{}: {error}", path.display()))
}

#[cfg(unix)]
fn write_link(path: &Path, target: &[u8]) -> Result<(), GitError> {
    use std::os::unix::ffi::OsStrExt as _;
    let target = Path::new(std::ffi::OsStr::from_bytes(target));
    std::os::unix::fs::symlink(target, path).map_err(|e| io_error(path, e))
}

#[cfg(not(unix))]
fn write_link(path: &Path, target: &[u8]) -> Result<(), GitError> {
    // Without symbolic links git writes the target as the file's text.
    fs::write(path, target).map_err(|e| io_error(path, e))
}

#[cfg(unix)]
fn set_executable(path: &Path, executable: bool) -> Result<(), GitError> {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = fs::metadata(path).map_err(|e| io_error(path, e))?;
    let mut perms = meta.permissions();
    let mode = perms.mode();
    let wanted = if executable {
        mode | ((mode & 0o444) >> 2)
    } else {
        mode & !0o111
    };
    if wanted != mode {
        perms.set_mode(wanted);
        fs::set_permissions(path, perms).map_err(|e| io_error(path, e))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn set_executable(_: &Path, _: bool) -> Result<(), GitError> {
    Ok(())
}

/// Deletes the checkpoints of `session` (`064` FR-011). Missing is fine.
pub fn remove(workdir: &Path, session: &str) -> Result<(), GitError> {
    let repo = open(workdir)?;
    match repo.find_reference(&ref_name(session)) {
        Ok(mut reference) => reference.delete().map_err(git_error),
        Err(_) => Ok(()),
    }
}
