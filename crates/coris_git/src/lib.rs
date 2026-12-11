//! Git: working tree status, diffs, commits, branches and the commit graph.
//!
//! Reads go through `git2`; network operations (fetch, pull, push) shell out
//! to the `git` CLI so the user's credential helper and SSH agent apply.
//! The graph layout (assigning each commit a lane) is pure and unit tested.
//!
//! Status and commit arrive with milestone M4, the graph with M5.

use std::path::PathBuf;

/// A full commit hash in hex.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// One changed file in the source control panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Path relative to the repository root.
    pub path: PathBuf,
    pub kind: ChangeKind,
    pub staged: bool,
}

/// One row of the commit graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub commit: CommitId,
    pub parents: Vec<CommitId>,
    /// Column the commit's node is drawn in, starting at 0.
    pub lane: usize,
    pub summary: String,
}

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("not a git repository: {0}")]
    NotARepository(PathBuf),
    #[error("git: {0}")]
    Command(String),
}

/// One repository in the workspace.
pub trait Repository {
    fn status(&self) -> Result<Vec<FileChange>, GitError>;
    fn stage(&mut self, path: &std::path::Path) -> Result<(), GitError>;
    fn unstage(&mut self, path: &std::path::Path) -> Result<(), GitError>;
    fn commit(&mut self, message: &str) -> Result<CommitId, GitError>;
    /// Returns up to `limit` graph rows after skipping `skip`, newest first.
    fn graph(&self, skip: usize, limit: usize) -> Result<Vec<GraphRow>, GitError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_is_object_safe() {
        fn _takes(_: &dyn Repository) {}
    }
}
