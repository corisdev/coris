//! Git: working tree status, diffs, commits, branches and the commit graph.
//!
//! Reads (status, head, refs) go through `git2`. Every write (stage, unstage,
//! discard, commit) and the network (pull, push) run the `git` CLI, so hooks,
//! filters, signing, the credential helper and the SSH agent behave as in a
//! terminal. The rules the panel draws from (grouping, the Commit button,
//! rows) and the graph layout are pure and unit tested.
//!
//! No `git2` type appears in this crate's public API (constitution V).

mod branch;
mod diff;
mod graph;
mod lanes;
mod refs;
mod repo;
mod rules;
mod status;
mod tree;

use std::ops::Range;
use std::path::{Path, PathBuf};

pub use branch::is_valid_branch_name;
pub use diff::hunk_patch;
pub use graph::GraphWalker;
pub use lanes::{LaneRow, LaneState};
pub use repo::GitRepository;
pub use rules::{commit_action, group, rows, status_letter};
pub use tree::{TreeEntry, layout as tree_layout};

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
        /// The directory's full path, `/`-separated: its name when folded.
        path: String,
        /// How many directories it sits in.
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

/// Which two versions of a file a diff compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffSide {
    /// The index against the working tree (the Changes group).
    Unstaged,
    /// HEAD against the index (the Staged Changes group).
    Staged,
    /// A commit against its first parent (the empty tree for a root commit).
    Commit,
}

impl DiffSide {
    /// The side of a panel group; Merge Changes has no diff.
    pub fn from_group(group: Group) -> Option<DiffSide> {
        match group {
            Group::Unstaged => Some(DiffSide::Unstaged),
            Group::Staged => Some(DiffSide::Staged),
            Group::Merge => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    /// Without the trailing newline.
    pub text: String,
    /// The line has no newline at the end of the file.
    pub no_newline: bool,
    /// Byte range of the line in [`FileDiff::old_text`].
    pub old_range: Option<Range<usize>>,
    /// Byte range of the line in [`FileDiff::new_text`].
    pub new_range: Option<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub index: usize,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    /// The full `@@ ... @@` line, with the section text git adds.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// One file's diff on one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: PathBuf,
    pub old_path: Option<PathBuf>,
    pub side: DiffSide,
    pub status: ChangeKind,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub added: usize,
    pub removed: usize,
    pub new_file: bool,
    pub deleted_file: bool,
    pub old_mode: u32,
    pub new_mode: u32,
}

/// A branch the picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchChoice {
    /// `main`, or `origin/feature` for a remote branch.
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub upstream: Option<String>,
    /// Seconds since the epoch of the last commit.
    pub time: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchOutcome {
    Switched,
    /// Migrate Changes applied the stash with conflicts; the stash is kept.
    MigratedWithConflicts,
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
    /// A switch refused because these local or untracked files would be
    /// overwritten.
    #[error("local changes would be overwritten: {}", .files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", "))]
    WouldOverwrite { files: Vec<PathBuf> },
    #[error("{0}")]
    InvalidBranchName(String),
    /// The implementation does not offer this call (test doubles).
    #[error("not supported by this repository")]
    Unsupported,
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
    /// One file's diff on one side.
    fn diff(&self, path: &Path, side: DiffSide) -> Result<FileDiff, GitError>;
    fn branch_choices(&self) -> Result<Vec<BranchChoice>, GitError>;
    /// Stages one hunk of an `Unstaged` diff.
    fn stage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>;
    /// Unstages one hunk of a `Staged` diff.
    fn unstage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>;
    /// Discards one hunk of an `Unstaged` diff from the working tree.
    fn discard_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>;
    fn switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
    fn create_branch(&self, name: &str, start: Option<&str>) -> Result<(), GitError>;
    fn stash_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
    fn migrate_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
    fn force_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
    /// The history for the graph: every branch and tag, or only `filter`.
    fn graph(&self, filter: Option<&str>, remotes: bool) -> Result<GraphWalker, GitError>;
    /// What a commit changed against its first parent.
    fn commit_diffs(&self, id: &CommitId) -> Result<CommitDiffs, GitError>;
    /// Detaches HEAD at the commit.
    fn checkout_commit(&self, id: &CommitId) -> Result<(), GitError>;
    /// Applies the commit on top of HEAD. A conflict is aborted and reported.
    fn cherry_pick(&self, id: &CommitId) -> Result<(), GitError>;
    /// Commits the inverse of the commit. A conflict is aborted and reported.
    fn revert_commit(&self, id: &CommitId) -> Result<(), GitError>;
}

/// Whether a commit is the user's own, by the repository's `user.email`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorKind {
    You,
    Other,
}

/// One commit of the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub id: CommitId,
    /// The first 7 characters of the id.
    pub short_id: String,
    /// First parent first.
    pub parents: Vec<CommitId>,
    /// First line of the message.
    pub summary: String,
    pub author: String,
    pub author_email: String,
    pub author_kind: AuthorKind,
    pub committer: String,
    pub committer_email: String,
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    /// The author's offset from UTC, in minutes.
    pub offset_minutes: i32,
    /// The message after its first line, without the blank line between.
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefLabelKind {
    Head,
    Branch,
    Remote,
    Tag,
}

/// A name on a commit: `HEAD`, `main`, `origin/main` or `v1.4.0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLabel {
    pub name: String,
    pub kind: RefLabelKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    /// A vertical line in lane `from` over the whole row.
    Through,
    /// From the top of lane `from` to the dot in lane `to`.
    Join,
    /// From the dot in lane `from` to the bottom of lane `to`.
    Leave,
}

/// One piece of the graph cell of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneSegment {
    pub from: usize,
    pub to: usize,
    pub kind: SegmentKind,
    /// Color index, 0 to 3.
    pub color: u8,
}

/// One row of the commit graph (`005-git-graph`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub commit: CommitInfo,
    pub refs: Vec<RefLabel>,
    /// Column the commit's dot is drawn in, starting at 0.
    pub lane: usize,
    pub color: u8,
    pub segments: Vec<LaneSegment>,
}

/// The changes of one commit against its first parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDiffs {
    /// At most [`COMMIT_DIFF_FILES`], in path order.
    pub files: Vec<FileDiff>,
    pub total_files: usize,
}

/// The most files of a commit that [`Repository::commit_diffs`] reads.
pub const COMMIT_DIFF_FILES: usize = 300;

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
