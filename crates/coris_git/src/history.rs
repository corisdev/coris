//! The history of one file for the Timeline view (`034`): the commits that
//! changed it, following renames, and its text at a commit. Reads with
//! `git2` only, blobs raw: no `git` process, hook or filter runs.

use std::path::{Path, PathBuf};

use git2::{DiffFindOptions, DiffOptions, Oid, Sort};

use crate::status::git_error;
use crate::{CommitId, GitError};

/// A commit that changed the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub id: CommitId,
    pub short_id: String,
    /// The first line of the message.
    pub summary: String,
    pub author: String,
    /// The author's email is the repository's `user.email`.
    pub you: bool,
    /// Author time, Unix seconds.
    pub time: i64,
    /// The file's path, relative to the root, at this commit: before a
    /// rename it is the old one.
    pub path: PathBuf,
}

/// A file's text at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileText {
    Text(String),
    /// Has a NUL byte or is not UTF-8.
    Binary,
    /// Larger than the limit asked for.
    TooLarge,
    /// The path does not exist at that commit.
    Missing,
}

/// Walks the commits that changed one path, newest first, a page at a time.
/// Holds no repository handle, so a page can be read on any thread.
#[derive(Debug, Clone)]
pub struct FileLog {
    root: PathBuf,
    ids: Vec<Oid>,
    next: usize,
    /// The path followed now; `None` once the commit that created it was
    /// listed.
    path: Option<PathBuf>,
    email: Option<String>,
}

impl FileLog {
    pub(crate) fn new(repo: &git2::Repository, root: &Path, path: &Path) -> Result<Self, GitError> {
        let mut walk = repo.revwalk().map_err(git_error)?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
            .map_err(git_error)?;
        let ids = match walk.push_head() {
            Ok(()) => walk.collect::<Result<Vec<_>, _>>().map_err(git_error)?,
            // An unborn branch has no history.
            Err(_) => Vec::new(),
        };
        let email = repo
            .config()
            .ok()
            .and_then(|c| c.get_string("user.email").ok());
        Ok(Self {
            root: root.to_path_buf(),
            ids,
            next: 0,
            path: Some(path.to_path_buf()),
            email,
        })
    }

    /// The walk is over: every commit seen, or the file's first commit
    /// listed.
    pub fn done(&self) -> bool {
        self.path.is_none() || self.next >= self.ids.len()
    }

    /// Up to `limit` more commits that changed the file. A commit is listed
    /// when the file differs from every parent's, as `git log` simplifies
    /// history: a merge that kept one side's file is left out.
    pub fn next_page(&mut self, limit: usize) -> Result<Vec<FileCommit>, GitError> {
        let mut page = Vec::new();
        if self.done() {
            return Ok(page);
        }
        let repo = git2::Repository::open(&self.root).map_err(git_error)?;
        while page.len() < limit && self.next < self.ids.len() {
            let Some(path) = self.path.clone() else { break };
            let commit = repo.find_commit(self.ids[self.next]).map_err(git_error)?;
            self.next += 1;
            let mine = entry(&commit, &path);
            let parents: Vec<Option<Oid>> = commit.parents().map(|p| entry(&p, &path)).collect();
            let changed = if parents.is_empty() {
                mine.is_some()
            } else {
                parents.iter().all(|p| *p != mine)
            };
            if !changed {
                continue;
            }
            if mine.is_some() && parents.iter().all(Option::is_none) {
                // Created here, or renamed from another path.
                self.path = renamed_from(&repo, &commit, &path)?;
            }
            let author = commit.author();
            let you = match (&self.email, author.email().ok()) {
                (Some(mine), Some(theirs)) => mine.eq_ignore_ascii_case(theirs),
                _ => false,
            };
            let id = commit.id().to_string();
            page.push(FileCommit {
                short_id: id[..7].to_owned(),
                id: CommitId(id),
                summary: String::from_utf8_lossy(commit.summary_bytes().unwrap_or_default())
                    .into_owned(),
                author: String::from_utf8_lossy(author.name_bytes()).into_owned(),
                you,
                time: author.when().seconds(),
                path,
            });
        }
        Ok(page)
    }
}

/// The blob id of `path` in `commit`'s tree.
fn entry(commit: &git2::Commit, path: &Path) -> Option<Oid> {
    commit.tree().ok()?.get_path(path).ok().map(|e| e.id())
}

/// The path `path` had in `commit`'s first parent when the commit renamed
/// it; `None` when the commit created it.
fn renamed_from(
    repo: &git2::Repository,
    commit: &git2::Commit,
    path: &Path,
) -> Result<Option<PathBuf>, GitError> {
    let Ok(parent) = commit.parent(0) else {
        return Ok(None);
    };
    let old = parent.tree().map_err(git_error)?;
    let new = commit.tree().map_err(git_error)?;
    let mut diff = repo
        .diff_tree_to_tree(Some(&old), Some(&new), Some(&mut DiffOptions::new()))
        .map_err(git_error)?;
    diff.find_similar(Some(DiffFindOptions::new().renames(true)))
        .map_err(git_error)?;
    Ok(diff
        .deltas()
        .filter(|d| d.status() == git2::Delta::Renamed && d.new_file().path() == Some(path))
        .find_map(|d| d.old_file().path().map(Path::to_path_buf)))
}

/// The text of `path` in commit `id`.
pub(crate) fn file_at(
    repo: &git2::Repository,
    id: &CommitId,
    path: &Path,
    max_bytes: u64,
) -> Result<FileText, GitError> {
    let oid = Oid::from_str(&id.0).map_err(git_error)?;
    let tree = repo
        .find_commit(oid)
        .and_then(|c| c.tree())
        .map_err(git_error)?;
    let Ok(entry) = tree.get_path(path) else {
        return Ok(FileText::Missing);
    };
    let Ok(blob) = repo.find_blob(entry.id()) else {
        return Ok(FileText::Missing);
    };
    if blob.size() as u64 > max_bytes {
        return Ok(FileText::TooLarge);
    }
    let bytes = blob.content();
    if bytes.contains(&0) {
        return Ok(FileText::Binary);
    }
    Ok(match std::str::from_utf8(bytes) {
        Ok(text) => FileText::Text(text.to_owned()),
        Err(_) => FileText::Binary,
    })
}
