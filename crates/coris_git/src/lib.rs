//! Git: working tree status, diffs, commits, branches and the commit graph.
//!
//! Reads (status, head, refs) go through `git2`. Every write (stage, unstage,
//! discard, commit) and the network (pull, push) run the `git` CLI, so hooks,
//! filters, signing, the credential helper and the SSH agent behave as in a
//! terminal. The rules the panel draws from (grouping, the Commit button,
//! rows) and the graph layout are pure and unit tested.
//!
//! No `git2` type appears in this crate's public API (constitution V).

mod refs;
mod repo;
mod rules;
mod status;

use std::path::{Path, PathBuf};

pub use repo::GitRepository;
pub use rules::{commit_action, group, rows, status_letter};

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
///
/// A file staged and then modified again is two entries: one with
/// `staged: true` for the index side, one with `staged: false` for the
/// working tree side.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileChange {
    /// Path relative to the repository root.
    pub path: PathBuf,
    pub kind: ChangeKind,
    /// Index side when true, working tree side when false. Always `false`
    /// for [`ChangeKind::Conflicted`].
    pub staged: bool,
}

impl FileChange {
    pub fn new(path: impl Into<PathBuf>, kind: ChangeKind, staged: bool) -> Self {
        Self {
            path: path.into(),
            kind,
            staged,
        }
    }
}

/// What HEAD points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// On a branch, possibly unborn (no commit yet).
    Branch {
        name: String,
        /// The upstream branch, such as `origin/main`.
        upstream: Option<String>,
    },
    /// Not on a branch; the commit's id in 7 characters.
    Detached { short_id: String },
}

impl Head {
    /// Whether Sync can run: on a branch that has an upstream.
    pub fn can_sync(&self) -> bool {
        matches!(
            self,
            Head::Branch {
                upstream: Some(_),
                ..
            }
        )
    }

    /// The branch name, or the short id when detached.
    pub fn label(&self) -> &str {
        match self {
            Head::Branch { name, .. } => name,
            Head::Detached { short_id } => short_id,
        }
    }
}

/// A repository's head and changes, as the panel shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    pub head: Head,
    pub changes: Vec<FileChange>,
}

impl RepoStatus {
    /// True when there is any change, staged or not (the header's `*`).
    pub fn dirty(&self) -> bool {
        !self.changes.is_empty()
    }
}

/// The group a change is listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// "Merge Changes": conflicted files.
    Merge,
    /// "Staged Changes".
    Staged,
    /// "Changes".
    Unstaged,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Merge => "Merge Changes",
            Group::Staged => "Staged Changes",
            Group::Unstaged => "Changes",
        }
    }
}

/// How changes are laid out: one flat list, or grouped by directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangeView {
    List,
    #[default]
    Tree,
}

/// What the Commit button does for a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAction {
    /// A conflict remains: "Resolve conflicts first", disabled.
    ResolveConflictsFirst,
    /// Nothing staged: "Commit", disabled.
    NothingStaged,
    /// "Commit n staged", enabled.
    Commit { staged: usize },
}

impl CommitAction {
    pub fn label(self) -> String {
        match self {
            CommitAction::ResolveConflictsFirst => "Resolve conflicts first".into(),
            CommitAction::NothingStaged => "Commit".into(),
            CommitAction::Commit { staged } => format!("Commit {staged} staged"),
        }
    }

    pub fn enabled(self) -> bool {
        matches!(self, CommitAction::Commit { .. })
    }
}

/// One row of a repository block's change list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    GroupHeader {
        group: Group,
        count: usize,
    },
    /// A directory in tree view, its parts joined with " / ".
    Dir {
        label: String,
        depth: u8,
    },
    File {
        change: FileChange,
        group: Group,
        /// A level, not a size: the view turns it into an inset.
        depth: u8,
        /// The directory, shown after the name in list view.
        hint: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    Branch,
    Remote,
    Stash,
    Tag,
}

impl RefKind {
    pub const ALL: [RefKind; 4] = [
        RefKind::Branch,
        RefKind::Remote,
        RefKind::Stash,
        RefKind::Tag,
    ];
}

/// What [`Repository::stash`] puts away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StashScope {
    /// Staged, unstaged and untracked changes (Stash All Changes).
    All,
    /// The staged changes only; the rest stays in the working tree (Stash Staged).
    Staged,
}

/// A branch, remote, stash or tag of one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefEntry {
    pub kind: RefKind,
    /// Branch name, remote name, `stash@{n}` or tag name.
    pub name: String,
    /// The checked-out branch.
    pub current: bool,
    pub detail: RefDetail,
}

/// What the ref list shows after a name. Fields that do not apply to a kind
/// stay empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefDetail {
    /// Branches: the upstream, such as `origin/main`.
    pub upstream: Option<String>,
    /// Branches: commits ahead of and behind the upstream.
    pub ahead: usize,
    pub behind: usize,
    /// Branches: the tip is in the default branch's history.
    pub merged: bool,
    /// Remotes: host and path, without scheme, userinfo or `.git`.
    pub url: Option<String>,
    /// Stashes: the stash message.
    pub message: Option<String>,
    /// Seconds since the Unix epoch of the tip, stash or tagged commit.
    pub time: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    #[error("not a git repository: {0}")]
    NotARepository(PathBuf),
    /// A `git` command that failed: its stderr and stdout, trimmed, so a
    /// hook's message is kept.
    #[error("{0}")]
    Command(String),
    #[error("the git executable was not found on PATH")]
    GitMissing,
    /// A read through `git2` failed.
    #[error("git: {0}")]
    Git(String),
    /// Pull stopped on conflicts; Sync did not push.
    #[error("the pull stopped on conflicts; nothing was pushed")]
    Conflict,
    #[error("nothing to commit: the index equals HEAD")]
    NothingToCommit,
}

/// One repository in the workspace, as the git panel uses it.
///
/// Methods take `&self`: implementations hold no open handle, so a block can
/// share one `Arc<dyn Repository>` across background tasks.
pub trait Repository: Send + Sync {
    fn status(&self) -> Result<RepoStatus, GitError>;
    fn stage(&self, path: &Path) -> Result<(), GitError>;
    fn unstage(&self, path: &Path) -> Result<(), GitError>;
    /// Stages every unstaged and untracked change; conflicted files are left alone.
    fn stage_all(&self) -> Result<(), GitError>;
    /// Discards the unstaged side of `path`: a tracked file goes back to its
    /// index version, an untracked file is deleted. Staged changes are kept.
    fn discard(&self, path: &Path) -> Result<(), GitError>;
    /// Unstages every staged change (Unstage All Changes).
    fn unstage_all(&self) -> Result<(), GitError> {
        for change in self.status()?.changes {
            if group(&change) == Group::Staged {
                self.unstage(&change.path)?;
            }
        }
        Ok(())
    }
    /// Discards every change of the Changes group (Discard All Changes):
    /// what [`Repository::discard`] does, for each of them.
    fn discard_all(&self) -> Result<(), GitError> {
        for change in self.status()?.changes {
            if group(&change) == Group::Unstaged {
                self.discard(&change.path)?;
            }
        }
        Ok(())
    }
    /// Puts changes away in a new stash entry.
    fn stash(&self, scope: StashScope) -> Result<(), GitError>;
    /// Commits the index. `Err(NothingToCommit)` when the index equals HEAD.
    fn commit(&self, message: &str) -> Result<CommitId, GitError>;
    fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError>;
    /// Pull (always merging, never rebasing), then push the current branch to
    /// its upstream. `Err(Conflict)` without pushing when the pull leaves
    /// conflicts.
    fn sync(&self) -> Result<(), GitError>;
}

/// One row of the commit graph (`005-git-graph`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub commit: CommitId,
    pub parents: Vec<CommitId>,
    /// Column the commit's node is drawn in, starting at 0.
    pub lane: usize,
    pub summary: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_is_object_safe() {
        fn _takes(_: &dyn Repository) {}
    }

    #[test]
    fn sync_needs_a_branch_with_an_upstream() {
        let upstream = Head::Branch {
            name: "main".into(),
            upstream: Some("origin/main".into()),
        };
        let local = Head::Branch {
            name: "topic".into(),
            upstream: None,
        };
        let detached = Head::Detached {
            short_id: "abc1234".into(),
        };
        assert!(upstream.can_sync());
        assert!(!local.can_sync());
        assert!(!detached.can_sync());
        assert_eq!(detached.label(), "abc1234");
    }

    #[test]
    fn commit_action_labels() {
        assert_eq!(
            CommitAction::Commit { staged: 2 }.label(),
            "Commit 2 staged"
        );
        assert_eq!(CommitAction::NothingStaged.label(), "Commit");
        assert!(!CommitAction::ResolveConflictsFirst.enabled());
    }
}
