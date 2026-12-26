//! Git: working tree status, diffs, commits, branches and the commit graph.
//!
//! Reads (status, head, refs) go through `git2`. Every write (stage, unstage,
//! discard, commit) and the network (pull, push) run the `git` CLI, so hooks,
//! filters, signing, the credential helper and the SSH agent behave as in a
//! terminal. The rules the panel draws from (grouping, the Commit button,
//! rows) and the graph layout are pure and unit tested.
//!
//! No `git2` type appears in this crate's public API (constitution V).

mod blame;
mod branch;
pub mod checkpoint;
mod clone;
mod diff;
mod drafts;
pub mod github;
mod graph;
mod history;
mod lanes;
mod merge;
mod rebase;
mod refs;
mod remote;
mod repo;
mod rules;
mod status;
mod tree;
mod worktree;
pub use worktree::changed_files;

use std::ops::Range;
use std::path::{Path, PathBuf};

pub use blame::{Blame, BlameCommit, age_ago, compact_age};
pub use branch::{is_valid_branch_name, is_valid_tag_name};
pub use clone::{clone_repository, repo_name_from_url};
pub use diff::{
    RowChange, changed_rows, diff_texts, hunk_patch, line_now, next_change, patch_text,
    shift_changes,
};
pub use drafts::{CommitDraftSource, PullRequestSource};
pub use graph::GraphWalker;
pub use history::{FileCommit, FileLog, FileText};
pub use lanes::{LaneRow, LaneState, STASH_COLOR};
pub use merge::{
    Chunk, ChunkKind, Conflict, ConflictKind, Decision, Layout as MergeLayout, MergeDoc, MergeFile,
    MergeOperation, Padding, Pane, Side, Unit, chunks as merge_chunks,
};
pub use rebase::{
    Group as RebaseGroup, PlannedCommit, RebaseAction, RebaseOutcome, RebasePlan, RebaseProgress,
    RebaseTodo, StopReason, StoppedCommit, TodoEntry, TodoProblem,
};
pub use remote::{
    CompareRequest, CompareUrl, Forge, compare_url, mask_url, remote_file_url, web_repository,
};
pub use repo::{GitRepository, blob_id};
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
    /// A rebase in progress (`025`): how far it got and why it stopped.
    pub rebase: Option<RebaseProgress>,
}

impl RepoStatus {
    /// True when there is any change, staged or not (the header's `*`).
    pub fn dirty(&self) -> bool {
        !self.changes.is_empty()
    }

    /// The change of the file at `rel`, relative to the repository root,
    /// as the Changes tab and the Explorer letter show it: the first of its
    /// rows in status order (`012` US3). `None` for an unchanged file.
    pub fn kind_of(&self, rel: &Path) -> Option<ChangeKind> {
        self.changes.iter().find(|c| c.path == rel).map(|c| c.kind)
    }

    /// How many files `git reset --hard` would lose: distinct paths with a
    /// staged, unstaged or conflicted change. Untracked files survive a hard
    /// reset and are not counted.
    pub fn discarded_by_hard_reset(&self) -> usize {
        let mut paths: Vec<&Path> = self
            .changes
            .iter()
            .filter(|c| c.kind != ChangeKind::Untracked)
            .map(|c| c.path.as_path())
            .collect();
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }
}

/// What `git reset` keeps (`023-graph-git-operations`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResetMode {
    /// Moves HEAD; keeps the index and the working tree.
    Soft,
    /// Moves HEAD and resets the index; keeps the working tree.
    #[default]
    Mixed,
    /// Moves HEAD and resets the index and the tracked files.
    Hard,
}

impl ResetMode {
    /// The option `git reset` takes.
    pub fn flag(self) -> &'static str {
        match self {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        }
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

/// What the Commit button does for a status. With no change at all it
/// publishes or syncs the branch instead, as VS Code's action button does
/// (`039`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAction {
    /// A conflict remains: "Resolve conflicts first", disabled.
    ResolveConflictsFirst,
    /// Nothing staged: "Commit", disabled.
    NothingStaged,
    /// "Commit n staged", enabled.
    Commit { staged: usize },
    /// A clean branch with no upstream: "Publish Branch".
    Publish,
    /// A clean branch behind or ahead of its upstream: "Sync Changes 1↓ 2↑".
    Sync { behind: usize, ahead: usize },
}

impl CommitAction {
    pub fn label(self) -> String {
        match self {
            CommitAction::ResolveConflictsFirst => "Resolve conflicts first".into(),
            CommitAction::NothingStaged => "Commit".into(),
            CommitAction::Commit { staged } => format!("Commit {staged} staged"),
            CommitAction::Publish => "Publish Branch".into(),
            CommitAction::Sync { behind, ahead } => {
                let mut label = "Sync Changes".to_owned();
                if behind > 0 {
                    label.push_str(&format!(" {behind}\u{2193}"));
                }
                if ahead > 0 {
                    label.push_str(&format!(" {ahead}\u{2191}"));
                }
                label
            }
        }
    }

    pub fn enabled(self) -> bool {
        !matches!(
            self,
            CommitAction::ResolveConflictsFirst | CommitAction::NothingStaged
        )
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
    /// Stashes: git's stash message. Tags: the annotation's first line, else
    /// the tagged commit's summary.
    pub message: Option<String>,
    /// Stashes: the stash commit. Tags: the commit the tag peels to.
    pub commit: Option<CommitId>,
    /// Stashes: the commit the stash was made on (its first parent).
    pub base: Option<CommitId>,
    /// Stashes: the stash holds untracked files (a third parent).
    pub untracked: bool,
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
    /// An agent's edit, proposed or under review: two texts, not git objects.
    Proposed,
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

/// Unchanged lines the hunks leave out, which a diff view folds into one
/// "N hidden lines" row (see [`FileDiff::gaps`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// The hunk the lines come before; the number of hunks for the lines
    /// after the last one.
    pub before: usize,
    /// Context lines, with both line numbers and their byte ranges.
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
    /// A clone into a folder that already has files; nothing ran.
    #[error("{} already exists and is not empty", .0.display())]
    DestinationExists(PathBuf),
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
    #[error("{0}")]
    InvalidTagName(String),
    /// A merge of a commit that HEAD already contains; nothing ran.
    #[error("the current branch already contains this commit")]
    AlreadyMerged,
    /// `git branch -d` refused a branch that is not fully merged; nothing
    /// was deleted (`038`).
    #[error("the branch {0} is not fully merged")]
    NotFullyMerged(String),
    /// A merge stopped on conflicts and was aborted: the repository is as it
    /// was. Holds git's output.
    #[error("{0}")]
    MergeConflict(String),
    /// The stash a call names is no longer at that index: the stash list
    /// changed since it was read. Nothing ran.
    #[error("the stash list changed")]
    StashMoved,
    /// HEAD moved, or the list no longer matches, since the rebase plan was
    /// read. Nothing ran.
    #[error("the branch moved since the list was read")]
    HeadMoved,
    /// The implementation does not offer this call (test doubles).
    #[error("not supported by this repository")]
    Unsupported,
    /// A conflicted file the merge editor cannot show (`032`).
    #[error("{}", .0.message())]
    Unmergeable(ConflictKind),
    /// Blame of a file the last commit does not have.
    #[error("{} is not committed yet", .0.display())]
    NotCommitted(PathBuf),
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
    /// Discards the unstaged side of `path`, a file or a directory of the
    /// tree view: tracked files go back to their index version, untracked
    /// files are deleted. Staged changes are kept.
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
    /// Puts changes away in a new stash entry, named `message` when it is
    /// given (else git's "WIP on <branch>: …").
    fn stash(&self, scope: StashScope, message: Option<&str>) -> Result<(), GitError>;
    /// Commits the index. `Err(NothingToCommit)` when the index equals HEAD.
    fn commit(&self, message: &str) -> Result<CommitId, GitError>;
    fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError>;
    /// Pull, then push the current branch to its upstream. The pull rebases
    /// when `branch.<name>.rebase` or else `pull.rebase` asks for it, and
    /// merges otherwise. `Err(Conflict)` without pushing when the pull
    /// leaves conflicts; a rebase stopped there stays in progress.
    fn sync(&self) -> Result<(), GitError>;
    /// One file's diff on one side.
    fn diff(&self, path: &Path, side: DiffSide) -> Result<FileDiff, GitError>;
    /// Every change of the working tree and the index against `rev`.
    fn diff_to(&self, rev: &str) -> Result<Vec<FileDiff>, GitError>;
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
    fn graph(&self, options: &GraphOptions) -> Result<GraphWalker, GitError>;
    /// What a commit changed against its first parent.
    fn commit_diffs(&self, id: &CommitId) -> Result<CommitDiffs, GitError>;
    /// Detaches HEAD at the commit.
    fn checkout_commit(&self, id: &CommitId) -> Result<(), GitError>;
    /// Applies the commit on top of HEAD. A conflict is aborted and reported.
    fn cherry_pick(&self, id: &CommitId) -> Result<(), GitError>;
    /// Commits the inverse of the commit. A conflict is aborted and reported.
    fn revert_commit(&self, id: &CommitId) -> Result<(), GitError>;
    /// Tags the commit: lightweight, or annotated when `message` is not
    /// blank.
    fn create_tag(&self, id: &CommitId, name: &str, message: Option<&str>) -> Result<(), GitError>;
    /// Merges the commit into HEAD, always with a merge commit. A conflict
    /// is aborted and returned as `MergeConflict`.
    fn merge_commit(&self, id: &CommitId) -> Result<(), GitError>;
    /// Moves the current branch (or detached HEAD) to the commit.
    fn reset(&self, id: &CommitId, mode: ResetMode) -> Result<(), GitError>;
    /// Fetches every remote, pruning deleted branches when `prune`.
    fn fetch(&self, prune: bool) -> Result<(), GitError>;
    /// `git stash apply` of one stash; a conflict keeps it (`024`).
    fn apply_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError>;
    /// `git stash pop` of one stash; a conflict keeps it.
    fn pop_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError>;
    fn drop_stash(&self, stash: &StashRef) -> Result<(), GitError>;
    /// `git stash branch`: a new branch at the stash's base, switched to,
    /// with the stash applied and dropped when the apply was clean.
    fn branch_from_stash(&self, stash: &StashRef, name: &str) -> Result<StashApplied, GitError>;
    /// What a rebase of HEAD onto `onto` would replay, oldest first (`025`).
    fn rebase_plan(&self, onto: &CommitId) -> Result<RebasePlan, GitError>;
    /// Runs the list with `git rebase -i`, never opening an editor.
    /// `HeadMoved` when HEAD or the list no longer match the plan; a refusal
    /// from git changes nothing.
    fn start_rebase(&self, plan: &RebasePlan, todo: &RebaseTodo)
    -> Result<RebaseOutcome, GitError>;
    /// `git rebase --continue` without an editor. A refusal (conflicts left)
    /// changes nothing.
    fn continue_rebase(&self) -> Result<RebaseOutcome, GitError>;
    /// `git rebase --abort`: the branch as it was before the start.
    fn abort_rebase(&self) -> Result<(), GitError>;
    /// The branch new work starts from (`027`): `origin/HEAD`, else `main`
    /// or `master`, else the current branch.
    fn default_branch(&self) -> Result<Option<String>, GitError>;
    /// The main working tree, then the linked worktrees.
    fn worktrees(&self) -> Result<Vec<WorktreeInfo>, GitError>;
    /// `git worktree add -b <branch> <path> <base>`. The name must be valid
    /// and free, the directory absent or empty. On failure, a branch git
    /// created is deleted again (FR-013).
    fn add_worktree(&self, path: &Path, branch: &str, base: &str) -> Result<(), GitError>;
    /// `git worktree remove`, refused while the worktree has changes. The
    /// branch is kept (FR-014).
    fn remove_worktree(&self, path: &Path) -> Result<(), GitError>;
    /// `git worktree add <path> <branch>`: a worktree again for a branch
    /// that exists (`065` Reopen).
    fn attach_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        let _ = (path, branch);
        Err(GitError::Unsupported)
    }
    /// `git worktree remove --force`: the worktree goes with its changes,
    /// once the user said so (`065` US3.4). The branch is kept.
    fn discard_worktree(&self, path: &Path) -> Result<(), GitError> {
        let _ = path;
        Err(GitError::Unsupported)
    }
    /// Whether `branch` is merged into `into` (a branch or a remote-tracking
    /// name such as `origin/main`): the tips differ and `into`'s tip descends
    /// from `branch`'s. A fresh branch still at `into`'s tip is not merged;
    /// a name that does not resolve gives `false` (`014` R10).
    fn is_merged(&self, branch: &str, into: &str) -> Result<bool, GitError>;
    /// When `branch` came into `into`: the time, in seconds since the epoch,
    /// of the oldest commit on `into`'s first-parent line that holds
    /// `branch`'s tip. `None` when it is not merged (`065` US3).
    fn merged_at(&self, branch: &str, into: &str) -> Result<Option<i64>, GitError> {
        let _ = (branch, into);
        Err(GitError::Unsupported)
    }
    /// How many commits of `tip`, a local branch or a commit, `merged` does
    /// not reach: what a pull request that ended there did not take. `None` when
    /// `merged` is not in the repository (`074` US4.5).
    fn left_over(&self, tip: &str, merged: &CommitId) -> Result<Option<usize>, GitError> {
        let _ = (tip, merged);
        Err(GitError::Unsupported)
    }
    /// Which commit last changed each line of `path` (relative to the
    /// root); with `buffer`, of that unsaved text (`018` US8).
    fn blame(&self, path: &Path, buffer: Option<&str>) -> Result<Blame, GitError> {
        let _ = (path, buffer);
        Err(GitError::Unsupported)
    }
    /// The blame of `path` as it is in commit `at`.
    fn blame_at(&self, path: &Path, at: &CommitId) -> Result<Blame, GitError> {
        let _ = (path, at);
        Err(GitError::Unsupported)
    }
    /// The commit that last changed `line` (zero-based) of `path` as it is
    /// in commit `at`.
    fn line_commit(
        &self,
        path: &Path,
        at: &CommitId,
        line: usize,
    ) -> Result<Option<CommitId>, GitError> {
        let _ = (path, at, line);
        Err(GitError::Unsupported)
    }
    /// The newest commit at or before `from`, on its first-parent line, that
    /// changed `path`.
    fn last_change(&self, path: &Path, from: &CommitId) -> Result<Option<CommitId>, GitError> {
        let _ = (path, from);
        Err(GitError::Unsupported)
    }
    /// The commits that changed `path` (relative to the root), newest
    /// first, following renames (`034`). Runs no process, hook or filter.
    fn file_log(&self, path: &Path) -> Result<FileLog, GitError> {
        let _ = path;
        Err(GitError::Unsupported)
    }
    /// The text of `path` as it is in commit `id`; `TooLarge` above
    /// `max_bytes` (`034`).
    fn file_at(&self, id: &CommitId, path: &Path, max_bytes: u64) -> Result<FileText, GitError> {
        let _ = (id, path, max_bytes);
        Err(GitError::Unsupported)
    }
    /// The commit HEAD points at; `None` on an unborn branch (`041`).
    fn head_commit(&self) -> Result<Option<CommitId>, GitError> {
        Err(GitError::Unsupported)
    }
    /// The first parent of commit `id`; `None` for a root commit (`041`).
    fn first_parent(&self, id: &CommitId) -> Result<Option<CommitId>, GitError> {
        let _ = id;
        Err(GitError::Unsupported)
    }
    /// The oldest commit after `after`, on HEAD's first-parent line, that
    /// changed `path`: the file's next revision (`041`). `None` when no
    /// later commit changed it, or `after` is not on that line.
    fn next_change(&self, path: &Path, after: &CommitId) -> Result<Option<CommitId>, GitError> {
        let _ = (path, after);
        Err(GitError::Unsupported)
    }
    /// The three versions of a conflicted file, its working text and what
    /// left it in conflict (`032` R2). Refused for a file the merge editor
    /// cannot show.
    fn merge_file(&self, path: &Path) -> Result<MergeFile, GitError> {
        let _ = path;
        Err(GitError::Unsupported)
    }
    /// `user.name` and `user.email` as Git would use them, and whether the
    /// repository sets them itself (`026`).
    fn identity(&self) -> Result<Identity, GitError> {
        Err(GitError::Unsupported)
    }
    /// `git config user.<field> <value>`, or `git config --unset-all` for
    /// `None`; unsetting a value the repository does not set is a no-op.
    fn set_identity(&self, field: IdentityField, value: Option<&str>) -> Result<(), GitError> {
        let _ = (field, value);
        Err(GitError::Unsupported)
    }
    /// `git branch -m <old> <new>` (`038`).
    fn rename_branch(&self, old: &str, new: &str) -> Result<(), GitError> {
        let _ = (old, new);
        Err(GitError::Unsupported)
    }
    /// `git branch -d`, or `-D` with `force`. A branch that is not fully
    /// merged is refused without `force` as `NotFullyMerged`.
    fn delete_branch(&self, name: &str, force: bool) -> Result<(), GitError> {
        let _ = (name, force);
        Err(GitError::Unsupported)
    }
    /// Pushes local branch `name` to its upstream, or to `origin` with
    /// `-u` when it has none.
    fn push_branch(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// The pull of [`Repository::sync`], without its push.
    fn pull(&self) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }
    /// Pulls remote-tracking branch `name` (`origin/topic`) into the current
    /// branch, joined as [`Repository::pull`] joins its upstream.
    fn pull_branch(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// Deletes the branch that remote-tracking branch `name` follows, on its
    /// remote. A local branch is kept.
    fn delete_remote_branch(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// `git archive` of commit `id` into the file `path`, whose extension
    /// picks the format (zip, tar, tar.gz).
    fn archive(&self, id: &CommitId, path: &Path) -> Result<(), GitError> {
        let _ = (id, path);
        Err(GitError::Unsupported)
    }
    /// Merges branch `name` (local or remote-tracking) into HEAD, as
    /// [`Repository::merge_commit`] does.
    fn merge_branch(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// Merges `name` into HEAD and leaves conflicts in the working copy for
    /// the merge editor: `true` when there are some. Refused while files are
    /// changed or another merge is not finished; nothing ran then (`074`
    /// R14).
    fn merge_keeping_conflicts(&self, name: &str) -> Result<bool, GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// Removes commit `id` from the current branch: the commits after it are
    /// replayed on its parent. Only a commit with one parent that HEAD
    /// contains, with no merge between it and HEAD. A conflict is aborted and
    /// returned as `MergeConflict`.
    fn drop_commit(&self, id: &CommitId) -> Result<(), GitError> {
        let _ = id;
        Err(GitError::Unsupported)
    }
    /// The remotes, in Git's order (`026`).
    fn remotes(&self) -> Result<Vec<RemoteInfo>, GitError> {
        Err(GitError::Unsupported)
    }
    /// `git remote add`, then the push URL when one is given.
    fn add_remote(&self, remote: &RemoteEdit) -> Result<(), GitError> {
        let _ = remote;
        Err(GitError::Unsupported)
    }
    /// Renames remote `old` and sets its URLs, each only when it changed.
    fn edit_remote(&self, old: &str, remote: &RemoteEdit) -> Result<(), GitError> {
        let _ = (old, remote);
        Err(GitError::Unsupported)
    }
    /// `git remote remove`: the remote and its remote-tracking branches.
    fn remove_remote(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// `git fetch <name>`.
    fn fetch_remote(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// `git remote prune <name>`: drops remote-tracking branches deleted on
    /// the remote.
    fn prune_remote(&self, name: &str) -> Result<(), GitError> {
        let _ = name;
        Err(GitError::Unsupported)
    }
    /// What a commit message is drafted from (`031` R5): the staged changes,
    /// else every change, cut at about `limit` bytes, and the current
    /// branch's last 20 subjects.
    fn commit_draft_input(&self, limit: usize) -> Result<CommitDraftSource, GitError> {
        let _ = limit;
        Err(GitError::Unsupported)
    }
    /// What a pull request of local branch `head` into `base` (a branch or a
    /// remote-tracking name) is drafted from: the commits since their merge
    /// base, the diff from it cut at about `limit` bytes, the template.
    fn pull_request_source(
        &self,
        head: &str,
        base: &str,
        limit: usize,
    ) -> Result<PullRequestSource, GitError> {
        let _ = (head, base, limit);
        Err(GitError::Unsupported)
    }
    /// The default branch of `remote`: its `HEAD`, else local `main` or
    /// `master`.
    fn remote_default_branch(&self, remote: &str) -> Result<Option<String>, GitError> {
        let _ = remote;
        Err(GitError::Unsupported)
    }
    /// `git push -u <remote>` of local branch `branch`, never forced; no
    /// push when the remote-tracking branch already holds it (`031` R11).
    fn push_to(&self, remote: &str, branch: &str) -> Result<Pushed, GitError> {
        let _ = (remote, branch);
        Err(GitError::Unsupported)
    }
}

/// What [`Repository::push_to`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    Pushed,
    /// The remote branch equals or contains the local one.
    UpToDate,
}

/// `user.name` or `user.email` (`026`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentityField {
    Name,
    Email,
}

impl IdentityField {
    /// The config key.
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "user.name",
            Self::Email => "user.email",
        }
    }
}

/// One identity value as Git would use it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityValue {
    /// `None` when no config file sets it.
    pub value: Option<String>,
    /// Set by the repository's own config rather than a global one.
    pub local: bool,
}

/// Who commits in a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: IdentityValue,
    pub email: IdentityValue,
}

impl Identity {
    pub fn get(&self, field: IdentityField) -> &IdentityValue {
        match field {
            IdentityField::Name => &self.name,
            IdentityField::Email => &self.email,
        }
    }
}

/// One remote of a repository (`026`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: String,
    /// `None`: pushes go to the fetch URL.
    pub push_url: Option<String>,
    /// The remote the current branch tracks, else `origin`.
    pub default: bool,
}

/// What Add remote and Edit remote write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEdit {
    pub name: String,
    pub fetch_url: String,
    /// `None`: pushes go to the fetch URL.
    pub push_url: Option<String>,
}

/// One working tree of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    pub head: CommitId,
    pub locked: bool,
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

impl CommitInfo {
    /// Whether Find's `query` matches: case aside, a part of the summary,
    /// the body, the author's name or email, or the start of the id. A blank
    /// query matches nothing.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return false;
        }
        let has = |text: &str| text.to_lowercase().contains(&query);
        has(&self.summary)
            || has(&self.body)
            || has(&self.author)
            || has(&self.author_email)
            || self.id.0.to_lowercase().starts_with(&query)
    }
}

/// What [`Repository::graph`] walks and labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphOptions {
    /// The branches the walk is limited to (local, remote, or `HEAD`); empty
    /// walks every branch.
    pub filter: Vec<String>,
    /// Remote branches take part in the walk and show as labels.
    pub remotes: bool,
    /// Stashes show as rows that branch off their base.
    pub stashes: bool,
    /// Tags show as labels.
    pub tags: bool,
    /// Commits only HEAD's reflog reaches are walked too (`026`); only
    /// without a filter.
    pub reflog: bool,
    /// Only first parents are followed, and each row keeps its first parent
    /// (`026`).
    pub first_parent: bool,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            filter: Vec::new(),
            remotes: true,
            stashes: true,
            tags: true,
            reflog: false,
            first_parent: false,
        }
    }
}

/// A stash row of the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashMark {
    /// `stash@{n}`.
    pub name: String,
    /// The stash holds untracked files.
    pub untracked: bool,
}

impl StashMark {
    /// The `n` of `stash@{n}`.
    pub fn index(&self) -> Option<usize> {
        self.name
            .strip_prefix("stash@{")?
            .strip_suffix('}')?
            .parse()
            .ok()
    }
}

/// One stash, named for a write: its index and the commit expected there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashRef {
    pub index: usize,
    pub id: CommitId,
}

impl StashRef {
    /// `stash@{n}`.
    pub fn name(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }
}

/// How an apply, pop or branch from a stash ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashApplied {
    Clean,
    /// git stopped on conflicts: they are in the working tree, and the
    /// stash is kept.
    Conflicts,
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
    /// Color index, 0 to 3, or [`STASH_COLOR`].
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
    /// Set for a stash row: `commit` is the stash commit with its base as
    /// the only parent.
    pub stash: Option<StashMark>,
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
    fn a_files_kind_is_its_first_row_and_none_when_unchanged() {
        let status = RepoStatus {
            head: Head::Detached {
                short_id: "0123456".into(),
            },
            changes: vec![
                FileChange::new("both.rs", ChangeKind::Conflicted, false),
                FileChange::new("src/a.rs", ChangeKind::Added, true),
                FileChange::new("src/a.rs", ChangeKind::Modified, false),
                FileChange::new("new_name.rs", ChangeKind::Renamed, true),
                FileChange::new("gone.rs", ChangeKind::Deleted, false),
                FileChange::new("notes.txt", ChangeKind::Untracked, false),
            ],
            rebase: None,
        };
        let kind = |p: &str| status.kind_of(Path::new(p));
        assert_eq!(kind("both.rs"), Some(ChangeKind::Conflicted));
        assert_eq!(kind("src/a.rs"), Some(ChangeKind::Added));
        assert_eq!(kind("new_name.rs"), Some(ChangeKind::Renamed));
        assert_eq!(kind("gone.rs"), Some(ChangeKind::Deleted));
        assert_eq!(kind("notes.txt"), Some(ChangeKind::Untracked));
        assert_eq!(kind("README.md"), None);
        assert_eq!(kind("a.rs"), None, "paths are relative to the root");
    }

    fn commit(summary: &str, body: &str) -> CommitInfo {
        CommitInfo {
            id: CommitId("0123456789abcdef0123456789abcdef01234567".into()),
            short_id: "0123456".into(),
            parents: Vec::new(),
            summary: summary.into(),
            author: "Ada Lovelace".into(),
            author_email: "ada@example.com".into(),
            author_kind: AuthorKind::Other,
            committer: "Ada Lovelace".into(),
            committer_email: "ada@example.com".into(),
            time: 0,
            offset_minutes: 0,
            body: body.into(),
        }
    }

    #[test]
    fn find_matches_message_author_and_id_prefix() {
        let c = commit("Fix the Parser", "Handles trailing commas.");
        assert!(c.matches("parser"));
        assert!(c.matches("  PARSER "));
        assert!(c.matches("trailing"));
        assert!(c.matches("lovelace"));
        assert!(c.matches("ada@example"));
        assert!(c.matches("0123456"));
        assert!(c.matches("0123456789ABCDEF"));
        assert!(!c.matches("456789"), "a hash part that is not a prefix");
        assert!(!c.matches(""));
        assert!(!c.matches("   "));
        assert!(!c.matches("lexer"));
    }

    #[test]
    fn hard_reset_counts_tracked_changes_once() {
        let status = RepoStatus {
            head: Head::Branch {
                name: "main".into(),
                upstream: None,
            },
            changes: vec![
                FileChange::new("staged.rs", ChangeKind::Modified, true),
                FileChange::new("both.rs", ChangeKind::Modified, true),
                FileChange::new("both.rs", ChangeKind::Modified, false),
                FileChange::new("edited.rs", ChangeKind::Deleted, false),
                FileChange::new("clash.rs", ChangeKind::Conflicted, false),
                FileChange::new("new.rs", ChangeKind::Untracked, false),
            ],
            rebase: None,
        };
        assert_eq!(status.discarded_by_hard_reset(), 4);
        let clean = RepoStatus {
            changes: vec![FileChange::new("new.rs", ChangeKind::Untracked, false)],
            ..status
        };
        assert_eq!(clean.discarded_by_hard_reset(), 0);
    }

    #[test]
    fn stash_names_give_their_index() {
        let mark = |name: &str| StashMark {
            name: name.into(),
            untracked: false,
        };
        assert_eq!(mark("stash@{0}").index(), Some(0));
        assert_eq!(mark("stash@{12}").index(), Some(12));
        assert_eq!(mark("stash@{x}").index(), None);
        assert_eq!(mark("main").index(), None);
        let stash = StashRef {
            index: 3,
            id: CommitId("abc".into()),
        };
        assert_eq!(stash.name(), "stash@{3}");
    }

    #[test]
    fn reset_mode_defaults_to_mixed() {
        assert_eq!(ResetMode::default(), ResetMode::Mixed);
        assert_eq!(ResetMode::Hard.flag(), "--hard");
    }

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
        assert!(!CommitAction::NothingStaged.enabled());
        assert_eq!(CommitAction::Publish.label(), "Publish Branch");
        let sync = |behind, ahead| CommitAction::Sync { behind, ahead };
        assert_eq!(sync(1, 2).label(), "Sync Changes 1\u{2193} 2\u{2191}");
        assert_eq!(sync(0, 3).label(), "Sync Changes 3\u{2191}");
        assert_eq!(sync(4, 0).label(), "Sync Changes 4\u{2193}");
        assert!(CommitAction::Publish.enabled() && sync(0, 1).enabled());
    }
}
