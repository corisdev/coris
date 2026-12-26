//! The git panel in the Changes tab (`specs/004-git-panel`): one block per
//! repository with its commit field and change groups. Stashes and tags are
//! listed in the Git Graph (`specs/024-graph-stashes-tags`).
//!
//! The panel is a view over `coris_git::Repository`. Every git call runs on
//! the background executor through [`GitPanel::run`]; the result replaces
//! the block's status, or opens the error dialog and leaves the block as it
//! was. The shell gives it one `coris_git::GitRepository` per repository of
//! the workspace's folders ([`sources`]); the window tests use
//! [`SampleRepository`] instances over the design's data.
//!
//! Status and refs are read without asking. A write (stage, unstage, discard,
//! stash, commit, sync) in a folder that is not trusted first opens the
//! warning dialog, since git then runs the repository's hooks and the
//! programs its config names (FR-019).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use coris_git::{
    BranchChoice, ChangeKind, ChangeView, CommitAction, CommitId, DiffSide, FileChange, FileDiff,
    GitError, Group, IdentityField, RebaseOutcome, RebasePlan, RebaseTodo, RefEntry, RefKind,
    RemoteEdit, RepoStatus, Repository, ResetMode, Row, StashApplied, StashRef, StashScope,
    SwitchOutcome,
};
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity, EventEmitter,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyBinding, MouseButton,
    ParentElement as _, Pixels, Point, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    actions, anchored, deferred, div,
};

use crate::dialog::{self, Destructive, Failure};
use crate::icons::{self, Codicon, codicon};
#[cfg(test)]
use crate::sample;
#[cfg(test)]
use crate::sample_repo::SampleRepository;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{sidebar, workspace_menu};

actions!(git_panel, [Commit]);

const CONTEXT: &str = "GitPanel";

/// ⌘Enter / Ctrl Enter in a commit field, as in VS Code.
pub(crate) const COMMIT_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-enter"
} else {
    "ctrl-enter"
};
/// [`COMMIT_KEY`] as text.
pub(crate) const COMMIT_HINT: &str = if cfg!(target_os = "macos") {
    "⌘Enter"
} else {
    "Ctrl+Enter"
};

/// Binds [`COMMIT_KEY`] in a commit field to [`Commit`].
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(COMMIT_KEY, Commit, Some(CONTEXT))]);
}

/// A repository's index in the workspace's folders.
pub type RepoId = usize;

/// Resolve on a Merge Changes row: `005-git-graph` opens the 3-way view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenMerge {
    pub repo: RepoId,
    pub path: PathBuf,
}

/// "Trust and continue" in the warning dialog: the shell saves `0` as a
/// trusted folder in the user's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustFolder(pub PathBuf);

/// A repository to show, in workspace folder order.
pub struct Source {
    pub name: String,
    pub repo: Arc<dyn Repository>,
    /// Identifies the repository across [`GitPanel::set_sources`]: its root.
    pub root: PathBuf,
    /// The workspace folder whose trust decides whether git may write.
    pub folder: PathBuf,
    pub trusted: bool,
    /// `None`: open the block when its first status has changes.
    pub expanded: Option<bool>,
    /// A linked worktree of a repository listed before it.
    pub worktree: bool,
}

impl Source {
    /// A source that needs no trust, for repositories that run nothing.
    #[cfg(test)]
    pub fn trusted(name: &str, repo: Arc<dyn Repository>, expanded: bool) -> Self {
        Self {
            name: name.to_owned(),
            repo,
            root: PathBuf::from(name),
            folder: PathBuf::from(name),
            trusted: true,
            expanded: Some(expanded),
            worktree: false,
        }
    }
}

/// One source per repository among the workspace's available folders, in
/// folder order; a repository holding several folders is listed once, under
/// the first. After a repository come its linked worktrees that are not
/// folders themselves, as in VS Code, under the trust of its folder.
/// `trusted` tells whether a folder is trusted. Reads only: opening a
/// repository runs nothing from it.
pub fn sources(projects: &[(String, PathBuf)], trusted: impl Fn(&Path) -> bool) -> Vec<Source> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (name, folder) in projects {
        let Ok(repo) = coris_git::GitRepository::open(folder) else {
            continue;
        };
        let root = std::fs::canonicalize(repo.root()).unwrap_or_else(|_| repo.root().to_owned());
        if !seen.insert(root.clone()) {
            continue;
        }
        out.push(Source {
            name: name.clone(),
            repo: Arc::new(repo),
            root,
            folder: folder.clone(),
            trusted: trusted(folder),
            expanded: None,
            worktree: false,
        });
    }
    let mut all = Vec::new();
    for source in out {
        let trees = source.repo.worktrees().unwrap_or_default();
        let (folder, trusted) = (source.folder.clone(), source.trusted);
        // The main working tree comes first; a folder that is a linked
        // worktree does not list its siblings.
        let main = trees.first().is_some_and(|tree| {
            std::fs::canonicalize(&tree.path).is_ok_and(|path| path == source.root)
        });
        all.push(source);
        for tree in trees.into_iter().skip(1).filter(|_| main) {
            let Ok(repo) = coris_git::GitRepository::open(&tree.path) else {
                continue;
            };
            let root =
                std::fs::canonicalize(repo.root()).unwrap_or_else(|_| repo.root().to_owned());
            if !seen.insert(root.clone()) {
                continue;
            }
            all.push(Source {
                name: file_name(&tree.path),
                repo: Arc::new(repo),
                root,
                folder: folder.clone(),
                trusted,
                expanded: None,
                worktree: true,
            });
        }
    }
    all
}

/// The working copy a pull request's base would be merged into (`074`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BaseMerge {
    Clean,
    /// Files are changed: a merge is refused.
    Changed,
    /// A merge is under way and has conflicts to resolve.
    Conflicts,
}

pub struct RepoBlock {
    /// The folder name, with `-2`, `-3` … when folders share a name.
    pub name: String,
    pub repo: Arc<dyn Repository>,
    pub root: PathBuf,
    pub folder: PathBuf,
    /// Git may write here without asking first.
    pub trusted: bool,
    /// A linked worktree: its header shows the worktree icon.
    pub worktree: bool,
    /// Open the block when the first status has changes (real repositories).
    pub auto_expand: bool,
    /// The files changed while a call was running: read the status again.
    pub stale: bool,
    /// `None` until the first status arrives.
    pub status: Option<RepoStatus>,
    /// The branches, for Sync's counts, then the remotes; read after the calls that move them.
    pub refs: Vec<RefEntry>,
    pub expanded: bool,
    /// The commit message, created when the block first expands.
    pub draft: Option<Entity<TextareaState>>,
    /// The agent's draft of the message (`031` US1).
    pub message_draft: Option<coris_agent::drafts::CommitDraft>,
    /// A git call is running; the block's actions wait for it.
    pub busy: bool,
    /// What the running call is, for the progress bar and the buttons that
    /// show it. `None` while the status is read again on its own.
    pub running: Option<Running>,
    /// The last failure, shown in the error dialog.
    pub error: Option<GitError>,
}

/// The call a block is running, as its buttons and the status bar show it
/// (`042`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Running {
    Commit,
    Sync,
    Pull,
    /// Push Branch or Publish Branch, of this branch.
    Push(String),
    Fetch,
    FetchRemote(String),
    PruneRemote(String),
    /// Delete Remote Branch, of this remote-tracking branch.
    DeleteRemote(String),
    /// A call that stays in the repository.
    Local,
}

impl Running {
    fn of(op: &Op) -> Self {
        match op {
            Op::Commit(_) => Running::Commit,
            Op::Sync => Running::Sync,
            Op::Pull | Op::PullBranch(_) => Running::Pull,
            Op::DeleteRemoteBranch(name) => Running::DeleteRemote(name.clone()),
            Op::PushBranch(name) | Op::PushTo { branch: name, .. } => Running::Push(name.clone()),
            Op::Fetch => Running::Fetch,
            Op::Config(ConfigOp::FetchRemote(name)) => Running::FetchRemote(name.clone()),
            Op::Config(ConfigOp::PruneRemote(name)) => Running::PruneRemote(name.clone()),
            _ => Running::Local,
        }
    }

    /// What a call to a remote says while it runs; `None` for a local one.
    pub fn remote_label(&self) -> Option<String> {
        match self {
            Running::Sync => Some("Synchronizing Changes\u{2026}".to_owned()),
            Running::Pull => Some("Pulling\u{2026}".to_owned()),
            Running::Push(name) => Some(format!("Pushing {name}\u{2026}")),
            Running::Fetch => Some("Fetching\u{2026}".to_owned()),
            Running::FetchRemote(name) => Some(format!("Fetching {name}\u{2026}")),
            Running::PruneRemote(name) => Some(format!("Pruning {name}\u{2026}")),
            Running::DeleteRemote(name) => Some(format!("Deleting {name}\u{2026}")),
            Running::Commit | Running::Local => None,
        }
    }
}

pub struct GitPanel {
    pub repos: Vec<RepoBlock>,
    pub view: ChangeView,
    /// The row that shows Open file (and Discard, in Changes).
    pub selected: Option<(RepoId, PathBuf, Group)>,
    /// The Changes section is open.
    pub changes_open: bool,
    /// Closed group headers (empty path) and tree directories, per
    /// repository root and group.
    pub collapsed: HashSet<(PathBuf, Group, String)>,
    /// The open More Actions menu: its repository and where it was opened.
    menu: Option<(RepoId, Point<Pixels>)>,
    /// Bumped by [`GitPanel::set_sources`]: results of older calls are dropped.
    generation: u64,
    subscriptions: Vec<Subscription>,
    /// The agent for drafts, `(id, name)`, or why there is none (`031`).
    pub draft_agent: Result<(String, String), String>,
}

/// A click on a change row, View Changes or View Staged Changes
/// (`021-source-control-review`): `path` is `None` for a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDiff {
    pub repo: RepoId,
    pub path: Option<PathBuf>,
    pub side: DiffSide,
}

/// A change row's Open file was pressed: the file's absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFile(pub PathBuf);

/// A block's status was read again, so open diffs of it can read again too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusChanged(pub RepoId);

/// The branch button of a repository header was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenBranchPicker(pub RepoId);

/// Stash All Changes or Stash Staged was pressed: the shell asks for an
/// optional message, then calls [`GitPanel::run_stash`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenStashPrompt {
    pub repo: RepoId,
    pub scope: StashScope,
}

/// The sparkle asks for a draft of the message (`031` US1): the shell
/// starts it with the agent for drafts and hands its text back through
/// [`GitPanel::draft_text`] and [`GitPanel::draft_ended`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftMessage {
    pub root: PathBuf,
    pub agent: String,
    pub prompt: String,
}

/// The draft of the repository at this root stops (Stop, or the user typed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopDraft(pub PathBuf);

/// Create Pull Request's push ended (`031`); a failure has shown its
/// dialog already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushedTo {
    pub root: PathBuf,
    pub branch: String,
    pub ok: bool,
}

/// The graph button of a repository header was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenGraph(pub RepoId);

/// A switch or create call ended; `create_error` is git's refusal of a new
/// branch, which the picker shows under its field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchOpFinished {
    pub repo: RepoId,
    pub create_error: Option<String>,
}

impl EventEmitter<OpenMerge> for GitPanel {}
impl EventEmitter<TrustFolder> for GitPanel {}
impl EventEmitter<OpenDiff> for GitPanel {}
impl EventEmitter<OpenFile> for GitPanel {}
impl EventEmitter<StatusChanged> for GitPanel {}
impl EventEmitter<OpenBranchPicker> for GitPanel {}
impl EventEmitter<OpenGraph> for GitPanel {}
impl EventEmitter<OpenStashPrompt> for GitPanel {}
impl EventEmitter<BranchOpFinished> for GitPanel {}
impl EventEmitter<RebaseFinished> for GitPanel {}
impl EventEmitter<DraftMessage> for GitPanel {}
impl EventEmitter<StopDraft> for GitPanel {}
impl EventEmitter<PushedTo> for GitPanel {}

/// What a hunk action does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HunkOp {
    Stage,
    Unstage,
    Discard,
}

/// What the branch picker asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BranchOp {
    Switch(BranchChoice),
    Create {
        name: String,
        start: Option<String>,
    },
    /// Create Branch from Stash (`024-graph-stashes-tags`).
    FromStash {
        name: String,
        stash: StashRef,
    },
}

/// What a stash entry of the graph's menu does (`024-graph-stashes-tags`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StashOp {
    Apply,
    Pop,
    Drop,
}

/// What a commit's action does (`005-git-graph`, `023-graph-git-operations`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CommitOp {
    Checkout,
    CherryPick,
    Revert,
    Tag {
        name: String,
        message: Option<String>,
    },
    Merge,
    Reset(ResetMode),
    /// Drop Commit (`038-graph-branch-menu`).
    Drop,
}

/// What an entry of the graph's branch menu writes (`038-graph-branch-menu`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefOp {
    Rename {
        old: String,
        new: String,
    },
    /// Delete Branch; an unmerged branch asks again before `-D`.
    Delete(String),
    /// Delete Remote Branch, of a remote-tracking branch.
    DeleteRemote(String),
    Push(String),
    Merge(String),
    /// Pull into current branch, of a remote-tracking branch.
    Pull(String),
}

/// An entry of a repository's More Actions menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoreItem {
    Pull,
    Push,
    Fetch,
    Checkout,
    StageAll,
    UnstageAll,
    DiscardAll,
    Stash,
}

impl MoreItem {
    const GROUPS: [&[MoreItem]; 4] = [
        &[MoreItem::Pull, MoreItem::Push, MoreItem::Fetch],
        &[MoreItem::Checkout],
        &[
            MoreItem::StageAll,
            MoreItem::UnstageAll,
            MoreItem::DiscardAll,
        ],
        &[MoreItem::Stash],
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Pull => "Pull",
            Self::Push => "Push",
            Self::Fetch => "Fetch",
            Self::Checkout => "Checkout to\u{2026}",
            Self::StageAll => "Stage All Changes",
            Self::UnstageAll => "Unstage All Changes",
            Self::DiscardAll => "Discard All Changes\u{2026}",
            Self::Stash => "Stash\u{2026}",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Pull => "repo-menu-pull",
            Self::Push => "repo-menu-push",
            Self::Fetch => "repo-menu-fetch",
            Self::Checkout => "repo-menu-checkout",
            Self::StageAll => "repo-menu-stage-all",
            Self::UnstageAll => "repo-menu-unstage-all",
            Self::DiscardAll => "repo-menu-discard-all",
            Self::Stash => "repo-menu-stash",
        }
    }

    /// Whether the entry can act on a repository with this status. Pull
    /// needs an upstream; Push publishes a branch that has none.
    fn enabled(self, status: &RepoStatus) -> bool {
        let any = |group: Group| status.changes.iter().any(|c| coris_git::group(c) == group);
        match self {
            Self::Pull => status.head.can_sync(),
            Self::Push => matches!(status.head, coris_git::Head::Branch { .. }),
            Self::Fetch | Self::Checkout => true,
            Self::StageAll | Self::DiscardAll => any(Group::Unstaged),
            Self::UnstageAll => any(Group::Staged),
            Self::Stash => !status.changes.is_empty(),
        }
    }
}

/// A git call of one block.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Op {
    Status,
    Stage(PathBuf),
    Unstage(PathBuf),
    StageAll,
    UnstageAll,
    Discard(PathBuf),
    DiscardAll,
    Stash {
        scope: StashScope,
        message: Option<String>,
    },
    Commit(String),
    Sync,
    Pull,
    StageHunk(FileDiff, usize),
    UnstageHunk(FileDiff, usize),
    DiscardHunk(FileDiff, usize),
    Switch(BranchChoice),
    CreateBranch {
        name: String,
        start: Option<String>,
    },
    StashAndSwitch(BranchChoice),
    MigrateAndSwitch(BranchChoice),
    ForceSwitch(BranchChoice),
    CheckoutCommit(CommitId),
    CherryPick(CommitId),
    RevertCommit(CommitId),
    AddTag {
        id: CommitId,
        name: String,
        message: Option<String>,
    },
    Merge(CommitId),
    Reset(CommitId, ResetMode),
    DropCommit(CommitId),
    RenameBranch {
        old: String,
        new: String,
    },
    DeleteBranch {
        name: String,
        force: bool,
    },
    DeleteRemoteBranch(String),
    PullBranch(String),
    Archive {
        id: CommitId,
        path: PathBuf,
    },
    PushBranch(String),
    /// Create Pull Request's push (`031`): never forced, skipped when the
    /// remote already holds the branch.
    PushTo {
        remote: String,
        branch: String,
    },
    MergeBranch(String),
    /// The base of a pull request into its branch, conflicts kept for the
    /// merge editor (`074` US7.8).
    MergeBase {
        remote: String,
        branch: String,
    },
    Fetch,
    ApplyStash(StashRef),
    PopStash(StashRef),
    DropStash(StashRef),
    StashBranch {
        stash: StashRef,
        name: String,
    },
    StartRebase {
        plan: Box<RebasePlan>,
        todo: RebaseTodo,
    },
    ContinueRebase,
    AbortRebase,
    Config(ConfigOp),
}

/// What Settings → Git asks the panel to run (`026`): user details and
/// remotes, with the trust check and error dialog of every other write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConfigOp {
    SetIdentity(IdentityField, Option<String>),
    AddRemote(RemoteEdit),
    EditRemote(String, RemoteEdit),
    RemoveRemote(String),
    FetchRemote(String),
    PruneRemote(String),
}

/// What the rebase screen asks the panel to run (`025-interactive-rebase`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RebaseOp {
    Start(Box<RebasePlan>, RebaseTodo),
    Continue,
    Abort,
}

/// A rebase call of block `repo` finished: its own result (`Done` for an
/// abort that worked). The status was read after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseFinished {
    pub repo: RepoId,
    pub result: Result<RebaseOutcome, GitError>,
}

/// What a finished call brings back: its own result, then the status and
/// refs read after it.
struct Outcome {
    result: Result<(), GitError>,
    /// Migrate Changes left conflicts and kept the stash.
    conflicts: bool,
    status: Result<RepoStatus, GitError>,
    refs: Option<Vec<RefEntry>>,
    /// The result of a rebase call.
    rebase: Option<Result<RebaseOutcome, GitError>>,
}

impl Op {
    /// Runs a rebase call; `None` for every other call.
    fn apply_rebase(&self, repo: &dyn Repository) -> Option<Result<RebaseOutcome, GitError>> {
        match self {
            Op::StartRebase { plan, todo } => Some(repo.start_rebase(plan, todo)),
            Op::ContinueRebase => Some(repo.continue_rebase()),
            Op::AbortRebase => Some(repo.abort_rebase().map(|()| RebaseOutcome::Done)),
            _ => None,
        }
    }

    /// Runs the call; `Ok(true)` when it left conflicts and kept a stash
    /// (Migrate Changes, or a stash applied with conflicts).
    fn apply(&self, repo: &dyn Repository) -> Result<bool, GitError> {
        let migrated = |outcome: Result<SwitchOutcome, GitError>| {
            outcome.map(|o| o == SwitchOutcome::MigratedWithConflicts)
        };
        let stashed =
            |outcome: Result<StashApplied, GitError>| outcome.map(|o| o == StashApplied::Conflicts);
        match self {
            Op::StashAndSwitch(branch) => return migrated(repo.stash_and_switch(branch)),
            Op::MigrateAndSwitch(branch) => return migrated(repo.migrate_and_switch(branch)),
            Op::ForceSwitch(branch) => return migrated(repo.force_switch(branch)),
            Op::Switch(branch) => return migrated(repo.switch(branch)),
            Op::ApplyStash(stash) => return stashed(repo.apply_stash(stash)),
            Op::PopStash(stash) => return stashed(repo.pop_stash(stash)),
            Op::StashBranch { stash, name } => return stashed(repo.branch_from_stash(stash, name)),
            Op::MergeBase { remote, branch } => {
                repo.fetch_remote(remote)?;
                return repo.merge_keeping_conflicts(&format!("{remote}/{branch}"));
            }
            _ => {}
        }
        match self {
            Op::Status => Ok(()),
            Op::Stage(path) => repo.stage(path),
            Op::Unstage(path) => repo.unstage(path),
            Op::StageAll => repo.stage_all(),
            Op::UnstageAll => repo.unstage_all(),
            Op::Discard(path) => repo.discard(path),
            Op::DiscardAll => repo.discard_all(),
            Op::Stash { scope, message } => repo.stash(*scope, message.as_deref()),
            Op::Commit(message) => repo.commit(message).map(drop),
            Op::Sync => repo.sync(),
            Op::Pull => repo.pull(),
            Op::CheckoutCommit(id) => repo.checkout_commit(id),
            Op::CherryPick(id) => repo.cherry_pick(id),
            Op::RevertCommit(id) => repo.revert_commit(id),
            Op::AddTag { id, name, message } => repo.create_tag(id, name, message.as_deref()),
            Op::Merge(id) => repo.merge_commit(id),
            Op::Reset(id, mode) => repo.reset(id, *mode),
            Op::DropCommit(id) => repo.drop_commit(id),
            Op::RenameBranch { old, new } => repo.rename_branch(old, new),
            Op::DeleteBranch { name, force } => repo.delete_branch(name, *force),
            Op::DeleteRemoteBranch(name) => repo.delete_remote_branch(name),
            Op::PullBranch(name) => repo.pull_branch(name),
            Op::Archive { id, path } => repo.archive(id, path),
            Op::PushBranch(name) => repo.push_branch(name),
            Op::PushTo { remote, branch } => repo.push_to(remote, branch).map(drop),
            Op::MergeBranch(name) => repo.merge_branch(name),
            // The toolbar leaves pruning to git's own `fetch.prune`.
            Op::Fetch => repo.fetch(false),
            Op::StageHunk(diff, hunk) => repo.stage_hunk(diff, *hunk),
            Op::UnstageHunk(diff, hunk) => repo.unstage_hunk(diff, *hunk),
            Op::DiscardHunk(diff, hunk) => repo.discard_hunk(diff, *hunk),
            Op::CreateBranch { name, start } => repo.create_branch(name, start.as_deref()),
            Op::DropStash(stash) => repo.drop_stash(stash),
            Op::Config(op) => match op {
                ConfigOp::SetIdentity(field, value) => repo.set_identity(*field, value.as_deref()),
                ConfigOp::AddRemote(remote) => repo.add_remote(remote),
                ConfigOp::EditRemote(old, remote) => repo.edit_remote(old, remote),
                ConfigOp::RemoveRemote(name) => repo.remove_remote(name),
                ConfigOp::FetchRemote(name) => repo.fetch_remote(name),
                ConfigOp::PruneRemote(name) => repo.prune_remote(name),
            },
            Op::Switch(_)
            | Op::StashAndSwitch(_)
            | Op::MigrateAndSwitch(_)
            | Op::ForceSwitch(_)
            | Op::ApplyStash(_)
            | Op::PopStash(_)
            | Op::StashBranch { .. }
            | Op::MergeBase { .. }
            | Op::StartRebase { .. }
            | Op::ContinueRebase
            | Op::AbortRebase => {
                unreachable!("handled above")
            }
        }
        .map(|()| false)
    }

    fn is_stash_op(&self) -> bool {
        matches!(
            self,
            Op::ApplyStash(_) | Op::PopStash(_) | Op::DropStash(_) | Op::StashBranch { .. }
        )
    }

    /// Sync moves branches and a stash adds an entry, so the ref list is
    /// read again after them.
    fn reloads_refs(&self) -> bool {
        matches!(
            self,
            Op::Status
                | Op::Sync
                | Op::Pull
                | Op::Stash { .. }
                | Op::Switch(_)
                | Op::CreateBranch { .. }
                | Op::StashAndSwitch(_)
                | Op::MigrateAndSwitch(_)
                | Op::ForceSwitch(_)
                | Op::CheckoutCommit(_)
                | Op::CherryPick(_)
                | Op::RevertCommit(_)
                | Op::AddTag { .. }
                | Op::Merge(_)
                | Op::Reset(..)
                | Op::DropCommit(_)
                | Op::RenameBranch { .. }
                | Op::DeleteBranch { .. }
                | Op::DeleteRemoteBranch(_)
                | Op::PullBranch(_)
                | Op::PushBranch(_)
                | Op::PushTo { .. }
                | Op::MergeBranch(_)
                | Op::MergeBase { .. }
                | Op::Fetch
                | Op::Config(
                    ConfigOp::FetchRemote(_)
                        | ConfigOp::PruneRemote(_)
                        | ConfigOp::AddRemote(..)
                        | ConfigOp::EditRemote(..)
                        | ConfigOp::RemoveRemote(_)
                )
                | Op::ApplyStash(_)
                | Op::PopStash(_)
                | Op::DropStash(_)
                | Op::StashBranch { .. }
                | Op::StartRebase { .. }
                | Op::ContinueRebase
                | Op::AbortRebase
        )
    }

    fn is_branch_op(&self) -> bool {
        matches!(
            self,
            Op::Switch(_)
                | Op::CreateBranch { .. }
                | Op::StashBranch { .. }
                | Op::StashAndSwitch(_)
                | Op::MigrateAndSwitch(_)
                | Op::ForceSwitch(_)
        )
    }

    /// Runs git, and with it the repository's hooks and config programs.
    fn writes(&self) -> bool {
        !matches!(self, Op::Status)
    }
}

fn block(name: String, source: Source) -> RepoBlock {
    RepoBlock {
        name,
        repo: source.repo,
        root: source.root,
        folder: source.folder,
        trusted: source.trusted,
        worktree: source.worktree,
        auto_expand: source.expanded.is_none(),
        stale: false,
        status: None,
        refs: Vec::new(),
        expanded: source.expanded.unwrap_or(false),
        draft: None,
        message_draft: None,
        busy: false,
        running: None,
        error: None,
    }
}

impl GitPanel {
    pub fn new(sources: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = unique_names(sources.iter().map(|s| s.name.as_str()));
        let repos = sources
            .into_iter()
            .zip(names)
            .map(|(source, name)| block(name, source))
            .collect::<Vec<_>>();
        let mut panel = Self {
            repos,
            view: ChangeView::default(),
            selected: None,
            changes_open: true,
            collapsed: HashSet::new(),
            menu: None,
            generation: 0,
            subscriptions: Vec::new(),
            draft_agent: Err(coris_agent::drafts::DraftAgentError::NoAgent.to_string()),
        };
        // The commit field of an open block is made when its status (and
        // with it the branch the placeholder names) arrives.
        for ix in 0..panel.repos.len() {
            panel.run(ix, Op::Status, window, cx);
        }
        panel
    }

    /// The panel over the design's repositories (Part A).
    #[cfg(test)]
    pub fn sample(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources = sample::REPOS
            .iter()
            .map(|repo| {
                Source::trusted(
                    repo.name,
                    Arc::new(SampleRepository::new(repo)),
                    repo.expanded,
                )
            })
            .collect();
        let mut panel = Self::new(sources, window, cx);
        let (repo, path) = sample::SELECTED_CHANGE;
        if let Some(id) = sample::REPOS.iter().position(|r| r.name == repo) {
            let change = sample::REPOS[id].changes.iter().find(|c| c.path == path);
            if let Some(change) = change {
                let change = FileChange::new(change.path, change.kind, change.staged);
                panel.selected = Some((id, change.path.clone(), coris_git::group(&change)));
            }
        }
        panel
    }

    /// Changed paths across repositories, a path in two groups counted once
    /// (the Changes tab's chip).
    pub fn changed_paths(&self) -> usize {
        self.repos
            .iter()
            .filter_map(|block| block.status.as_ref())
            .map(|status| {
                status
                    .changes
                    .iter()
                    .map(|c| &c.path)
                    .collect::<HashSet<_>>()
                    .len()
            })
            .sum()
    }

    /// Shows `sources` instead of the current repositories, after the
    /// workspace's folders changed. A repository shown before keeps its
    /// commit message and whether it is open.
    pub fn set_sources(
        &mut self,
        sources: Vec<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = unique_names(sources.iter().map(|s| s.name.as_str()));
        let mut old: Vec<RepoBlock> = std::mem::take(&mut self.repos);
        self.repos = sources
            .into_iter()
            .zip(names)
            .map(|(source, name)| {
                let kept = old
                    .iter()
                    .position(|b| b.root == source.root)
                    .map(|ix| old.swap_remove(ix));
                let mut new = block(name, source);
                if let Some(kept) = kept {
                    new.expanded = kept.expanded;
                    new.auto_expand = kept.auto_expand;
                    new.status = kept.status;
                    new.draft = kept.draft;
                }
                new
            })
            .collect();
        self.generation += 1;
        self.selected = None;
        for ix in 0..self.repos.len() {
            self.run(ix, Op::Status, window, cx);
        }
        cx.notify();
    }

    /// A directory changed on disk: reads the status again for each block
    /// whose working tree or `.git` directory holds it (FR-010).
    pub fn on_dir_changed(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.repos.len() {
            if dir.starts_with(&self.repos[ix].root) {
                self.reload_status(ix, window, cx);
            }
        }
    }

    /// Reads every block's status again, without its refs (window focus).
    pub fn reload_all_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.repos.len() {
            self.reload_status(ix, window, cx);
        }
    }

    /// Nobody asked for this read, so no progress shows (`042`).
    fn reload_status(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        if block.busy {
            block.stale = true;
        } else {
            self.run(ix, Op::Status, window, cx);
            self.repos[ix].running = None;
        }
    }

    /// The sparkle, Again, or Git › Draft Commit Message (`031` US1): reads
    /// what the agent needs off the main thread, then asks the shell to
    /// draft. Stops the draft that runs. A folder that is not trusted asks
    /// first.
    pub fn draft_message(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.repos.get(ix) else {
            return;
        };
        if block.message_draft.as_ref().is_some_and(|d| d.running()) {
            self.stop_message_draft(ix, cx);
            return;
        }
        if self.draft_disabled(ix).is_some() {
            return;
        }
        let Ok((agent, name)) = self.draft_agent.clone() else {
            return;
        };
        if !block.trusted {
            self.trust_then_draft(ix, window, cx);
            return;
        }
        self.ensure_draft(ix, window, cx);
        let block = &mut self.repos[ix];
        let before = block
            .draft
            .as_ref()
            .map(|d| d.read(cx).value().to_string())
            .unwrap_or_default();
        match &mut block.message_draft {
            Some(draft) => draft.again(&name, 0, true),
            None => {
                block.message_draft = Some(coris_agent::drafts::CommitDraft::start(
                    &name, &before, 0, true,
                ))
            }
        }
        cx.notify();
        let repo = block.repo.clone();
        let root = block.root.clone();
        let generation = self.generation;
        let task = cx
            .background_executor()
            .spawn(async move { repo.commit_draft_input(coris_agent::drafts::DIFF_LIMIT) });
        cx.spawn_in(window, async move |this, cx| {
            let source = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                let Some(draft) = this
                    .repos
                    .get_mut(ix)
                    .and_then(|b| b.message_draft.as_mut())
                else {
                    return;
                };
                if !draft.running() {
                    return;
                }
                match source {
                    Ok(source) => {
                        draft.count = source.paths.len();
                        draft.staged = source.staged;
                        let prompt = coris_agent::drafts::commit_prompt(&source);
                        cx.emit(DraftMessage {
                            root,
                            agent,
                            prompt,
                        });
                    }
                    Err(error) => this.draft_ended(&root, Err(error.to_string()), window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Pushes `branch` of the repository at `root` to `remote` for a pull
    /// request, through the trust check and the failure dialog of every
    /// call; [`PushedTo`] tells how it ended. `false` when no block has
    /// that root.
    pub fn push_to(
        &mut self,
        root: &Path,
        remote: String,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.repos.iter().position(|b| b.root == root) else {
            return false;
        };
        self.run(ix, Op::PushTo { remote, branch }, window, cx);
        true
    }

    /// Git › Create Pull Request… (`031` US2.1): the root and current
    /// branch of the selected row's repository, else the first one; `Err`
    /// says why there is none.
    pub fn pull_request_head(&self) -> Result<(PathBuf, String), String> {
        let ix = self.selected.as_ref().map_or(0, |(repo, _, _)| *repo);
        let block = self.repos.get(ix).ok_or("No repository is open")?;
        let status = block
            .status
            .as_ref()
            .ok_or("The repository is still being read")?;
        let has_remote = block.repo.remotes().is_ok_and(|r| !r.is_empty());
        let head = coris_agent::drafts::pull_request_target(&status.head, has_remote)?;
        Ok((block.root.clone(), head))
    }

    /// Git › Draft Commit Message (`031` T010): drafts in the block of the
    /// selected row, else the first block with changes, and focuses its
    /// field; `Err` says why nothing can be drafted.
    pub fn draft_from_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ix = self
            .selected
            .as_ref()
            .map(|(repo, _, _)| *repo)
            .or_else(|| {
                self.repos
                    .iter()
                    .position(|b| b.status.as_ref().is_some_and(|s| s.dirty()))
            })
            .ok_or("No repository with changes")?;
        if let Some(reason) = self.draft_disabled(ix) {
            return Err(reason);
        }
        self.repos[ix].expanded = true;
        self.ensure_draft(ix, window, cx);
        if let Some(field) = &self.repos[ix].draft {
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        if !self.repos[ix]
            .message_draft
            .as_ref()
            .is_some_and(|d| d.running())
        {
            self.draft_message(ix, window, cx);
        }
        cx.notify();
        Ok(())
    }

    /// Why block `ix` cannot draft its message (US1.1); `None` when it can.
    pub fn draft_disabled(&self, ix: usize) -> Option<String> {
        let block = self.repos.get(ix)?;
        if block.message_draft.as_ref().is_some_and(|d| d.running()) {
            return None;
        }
        if !block.status.as_ref().is_some_and(|s| s.dirty()) {
            return Some("No changes".into());
        }
        self.draft_agent.as_ref().err().cloned()
    }

    fn stop_message_draft(&mut self, ix: usize, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        if let Some(draft) = &mut block.message_draft {
            draft.stop();
            cx.emit(StopDraft(block.root.clone()));
            cx.notify();
        }
    }

    /// The draft's reply so far, into the commit field of the repository at
    /// `root`.
    pub fn draft_text(
        &mut self,
        root: &Path,
        reply: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.repos.iter_mut().find(|b| b.root == root) else {
            return;
        };
        let Some(text) = block.message_draft.as_mut().and_then(|d| d.stream(reply)) else {
            return;
        };
        if let Some(field) = block.draft.clone() {
            field.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        cx.notify();
    }

    /// The draft's end: its message, or the text from before and the reason
    /// (US1.8).
    pub fn draft_ended(
        &mut self,
        root: &Path,
        outcome: Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.repos.iter_mut().find(|b| b.root == root) else {
            return;
        };
        let Some(draft) = block.message_draft.as_mut() else {
            return;
        };
        let text = match outcome {
            Ok(reply) => draft.finish(&reply),
            Err(reason) => draft.fail(&reason),
        };
        if let (Some(text), Some(field)) = (text, block.draft.clone()) {
            field.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        cx.notify();
    }

    /// Undo: the text from before the draft, and no draft line (US1.6).
    fn undo_message_draft(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        let Some(draft) = block.message_draft.take() else {
            return;
        };
        if let Some(field) = block.draft.clone() {
            field.update(cx, |field, cx| field.set_value(draft.before, window, cx));
        }
        cx.notify();
    }

    /// The commit field changed: the user's typing stops a running draft,
    /// and clearing the field drops the draft's line (US1.5, US1.9).
    fn message_changed(&mut self, ix: usize, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        let (Some(field), Some(draft)) = (&block.draft, &mut block.message_draft) else {
            return;
        };
        let value = field.read(cx).value().to_string();
        if value == draft.text {
            return;
        }
        if draft.user_edit(&value) {
            cx.emit(StopDraft(block.root.clone()));
        }
        if value.trim().is_empty() {
            block.message_draft = None;
        }
        cx.notify();
    }

    /// The warning dialog before the first draft in a folder that is not
    /// trusted (spec Edge Cases): "Trust and continue" trusts it and drafts.
    fn trust_then_draft(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let then: dialog::Action = Rc::new(move |window, cx| {
            this.update(cx, |this, cx| this.draft_message(ix, window, cx))
                .ok();
        });
        let root = self.repos[ix].root.clone();
        self.with_trust(&root, then, window, cx);
    }

    /// Runs `then` once the folder of the repository at `root` is trusted,
    /// asking first when it is not (`004` FR-019), always after the
    /// current update. `false` when no block
    /// has that root.
    pub fn with_trust(
        &mut self,
        root: &Path,
        then: dialog::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(block) = self.repos.iter().find(|b| b.root == root) else {
            return false;
        };
        // Deferred: the caller may be inside an update of what `then` uses.
        if block.trusted {
            window.defer(cx, move |window, cx| then(window, cx));
            return true;
        }
        let folder = block.folder.clone();
        let generation = self.generation;
        let this = cx.entity().downgrade();
        let on_confirm: dialog::Action = Rc::new(move |window, cx| {
            let folder = folder.clone();
            let trusted = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return false;
                }
                for block in &mut this.repos {
                    if block.folder == folder {
                        block.trusted = true;
                    }
                }
                cx.emit(TrustFolder(folder));
                true
            });
            if trusted.unwrap_or(false) {
                then(window, cx);
            }
        });
        dialog::trust_git(block.name.clone().into(), on_confirm, window, cx);
        true
    }

    fn run(&mut self, ix: usize, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.repos.get_mut(ix) else {
            return;
        };
        if block.busy {
            return;
        }
        if op.writes() && !block.trusted {
            self.ask_trust(ix, op, window, cx);
            return;
        }
        let block = &mut self.repos[ix];
        block.busy = true;
        block.running = Some(Running::of(&op));
        block.stale = false;
        block.error = None;
        cx.notify();
        let repo = block.repo.clone();
        let generation = self.generation;
        let task_op = op.clone();
        let task = cx.background_executor().spawn(async move {
            let rebase = task_op.apply_rebase(&*repo);
            let applied = match &rebase {
                Some(result) => result.clone().map(|_| false),
                None => task_op.apply(&*repo),
            };
            let conflicts = matches!(applied, Ok(true));
            Outcome {
                rebase,
                result: applied.map(drop),
                conflicts,
                status: repo.status(),
                refs: task_op.reloads_refs().then(|| {
                    let mut refs = repo.refs(RefKind::Branch).unwrap_or_default();
                    refs.extend(repo.refs(RefKind::Remote).unwrap_or_default());
                    refs
                }),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation == generation {
                    this.finish(ix, op, outcome, window, cx)
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish(
        &mut self,
        ix: usize,
        op: Op,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let block = &mut self.repos[ix];
        block.busy = false;
        block.running = None;
        // A failed call leaves the files as they were, but the status read
        // after it is still the truth.
        if let Ok(status) = outcome.status.clone() {
            if std::mem::take(&mut block.auto_expand) && !status.changes.is_empty() {
                block.expanded = true;
            }
            block.status = Some(status);
        }
        if block.expanded {
            self.ensure_draft(ix, window, cx);
        }
        let block = &mut self.repos[ix];
        if let Some(refs) = outcome.refs {
            block.refs = refs;
        }
        let error = outcome.result.err().or_else(|| outcome.status.err());
        match error {
            None => {
                if matches!(op, Op::Commit(_)) {
                    block.message_draft = None;
                    if let Some(draft) = &block.draft {
                        draft.update(cx, |draft, cx| draft.set_value("", window, cx));
                    }
                }
            }
            Some(error) => {
                block.error = Some(error.clone());
                let branch = block
                    .status
                    .as_ref()
                    .map(|s| s.head.label().to_owned())
                    .unwrap_or_default();
                // A status read that fails on its own (the folder went away)
                // shows in the block; only the user's own calls open a dialog.
                if op.writes() {
                    match (&op, &error) {
                        (Op::Switch(choice), GitError::WouldOverwrite { files }) => {
                            self.ask_switch(ix, choice.clone(), files.clone(), window, cx)
                        }
                        (Op::DeleteBranch { name, .. }, GitError::NotFullyMerged(_)) => {
                            self.ask_force_delete(ix, name.clone(), window, cx)
                        }
                        // The picker shows it under its field.
                        (Op::CreateBranch { .. } | Op::StashBranch { .. }, _) => {}
                        // The rebase screen reads the list again.
                        (Op::StartRebase { .. }, GitError::HeadMoved) => {}
                        _ => {
                            let report = failure(&op, &error, &branch, self.retry(ix, cx));
                            dialog::failure(report, window, cx);
                        }
                    }
                }
            }
        }
        if let Op::MergeBase { branch, .. } = &op
            && self.repos[ix].error.is_none()
        {
            let conflicted = self.first_conflict(ix);
            match conflicted.filter(|_| outcome.conflicts) {
                Some(path) => cx.emit(OpenMerge { repo: ix, path }),
                None => crate::toast::show(
                    crate::toast::Toast::note(format!("{branch} was merged without conflicts"))
                        .detail("Push it to update the pull request."),
                    window,
                    cx,
                ),
            }
        } else if outcome.conflicts {
            crate::toast::show(
                crate::toast::Toast::note(if op.is_stash_op() {
                    "Stash applied with conflicts"
                } else {
                    "Changes migrated with conflicts"
                })
                .detail("Resolve them in Merge Changes; the stash was kept."),
                window,
                cx,
            );
        }
        if op.is_branch_op() {
            let create_error = match (&op, &self.repos[ix].error) {
                (Op::CreateBranch { .. }, Some(error)) => Some(error.to_string()),
                (Op::StashBranch { .. }, Some(GitError::StashMoved)) => {
                    Some(stash_moved().to_owned())
                }
                (Op::StashBranch { .. }, Some(error)) => Some(error.to_string()),
                _ => None,
            };
            cx.emit(BranchOpFinished {
                repo: ix,
                create_error,
            });
        }
        if let Some(result) = outcome.rebase {
            cx.emit(RebaseFinished { repo: ix, result });
        }
        if let Op::PushTo { branch, .. } = &op {
            cx.emit(PushedTo {
                root: self.repos[ix].root.clone(),
                branch: branch.clone(),
                ok: self.repos[ix].error.is_none(),
            });
        }
        cx.emit(StatusChanged(ix));
        if self.repos[ix].stale {
            self.reload_status(ix, window, cx);
        }
        cx.notify();
    }

    /// The four choices after git refused a switch over local changes.
    fn ask_switch(
        &mut self,
        ix: usize,
        choice: BranchChoice,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let action = |make: fn(BranchChoice) -> Op| -> dialog::Action {
            let (this, choice) = (this.clone(), choice.clone());
            Rc::new(move |window, cx| {
                let op = make(choice.clone());
                this.update(cx, |this, cx| this.run(ix, op, window, cx))
                    .ok();
            })
        };
        dialog::switch_refused(
            dialog::SwitchRefused {
                branch: choice.name.clone().into(),
                files: files.iter().map(|f| path_id(f).into()).collect(),
                on_stash: action(Op::StashAndSwitch),
                on_migrate: action(Op::MigrateAndSwitch),
                on_force: action(Op::ForceSwitch),
            },
            window,
            cx,
        );
    }

    /// `git branch -d` refused an unmerged branch: Force Delete runs `-D`.
    fn ask_force_delete(
        &mut self,
        ix: usize,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        let branch = name.clone();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("{name} is not fully merged. Delete it anyway?").into(),
                names: Vec::new(),
                consequence: "Its commits that no other branch holds can be lost.".into(),
                confirm: "Force Delete".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let op = Op::DeleteBranch {
                        name: branch.clone(),
                        force: true,
                    };
                    this.update(cx, |this, cx| this.run(ix, op, window, cx))
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// A hunk call from a diff tab: it shares the trust check, the busy
    /// state, the error dialog and the reload of every other write.
    pub(crate) fn run_hunk(
        &mut self,
        ix: usize,
        kind: HunkOp,
        diff: FileDiff,
        hunk: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match kind {
            HunkOp::Stage => Op::StageHunk(diff, hunk),
            HunkOp::Unstage => Op::UnstageHunk(diff, hunk),
            HunkOp::Discard => Op::DiscardHunk(diff, hunk),
        };
        self.run(ix, op, window, cx);
    }

    /// Checkout, Cherry-pick or Revert from the graph's action bar.
    pub(crate) fn run_commit_op(
        &mut self,
        ix: usize,
        kind: CommitOp,
        id: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match kind {
            CommitOp::Checkout => Op::CheckoutCommit(id),
            CommitOp::CherryPick => Op::CherryPick(id),
            CommitOp::Revert => Op::RevertCommit(id),
            CommitOp::Tag { name, message } => Op::AddTag { id, name, message },
            CommitOp::Merge => Op::Merge(id),
            CommitOp::Reset(mode) => Op::Reset(id, mode),
            CommitOp::Drop => Op::DropCommit(id),
        };
        self.run(ix, op, window, cx);
    }

    /// A write from the graph's branch menu.
    pub(crate) fn run_ref_op(
        &mut self,
        ix: usize,
        kind: RefOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match kind {
            RefOp::Rename { old, new } => Op::RenameBranch { old, new },
            RefOp::Delete(name) => Op::DeleteBranch { name, force: false },
            RefOp::DeleteRemote(name) => Op::DeleteRemoteBranch(name),
            RefOp::Push(name) => Op::PushBranch(name),
            RefOp::Merge(name) => Op::MergeBranch(name),
            RefOp::Pull(name) => Op::PullBranch(name),
        };
        self.run(ix, op, window, cx);
    }

    /// The first file of block `ix` that is in conflict.
    fn first_conflict(&self, ix: usize) -> Option<PathBuf> {
        let status = self.repos.get(ix)?.status.as_ref()?;
        let conflicted = |c: &&FileChange| c.kind == ChangeKind::Conflicted;
        status
            .changes
            .iter()
            .find(conflicted)
            .map(|c| c.path.clone())
    }

    /// Whether the base of a pull request can be merged at `root`; none
    /// where the panel has no repository.
    pub(crate) fn base_merge(&self, root: &Path) -> Option<BaseMerge> {
        let ix = self.repos.iter().position(|b| b.root == root)?;
        let status = self.repos[ix].status.as_ref();
        let changed = |c: &FileChange| c.kind != ChangeKind::Untracked;
        Some(if self.first_conflict(ix).is_some() {
            BaseMerge::Conflicts
        } else if status.is_some_and(|s| s.changes.iter().any(changed)) {
            BaseMerge::Changed
        } else {
            BaseMerge::Clean
        })
    }

    /// The merge editor for the conflicts of the repository at `root`.
    /// `false` when there are none yet.
    pub(crate) fn open_conflicts(&mut self, root: &Path, cx: &mut Context<Self>) -> bool {
        let repo = self.repos.iter().position(|b| b.root == root);
        let open = repo.and_then(|repo| {
            let path = self.first_conflict(repo)?;
            Some(OpenMerge { repo, path })
        });
        let found = open.is_some();
        open.into_iter().for_each(|open| cx.emit(open));
        found
    }

    /// Merges the base of a pull request into the branch at `root`, once the
    /// user agreed, and opens what conflicts.
    pub(crate) fn merge_base(
        &mut self,
        root: &Path,
        remote: String,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.repos.iter().position(|b| b.root == root) {
            self.run(ix, Op::MergeBase { remote, branch }, window, cx);
        }
    }

    /// Create Archive, into the file the save dialog gave. `false` while the
    /// repository at `root` is busy, as it is when the window has just got
    /// its focus back from that dialog: the caller tries again.
    pub(crate) fn run_archive(
        &mut self,
        root: &Path,
        id: CommitId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.repos.iter().position(|b| b.root == root) else {
            return true;
        };
        if self.repos[ix].busy {
            return false;
        }
        self.run(ix, Op::Archive { id, path }, window, cx);
        true
    }

    /// Complete Merge (`032`): stages the written file, with the trust
    /// check, busy state, error dialog and reload of every other write.
    pub(crate) fn run_stage(
        &mut self,
        ix: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(ix, Op::Stage(path), window, cx);
    }

    /// Unstage Changes from a diff tab's menu (`041`).
    pub(crate) fn run_unstage(
        &mut self,
        ix: usize,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(ix, Op::Unstage(path), window, cx);
    }

    /// Start, Continue or Abort from the rebase screen. The result comes
    /// back as [`RebaseFinished`].
    pub(crate) fn run_rebase(
        &mut self,
        ix: usize,
        kind: RebaseOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match kind {
            RebaseOp::Start(plan, todo) => Op::StartRebase { plan, todo },
            RebaseOp::Continue => Op::ContinueRebase,
            RebaseOp::Abort => Op::AbortRebase,
        };
        self.run(ix, op, window, cx);
    }

    /// A Settings → Git call for block `ix` (`026`).
    pub(crate) fn run_config(
        &mut self,
        ix: usize,
        op: ConfigOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(ix, Op::Config(op), window, cx);
    }

    /// Fetch from the graph's toolbar: every remote of block `ix`.
    pub(crate) fn run_fetch(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.run(ix, Op::Fetch, window, cx);
    }

    /// A switch or create asked for by the branch picker.
    pub(crate) fn run_branch(
        &mut self,
        ix: usize,
        op: BranchOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match op {
            BranchOp::Switch(choice) => Op::Switch(choice),
            BranchOp::Create { name, start } => Op::CreateBranch { name, start },
            BranchOp::FromStash { name, stash } => Op::StashBranch { stash, name },
        };
        self.run(ix, op, window, cx);
    }

    /// Stash All Changes or Stash Staged, with the message typed in the
    /// prompt (`None` or blank: git's "WIP on …").
    pub(crate) fn run_stash(
        &mut self,
        ix: usize,
        scope: StashScope,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(ix, Op::Stash { scope, message }, window, cx);
    }

    /// Apply, Pop or Drop of a stash from the graph's stash menu.
    pub(crate) fn run_stash_op(
        &mut self,
        ix: usize,
        kind: StashOp,
        stash: StashRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let op = match kind {
            StashOp::Apply => Op::ApplyStash(stash),
            StashOp::Pop => Op::PopStash(stash),
            StashOp::Drop => Op::DropStash(stash),
        };
        self.run(ix, op, window, cx);
    }

    /// The warning dialog before the first write in a folder that is not
    /// trusted: "Trust and continue" trusts it and runs `op`.
    fn ask_trust(&mut self, ix: usize, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        let block = &self.repos[ix];
        let folder = block.folder.clone();
        let generation = self.generation;
        let this = cx.entity().downgrade();
        let on_confirm: dialog::Action = Rc::new(move |window, cx| {
            let (folder, op) = (folder.clone(), op.clone());
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                for block in &mut this.repos {
                    if block.folder == folder {
                        block.trusted = true;
                    }
                }
                cx.emit(TrustFolder(folder));
                this.run(ix, op, window, cx);
            })
            .ok();
        });
        dialog::trust_git(block.name.clone().into(), on_confirm, window, cx);
    }

    /// "Pull and retry" after a rejected push: Sync again.
    fn retry(&self, ix: usize, cx: &mut Context<Self>) -> dialog::Action {
        let this = cx.entity().downgrade();
        Rc::new(move |window, cx| {
            this.update(cx, |this, cx| this.run(ix, Op::Sync, window, cx))
                .ok();
        })
    }

    fn ensure_draft(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        if block.draft.is_some() {
            return;
        }
        let branch = block
            .status
            .as_ref()
            .map(|s| s.head.label().to_owned())
            .unwrap_or_default();
        let draft = cx.new(|cx| {
            // Multi-line: Enter breaks the line, so a drafted body keeps
            // its lines; Ctrl+Enter commits.
            TextareaState::new(window, cx)
                .placeholder(format!("Message ({COMMIT_HINT} to commit on \"{branch}\")"))
                .auto_grow(1, 8)
        });
        // Inputs that take Ctrl+Enter themselves report it as a secondary Enter.
        self.subscriptions.push(cx.subscribe_in(
            &draft,
            window,
            move |this, draft, event: &InputEvent, window, cx| {
                let Some(ix) = this
                    .repos
                    .iter()
                    .position(|b| b.draft.as_ref() == Some(draft))
                else {
                    return;
                };
                match event {
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.commit(ix, window, cx),
                    InputEvent::Change => this.message_changed(ix, cx),
                    _ => {}
                }
            },
        ));
        block.draft = Some(draft);
    }

    fn is_open(&self, ix: usize, group: Group, dir: &str) -> bool {
        let root = self.repos[ix].root.clone();
        !self.collapsed.contains(&(root, group, dir.to_owned()))
    }

    /// Folds or unfolds a group (`dir` empty) or a tree directory.
    fn toggle_collapsed(&mut self, ix: usize, group: Group, dir: String, cx: &mut Context<Self>) {
        let key = (self.repos[ix].root.clone(), group, dir);
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    fn toggle_repo(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.repos[ix].expanded = !self.repos[ix].expanded;
        if self.repos[ix].expanded {
            self.ensure_draft(ix, window, cx);
        }
        cx.notify();
    }

    /// Reads every repository's status and refs again (Refresh).
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.repos.len() {
            self.run(ix, Op::Status, window, cx);
        }
    }

    fn set_view(&mut self, view: ChangeView, cx: &mut Context<Self>) {
        self.view = view;
        cx.notify();
    }

    fn select(&mut self, id: RepoId, path: PathBuf, group: Group, cx: &mut Context<Self>) {
        self.selected = Some((id, path, group));
        cx.notify();
    }

    fn discard(&mut self, ix: usize, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let name = file_name(&path);
        let this = cx.entity().downgrade();
        let on_confirm = Rc::new(move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.run(ix, Op::Discard(path.clone()), window, cx)
            })
            .ok();
        });
        dialog::destructive(
            Destructive {
                typed: None,
                title: "Discard changes in 1 file?".into(),
                names: vec![name.into()],
                consequence: "goes back to the last commit. This can't be undone.".into(),
                confirm: "Discard 1 file".into(),
                on_confirm,
            },
            window,
            cx,
        );
    }

    /// Discard All Changes, or a folder's Discard Changes (`under`): asks
    /// first, naming every file of the Changes group it reaches.
    fn discard_all(
        &mut self,
        ix: usize,
        under: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(status) = &self.repos[ix].status else {
            return;
        };
        let names: Vec<SharedString> = status
            .changes
            .iter()
            .filter(|c| coris_git::group(c) == Group::Unstaged)
            .filter(|c| under.as_ref().is_none_or(|dir| c.path.starts_with(dir)))
            .map(|c| file_name(&c.path).into())
            .collect();
        if names.is_empty() {
            return;
        }
        let count = names.len();
        let files = if count == 1 { "file" } else { "files" };
        let this = cx.entity().downgrade();
        let on_confirm = Rc::new(move |window: &mut Window, cx: &mut App| {
            let op = under.clone().map_or(Op::DiscardAll, Op::Discard);
            this.update(cx, |this, cx| this.run(ix, op, window, cx))
                .ok();
        });
        dialog::destructive(
            Destructive {
                typed: None,
                title: format!("Discard changes in {count} {files}?").into(),
                names,
                consequence:
                    "go back to the last commit; new files are deleted. This can't be undone."
                        .into(),
                confirm: format!("Discard {count} {files}").into(),
                on_confirm,
            },
            window,
            cx,
        );
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn run_more_item(
        &mut self,
        ix: usize,
        item: MoreItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(cx);
        match item {
            MoreItem::Pull => self.run(ix, Op::Pull, window, cx),
            MoreItem::Push => {
                let head = self.repos[ix].status.as_ref().map(|s| s.head.clone());
                if let Some(coris_git::Head::Branch { name, .. }) = head {
                    self.run(ix, Op::PushBranch(name), window, cx);
                }
            }
            MoreItem::Fetch => self.run(ix, Op::Fetch, window, cx),
            MoreItem::Checkout => cx.emit(OpenBranchPicker(ix)),
            MoreItem::StageAll => self.run(ix, Op::StageAll, window, cx),
            MoreItem::UnstageAll => self.run(ix, Op::UnstageAll, window, cx),
            MoreItem::DiscardAll => self.discard_all(ix, None, window, cx),
            MoreItem::Stash => cx.emit(OpenStashPrompt {
                repo: ix,
                scope: StashScope::All,
            }),
        }
    }

    /// The Commit button and Ctrl+Enter: commits the trimmed message when
    /// something is staged and nothing conflicts; an empty message focuses
    /// the field instead.
    fn commit(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &self.repos[ix];
        let Some(status) = &block.status else {
            return;
        };
        if !matches!(
            coris_git::commit_action(status, None),
            CommitAction::Commit { .. }
        ) {
            return;
        }
        let Some(draft) = block.draft.clone() else {
            return;
        };
        let message = draft.read(cx).value().trim().to_owned();
        if message.is_empty() {
            draft.update(cx, |draft, cx| draft.focus(window, cx));
            return;
        }
        self.run(ix, Op::Commit(message), window, cx);
    }

    /// The status bar's Sync Changes, or Publish Branch for a branch with no
    /// upstream (`067`).
    pub(crate) fn sync(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let op = match self.repos[ix].status.as_ref().map(|s| &s.head) {
            Some(coris_git::Head::Branch {
                name,
                upstream: None,
            }) => Op::PushBranch(name.clone()),
            _ => Op::Sync,
        };
        self.run(ix, op, window, cx);
    }

    /// The primary button: Commit, or for a clean branch Publish Branch or
    /// Sync Changes, as VS Code's action button (`039`).
    fn primary(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &self.repos[ix];
        let Some(status) = &block.status else {
            return;
        };
        match (
            coris_git::commit_action(status, sync_counts(block)),
            &status.head,
        ) {
            (CommitAction::Publish, coris_git::Head::Branch { name, .. }) => {
                let op = Op::PushBranch(name.clone());
                self.run(ix, op, window, cx)
            }
            (CommitAction::Sync { .. }, _) => self.run(ix, Op::Sync, window, cx),
            _ => self.commit(ix, window, cx),
        }
    }

    fn on_commit(&mut self, _: &Commit, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.repos.iter().position(|block| {
            block
                .draft
                .as_ref()
                .is_some_and(|d| d.focus_handle(cx).is_focused(window))
        });
        if let Some(ix) = focused {
            self.commit(ix, window, cx);
        }
    }
}

/// The tooltip of a disabled Sync, or `None` when Sync can run.
pub fn sync_tooltip(status: &RepoStatus) -> Option<&'static str> {
    match &status.head {
        coris_git::Head::Detached { .. } => Some("Not on a branch"),
        coris_git::Head::Branch { upstream: None, .. } => Some("No upstream branch"),
        coris_git::Head::Branch { .. } => None,
    }
}

/// Folder names, the second and later of a shared name suffixed `-2`, `-3` ….
pub(crate) fn unique_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    names
        .map(|name| {
            let count = seen.iter().filter(|n| **n == name).count();
            seen.push(name);
            if count == 0 {
                name.to_owned()
            } else {
                format!("{name}-{}", count + 1)
            }
        })
        .collect()
}

/// What a call on a stash that moved says.
fn stash_moved() -> &'static str {
    "The stash list changed. Refresh and try again."
}

/// The error dialog for a failed call: what failed, what to do next.
fn failure(op: &Op, error: &GitError, branch: &str, retry: dialog::Action) -> Failure {
    let details: SharedString = error.to_string().into();
    let rejected = matches!(op, Op::Sync | Op::PushBranch(_) | Op::PushTo { .. })
        && matches!(error, GitError::Command(out) if out.contains("[rejected]"));
    let branch = match op {
        Op::PushBranch(name) | Op::PushTo { branch: name, .. } => name.as_str(),
        _ => branch,
    };
    let title = match op {
        _ if rejected => "Push was rejected",
        Op::Sync if *error == GitError::Conflict => "Sync stopped on conflicts",
        Op::Pull | Op::PullBranch(_) if *error == GitError::Conflict => "Pull stopped on conflicts",
        Op::Status => "Could not read the repository",
        Op::Stage(_) => "Stage failed",
        Op::Unstage(_) => "Unstage failed",
        Op::StageAll => "Stage all failed",
        Op::UnstageAll => "Unstage all failed",
        Op::Discard(_) => "Discard failed",
        Op::DiscardAll => "Discard all failed",
        Op::Stash { .. } => "Stash failed",
        Op::Commit(_) => "Commit failed",
        Op::Sync => "Sync failed",
        Op::Pull | Op::PullBranch(_) => "Pull failed",
        Op::StageHunk(..) => "Couldn\u{2019}t stage the hunk",
        Op::UnstageHunk(..) => "Couldn\u{2019}t unstage the hunk",
        Op::DiscardHunk(..) => "Couldn\u{2019}t discard the hunk",
        Op::CreateBranch { .. } => "Couldn\u{2019}t create the branch",
        Op::CheckoutCommit(_) => "Couldn\u{2019}t check out the commit",
        Op::CherryPick(_) => "Couldn\u{2019}t cherry-pick the commit",
        Op::RevertCommit(_) => "Couldn\u{2019}t revert the commit",
        Op::AddTag { .. } => "Couldn\u{2019}t add the tag",
        Op::Merge(_) => "Couldn\u{2019}t merge the commit",
        Op::Reset(..) => "Couldn\u{2019}t reset the branch",
        Op::DropCommit(_) => "Couldn\u{2019}t drop the commit",
        Op::RenameBranch { .. } => "Couldn\u{2019}t rename the branch",
        Op::DeleteRemoteBranch(_) => "Couldn\u{2019}t delete the remote branch",
        Op::Archive { .. } => "Couldn\u{2019}t create the archive",
        Op::DeleteBranch { .. } => "Couldn\u{2019}t delete the branch",
        Op::PushBranch(_) | Op::PushTo { .. } => "Couldn\u{2019}t push the branch",
        Op::MergeBranch(_) | Op::MergeBase { .. } => "Couldn\u{2019}t merge the branch",
        Op::Fetch => "Fetch failed",
        Op::ApplyStash(_) => "Could not apply the stash",
        Op::PopStash(_) => "Could not pop the stash",
        Op::DropStash(_) => "Could not drop the stash",
        Op::StashBranch { .. } => "Could not create the branch",
        Op::StartRebase { .. } => "Rebase did not start",
        Op::ContinueRebase => "Rebase did not continue",
        Op::AbortRebase => "Abort failed",
        Op::Config(ConfigOp::SetIdentity(..)) => "Couldn\u{2019}t save the user details",
        Op::Config(ConfigOp::AddRemote(_)) => "Couldn\u{2019}t add the remote",
        Op::Config(ConfigOp::EditRemote(..)) => "Couldn\u{2019}t change the remote",
        Op::Config(ConfigOp::RemoveRemote(_)) => "Couldn\u{2019}t delete the remote",
        Op::Config(ConfigOp::FetchRemote(_)) => "Fetch failed",
        Op::Config(ConfigOp::PruneRemote(_)) => "Prune failed",
        Op::Switch(_) | Op::StashAndSwitch(_) | Op::MigrateAndSwitch(_) | Op::ForceSwitch(_) => {
            "Couldn\u{2019}t switch branch"
        }
    };
    let message = match error {
        _ if rejected => {
            format!("The remote has commits that {branch} does not. Pull first, then push again.")
        }
        GitError::Conflict => "Resolve the files under Merge Changes, then commit.".to_owned(),
        GitError::GitMissing => {
            "Install git and make sure it is on PATH, then try again.".to_owned()
        }
        GitError::NothingToCommit => "Stage a change first, then commit.".to_owned(),
        GitError::MergeConflict(_) if matches!(op, Op::DropCommit(_)) => {
            "Replaying the later commits stopped on conflicts and was undone. Nothing changed."
                .to_owned()
        }
        GitError::MergeConflict(_) => {
            "The merge stopped on conflicts and was undone. Nothing changed.".to_owned()
        }
        GitError::StashMoved => stash_moved().to_owned(),
        GitError::Command(said) if matches!(op, Op::MergeBase { .. }) && !said.contains('\n') => {
            said.clone()
        }
        GitError::AlreadyMerged if matches!(op, Op::MergeBranch(_)) => {
            format!("{branch} already contains that branch. Nothing was merged.")
        }
        GitError::AlreadyMerged => {
            format!("{branch} already contains this commit. Nothing was merged.")
        }
        _ => "Git stopped with the output below. Fix the cause, then try again.".to_owned(),
    };
    Failure {
        title: title.into(),
        message: message.into(),
        details,
        next: (rejected && matches!(op, Op::Sync))
            .then(|| (SharedString::from("Pull and retry"), retry)),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// A path as element ids spell it: `/` on every platform.
pub(crate) fn path_id(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn group_slug(group: Group) -> &'static str {
    match group {
        Group::Merge => "merge",
        Group::Staged => "staged",
        Group::Unstaged => "changes",
    }
}

impl GitPanel {
    /// The change of the file at `path` as this panel shows it, from the
    /// repository that holds it most closely (`012` US3).
    pub fn change_of(&self, path: &Path) -> Option<ChangeKind> {
        let canonical = std::fs::canonicalize(path).ok();
        let paths = std::iter::once(path).chain(canonical.as_deref());
        paths
            .filter_map(|p| {
                self.repos
                    .iter()
                    .filter_map(|r| Some((r, p.strip_prefix(&r.root).ok()?)))
                    .max_by_key(|(r, _)| r.root.components().count())
            })
            .find_map(|(repo, rel)| repo.status.as_ref()?.kind_of(rel))
    }
}

pub(crate) fn kind_color(kind: ChangeKind) -> u32 {
    match kind {
        ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Renamed => theme::SUCCESS,
        ChangeKind::Modified | ChangeKind::Conflicted => theme::WARNING,
        ChangeKind::Deleted => theme::DANGER,
    }
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// A 22 px square button with an icon or a glyph, and its label as tooltip.
pub(crate) fn icon_button(
    element_id: ElementId,
    label: impl Into<SharedString>,
    content: impl IntoElement,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(element_id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .text_color(color(theme::MUTED))
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::BORDER_STRONG)))
        .role(Role::Button)
        .aria_label(label.clone())
        .child(content)
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}

fn small_icon(name: Codicon, token: u32) -> impl IntoElement {
    codicon(name, theme::ICON_SIZE_SMALL, token)
}

/// The hover group of a change row: its actions show while it is hovered.
const CHANGE_ROW: &str = "change-row";
/// The hover group of a group header (Changes, Staged Changes).
const GROUP_ROW: &str = "group-row";

/// Why a drawn control does nothing yet.
const NOT_YET: &str = "not available yet";

/// Commits behind and ahead of the upstream, when the branch list knows them.
pub(crate) fn sync_counts(block: &RepoBlock) -> Option<(usize, usize)> {
    block
        .refs
        .iter()
        .find(|r| r.kind == RefKind::Branch && r.current && r.detail.upstream.is_some())
        .map(|r| (r.detail.behind, r.detail.ahead))
}

impl GitPanel {
    fn render_block(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let block = &self.repos[ix];
        let name = block.name.clone();
        // VS Code's progress bar under the header while a call runs (`042`).
        let header = div()
            .relative()
            .child(self.render_header(ix, cx))
            .when(block.running.is_some(), |header| {
                header.child(crate::widgets::progress_bar("repo-progress", cx))
            });
        let mut out = div().flex().flex_col().child(header);
        // As in VS Code, an open block always has its commit field; the
        // groups show only when something changed.
        if block.expanded
            && let Some(status) = &block.status
        {
            out = out.child(self.render_commit(ix, status, cx));
            if !status.dirty() {
                return out;
            }
            // Rows under a closed group header or directory are skipped.
            let mut current = Group::Unstaged;
            let mut group_open = true;
            // The depth of the folded directory whose rows are being skipped.
            let mut folded: Option<u8> = None;
            for row in coris_git::rows(&status.changes, self.view) {
                let open = match &row {
                    Row::GroupHeader { group, .. } => {
                        current = *group;
                        group_open = self.is_open(ix, *group, "");
                        folded = None;
                        group_open
                    }
                    Row::Dir { path, depth, .. } => {
                        if !group_open || folded.is_some_and(|d| *depth > d) {
                            continue;
                        }
                        folded = None;
                        let open = self.is_open(ix, current, path);
                        if !open {
                            folded = Some(*depth);
                        }
                        open
                    }
                    Row::File { depth, .. } => {
                        if !group_open || folded.is_some_and(|d| *depth > d) {
                            continue;
                        }
                        folded = None;
                        true
                    }
                };
                out = out.child(self.render_row(ix, &name, row, current, open, cx));
            }
        }
        out
    }

    fn render_header(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let block = &self.repos[ix];
        let name = &block.name;
        let status = block.status.as_ref();
        let open = block.expanded;
        let paths = status
            .map(|s| {
                s.changes
                    .iter()
                    .map(|c| &c.path)
                    .collect::<HashSet<_>>()
                    .len()
            })
            .unwrap_or_default();
        let toggle =
            div()
                .id(id(format!("repo-toggle-{name}")))
                .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
                // A long name gives way with the branch instead of pushing
                // it under the buttons.
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_5))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(name.clone())
                .aria_expanded(open)
                .child(sidebar::twisty(Some(open)))
                .child(small_icon(
                    if block.worktree {
                        Codicon::Worktree
                    } else {
                        Codicon::Repo
                    },
                    theme::MUTED,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.toggle_repo(ix, window, cx)
                }))
                .test_support();
        let mut header = div()
            .id(id(format!("repo-{name}")))
            .h(theme::room(theme::REPO_HEADER_HEIGHT, theme::TEXT_BASE))
            .flex_shrink_0()
            .pl(size(theme::SPACE_4))
            .pr(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_BASE))
            .whitespace_nowrap()
            .child(toggle)
            .when(!open && paths > 0, |this| {
                this.child(sidebar::badge(paths.to_string()))
            })
            .child(div().flex_1().min_w(size(theme::SPACE_6)));
        let Some(status) = status else {
            return header.test_support();
        };
        let branch = format!(
            "{}{}",
            status.head.label(),
            if status.dirty() { "*" } else { "" }
        );
        header = header.child(
            div()
                .id(id(format!("branch-{name}")))
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(size(3.))
                .text_color(color(theme::MUTED))
                .aria_label(branch.clone())
                .child(codicon(
                    Codicon::GitBranch,
                    theme::BRANCH_ICON_SIZE,
                    theme::MUTED,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(Fonts::mono(cx))
                        .text_size(theme::code(theme::TEXT_BRANCH))
                        .child(branch),
                )
                .cursor_pointer()
                .role(Role::Button)
                .hover(|style| style.bg(color(theme::BORDER_STRONG)))
                .tooltip(|window, cx| Tooltip::new("Switch branch").build(window, cx))
                .on_click(
                    cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(OpenBranchPicker(ix))),
                )
                .test_support(),
        );
        let reason = sync_tooltip(status);
        let counts = sync_counts(block);
        let syncing = block.running == Some(Running::Sync);
        let glyph = codicon(Codicon::Sync, theme::BRANCH_ICON_SIZE, theme::MUTED);
        let glyph = if syncing {
            crate::widgets::spinning(glyph, "sync-spinner")
        } else {
            glyph.into_any_element()
        };
        let sync = div()
            .id(id(format!("sync-{name}")))
            .h(theme::room(theme::ICON_BUTTON_SIZE_SMALL, theme::TEXT_XS))
            .px(size(3.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(3.))
            .rounded(size(theme::RADIUS_CHIP))
            .text_size(theme::text(theme::TEXT_XS))
            .text_color(color(theme::MUTED))
            .role(Role::Button)
            .aria_label(match counts {
                _ if syncing => "Synchronizing Changes\u{2026}".to_owned(),
                Some((behind, ahead)) => {
                    format!("Synchronize Changes, {behind} behind, {ahead} ahead")
                }
                None => "Synchronize Changes".to_owned(),
            })
            .child(glyph)
            .when_some(counts, |this, (behind, ahead)| {
                this.child(format!("{behind}\u{2193} {ahead}\u{2191}"))
            })
            .tooltip(move |window, cx| {
                let label = if syncing {
                    "Synchronizing Changes\u{2026}"
                } else {
                    reason.unwrap_or("Synchronize Changes")
                };
                Tooltip::new(label).build(window, cx)
            });
        let sync = match reason {
            // Running: the spinner shows it; another click would be dropped.
            None if syncing => sync.cursor_default(),
            None => sync
                .cursor_pointer()
                .hover(|style| style.bg(color(theme::BORDER_STRONG)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run(ix, Op::Sync, window, cx)
                })),
            Some(reason) => sync
                .opacity(theme::DISABLED_OPACITY)
                .aria_description(reason),
        };
        let can_commit = !block.busy
            && matches!(
                coris_git::commit_action(status, None),
                CommitAction::Commit { .. }
            );
        let commit = sidebar::action(format!("repo-commit-{name}"), "Commit", Codicon::Check);
        let commit = if can_commit {
            commit.on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.commit(ix, window, cx)),
            )
        } else {
            commit.opacity(theme::DISABLED_OPACITY).cursor_default()
        };
        header
            .child(sync.test_support().a11y_disabled(reason.is_some()))
            .child(commit.test_support().a11y_disabled(!can_commit))
            .child(
                sidebar::action(format!("graph-{name}"), "View Git Graph", Codicon::Graph)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(OpenGraph(ix))))
                    .test_support(),
            )
            .child(
                sidebar::action(format!("more-{name}"), "More Actions", Codicon::Ellipsis)
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.menu = Some((ix, event.position()));
                        cx.notify();
                    }))
                    .test_support(),
            )
            .test_support()
    }

    fn render_commit(
        &self,
        ix: usize,
        status: &RepoStatus,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let block = &self.repos[ix];
        let name = &block.name;
        let action = coris_git::commit_action(status, sync_counts(block));
        let glyph = match action {
            CommitAction::Publish => Codicon::CloudUpload,
            CommitAction::Sync { .. } => Codicon::Sync,
            _ => Codicon::Check,
        };
        // While a call runs the button waits; its own call spins in it
        // and says what it does (`042`).
        let enabled = action.enabled() && !block.busy;
        let running = match &block.running {
            Some(Running::Commit) => Some("Committing\u{2026}".to_owned()),
            Some(Running::Push(_)) if action == CommitAction::Publish => {
                Some("Publishing Branch\u{2026}".to_owned())
            }
            Some(other) => other.remote_label(),
            None => None,
        };
        let label = running.clone().unwrap_or_else(|| action.label());
        let glyph = match running {
            Some(_) => crate::widgets::spinning(
                codicon(
                    Codicon::Loading,
                    theme::ICON_SIZE_SMALL,
                    theme::BUTTON_FOREGROUND,
                ),
                "commit-spinner",
            ),
            None => small_icon(glyph, theme::BUTTON_FOREGROUND).into_any_element(),
        };
        let mut field = div()
            .id(id(format!("commit-field-{name}")))
            .min_h(size(theme::CONTROL_HEIGHT))
            .pl(size(theme::SPACE_8))
            .pr(size(theme::SPACE_6))
            .flex()
            .items_start()
            .gap(size(theme::SPACE_6))
            .rounded(size(theme::RADIUS_CHIP))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::SUNKEN));
        // Inside the 1 px border.
        let row = size(theme::CONTROL_HEIGHT - 2.);
        if let Some(draft) = &block.draft {
            // The first line sits in the middle of the 28 high field; more
            // lines grow it downwards.
            field = field.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(row)
                    .flex()
                    .items_center()
                    .child(
                        Textarea::new(draft)
                            .appearance(false)
                            .px_0()
                            .with_size(gpui_kit::component::Size::XSmall)
                            .text_size(theme::text(theme::TEXT_TAB)),
                    ),
            );
        }
        // The sparkle drafts the message; while a draft runs it is Stop
        // (`031` US1.1, US1.4).
        let drafting = block.message_draft.as_ref().is_some_and(|d| d.running());
        let disabled = self.draft_disabled(ix);
        let (ask_label, ask_glyph) = match (&disabled, drafting) {
            (_, true) => (
                "Stop".to_owned(),
                small_icon(Codicon::DebugStop, theme::AGENT).into_any_element(),
            ),
            (Some(reason), false) => (
                reason.clone(),
                small_icon(Codicon::Sparkle, theme::AGENT).into_any_element(),
            ),
            (None, false) => (
                "Draft commit message".to_owned(),
                small_icon(Codicon::Sparkle, theme::AGENT).into_any_element(),
            ),
        };
        let ask = icon_button(id(format!("commit-ai-{name}")), ask_label, ask_glyph);
        let ask = if disabled.is_none() {
            ask.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.draft_message(ix, window, cx)
            }))
        } else {
            ask.opacity(theme::DISABLED_OPACITY).cursor_default()
        };
        let field = field
            .child(
                div()
                    .h(row)
                    .flex()
                    .items_center()
                    .child(ask.test_support().a11y_disabled(disabled.is_some())),
            )
            .test_support();
        let line = block
            .message_draft
            .as_ref()
            .filter(|d| !d.running())
            .map(|d| self.draft_line(ix, name, d, cx));
        let button = div()
            .h(size(theme::FIELD_HEIGHT))
            .flex()
            .rounded(size(theme::RADIUS_CHIP))
            .overflow_hidden()
            .bg(color(theme::BUTTON_BACKGROUND))
            .text_color(color(theme::BUTTON_FOREGROUND))
            .text_size(theme::text(theme::TEXT_TAB))
            .font_weight(FontWeight::MEDIUM)
            .when(!enabled, |this| this.opacity(theme::DISABLED_OPACITY))
            .child(
                div()
                    .id(id(format!("commit-{name}")))
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(size(theme::SPACE_6))
                    .when(enabled, |this| {
                        this.cursor_pointer()
                            .hover(|s| s.bg(color(theme::BUTTON_HOVER)))
                    })
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .child(glyph)
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.primary(ix, window, cx)
                    }))
                    .test_support()
                    .a11y_disabled(!enabled),
            )
            .child(
                div()
                    .id(id(format!("commit-more-{name}")))
                    .w(size(theme::FIELD_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_l_1()
                    .border_color(color(theme::PANEL))
                    .child(codicon(
                        Codicon::ChevronDown,
                        theme::TREE_CHEVRON_SIZE,
                        theme::BUTTON_FOREGROUND,
                    ))
                    .tooltip(|window, cx| Tooltip::new("More commit actions").build(window, cx))
                    .test_support(),
            );
        div()
            .pt(size(theme::SPACE_4))
            .pr(size(theme::SPACE_8))
            .pb(size(theme::SPACE_6))
            .pl(size(theme::GIT_GROUP_INSET))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(field)
            .children(line)
            .child(button)
    }

    /// The line under the commit field: who drafted it and from what, with
    /// Undo · Again, or why the draft failed, with Again (US1.6, US1.8).
    fn draft_line(
        &self,
        ix: usize,
        name: &str,
        draft: &coris_agent::drafts::CommitDraft,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let failed = matches!(draft.state, coris_agent::drafts::DraftState::Failed(_));
        let link = |id_text: String, label: &'static str| {
            div()
                .id(id(id_text))
                .text_color(color(theme::MUTED))
                .cursor_pointer()
                .hover(|s| s.text_color(color(theme::FOREGROUND)))
                .role(Role::Button)
                .aria_label(label)
                .child(label)
        };
        div()
            .id(id(format!("commit-draft-line-{name}")))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .id(id(format!("commit-draft-text-{name}")))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color(if failed { theme::DANGER } else { theme::SUBTLE }))
                    .child(draft.line())
                    .test_support(),
            )
            .when(!failed, |line| {
                line.child(
                    link(format!("commit-draft-undo-{name}"), "Undo")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.undo_message_draft(ix, window, cx)
                        }))
                        .test_support(),
                )
                .child(div().text_color(color(theme::MUTED)).child("\u{b7}"))
            })
            .child(
                link(format!("commit-draft-again-{name}"), "Again")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.draft_message(ix, window, cx)
                    }))
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }

    /// `group` is the group the row is in; `open` tells whether a header or
    /// directory row shows its rows.
    fn render_row(
        &self,
        ix: usize,
        name: &str,
        row: Row,
        group: Group,
        open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = || {
            div()
                .h(theme::room(theme::ROW_HEIGHT_COMPACT, theme::TEXT_BASE))
                .flex_shrink_0()
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .text_size(theme::text(theme::TEXT_BASE))
                .whitespace_nowrap()
        };
        match row {
            Row::GroupHeader { group, count } => {
                let title = if group == Group::Merge {
                    theme::WARNING
                } else {
                    theme::FOREGROUND_BRIGHT
                };
                compact()
                    .id(id(format!("group-{name}-{}", group_slug(group))))
                    .pl(size(theme::GIT_GROUP_INSET))
                    .group(GROUP_ROW)
                    .role(Role::Heading)
                    .aria_label(format!("{} {count}", group.title()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_collapsed(ix, group, String::new(), cx)
                    }))
                    .child(sidebar::twisty(Some(open)))
                    .child(div().text_color(color(title)).child(group.title()))
                    .child(div().flex_1())
                    .child(
                        // A press on an action does not fold the group.
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(self.group_actions(ix, name, group, cx)),
                    )
                    .child(sidebar::badge(count.to_string()))
                    .test_support()
                    .into_any_element()
            }
            Row::Dir { label, path, depth } => {
                let last = label.rsplit(" / ").next().unwrap_or(&label).to_owned();
                let actions = self.dir_actions(ix, name, group, &path, cx);
                let key = path;
                compact()
                    .id(id(format!("dir-{name}-{}-{label}", group_slug(group))))
                    .pl(size(inset(depth, true, false)))
                    .text_color(color(theme::MUTED))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .role(Role::TreeItem)
                    .aria_label(label.clone())
                    .group(CHANGE_ROW)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_collapsed(ix, group, key.clone(), cx)
                    }))
                    .child(sidebar::twisty(Some(open)))
                    .child(icons::material(icons::folder_icon(&last, open)))
                    .child(div().min_w_0().truncate().child(label))
                    .child(div().flex_1())
                    .child(actions)
                    // A folder holding changes: a dot in the letters' column.
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(size(theme::CHANGE_STATUS_WIDTH))
                            .flex()
                            .justify_end()
                            .child(crate::widgets::dot(theme::MUTED, theme::DOT_SIZE)),
                    )
                    .test_support()
                    .into_any_element()
            }
            Row::File {
                change,
                group,
                depth,
                hint,
            } => self.render_file(ix, name, change, group, depth, hint, compact(), cx),
        }
    }

    /// The actions of a group header, shown while the pointer is on it, as in
    /// VS Code: stash, view the changes, discard or unstage, stage.
    fn group_actions(
        &self,
        ix: usize,
        name: &str,
        group: Group,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let actions = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .opacity(0.)
            .group_hover(GROUP_ROW, |style| style.opacity(1.));
        match group {
            Group::Merge => actions,
            Group::Unstaged => actions
                .child(
                    sidebar::action(
                        format!("stash-all-{name}"),
                        "Stash All Changes",
                        Codicon::GitStash,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(OpenStashPrompt {
                            repo: ix,
                            scope: StashScope::All,
                        })
                    }))
                    .test_support(),
                )
                .child(
                    sidebar::action(
                        format!("view-changes-{name}"),
                        "View Changes",
                        Codicon::DiffMultiple,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(OpenDiff {
                            repo: ix,
                            path: None,
                            side: DiffSide::Unstaged,
                        })
                    }))
                    .test_support(),
                )
                .child(
                    sidebar::action(
                        format!("discard-all-{name}"),
                        "Discard All Changes",
                        Codicon::Discard,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.discard_all(ix, None, window, cx)
                    }))
                    .test_support(),
                )
                .child(
                    sidebar::action(
                        format!("stage-all-{name}"),
                        "Stage All Changes",
                        Codicon::Add,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(ix, Op::StageAll, window, cx)
                    }))
                    .test_support(),
                ),
            Group::Staged => actions
                .child(
                    sidebar::action(
                        format!("stash-staged-{name}"),
                        "Stash Staged",
                        Codicon::GitStash,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(OpenStashPrompt {
                            repo: ix,
                            scope: StashScope::Staged,
                        })
                    }))
                    .test_support(),
                )
                .child(
                    sidebar::action(
                        format!("view-staged-{name}"),
                        "View Staged Changes",
                        Codicon::DiffMultiple,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(OpenDiff {
                            repo: ix,
                            path: None,
                            side: DiffSide::Staged,
                        })
                    }))
                    .test_support(),
                )
                .child(
                    sidebar::action(
                        format!("unstage-all-{name}"),
                        "Unstage All Changes",
                        Codicon::Remove,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(ix, Op::UnstageAll, window, cx)
                    }))
                    .test_support(),
                ),
        }
    }

    /// A folder's actions in tree view, shown while the pointer is on it:
    /// Discard Changes and Stage Changes under Changes, Unstage Changes
    /// under Staged Changes, for every file below it.
    fn dir_actions(
        &self,
        ix: usize,
        name: &str,
        group: Group,
        dir: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let path: PathBuf = dir.split('/').collect();
        let slug = format!("{name}-{dir}");
        let button = |element: &str, label: &'static str, glyph: Codicon| {
            icon_button(
                id(format!("{element}-dir-{slug}")),
                label,
                small_icon(glyph, theme::MUTED),
            )
        };
        let actions = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .opacity(0.)
            .group_hover(CHANGE_ROW, |style| style.opacity(1.));
        match group {
            Group::Merge => actions,
            Group::Unstaged => {
                let target = path.clone();
                actions
                    .child(
                        button("discard", "Discard Changes", Codicon::Discard)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.discard_all(ix, Some(target.clone()), window, cx);
                            }))
                            .test_support(),
                    )
                    .child(
                        button("stage", "Stage Changes", Codicon::Add)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.run(ix, Op::Stage(path.clone()), window, cx);
                            }))
                            .test_support(),
                    )
            }
            Group::Staged => actions.child(
                button("unstage", "Unstage Changes", Codicon::Remove)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.run(ix, Op::Unstage(path.clone()), window, cx);
                    }))
                    .test_support(),
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_file(
        &self,
        ix: usize,
        name: &str,
        change: FileChange,
        group: Group,
        depth: u8,
        hint: Option<String>,
        row: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = change.path.clone();
        let path_text = path_id(&path);
        let file = file_name(&path);
        let token = kind_color(change.kind);
        let selected = self
            .selected
            .as_ref()
            .is_some_and(|(r, p, g)| *r == ix && *p == path && *g == group);
        let row = row
            .id(id(format!("file-{name}-{}-{path_text}", group_slug(group))))
            .pl(size(inset(depth, self.view == ChangeView::Tree, true)))
            .cursor_pointer()
            .role(Role::ListItem)
            .aria_label(file.clone())
            .aria_selected(selected)
            .when_some(hint.clone(), |this, hint| this.aria_description(hint))
            .map(|this| {
                if selected {
                    this.bg(color(theme::SELECTED))
                } else {
                    this.hover(|style| style.bg(color(theme::ELEVATED)))
                }
            })
            .child(icons::material(icons::file_icon(&file)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(token))
                    .child(file.clone()),
            )
            .when_some(hint, |this, hint| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(hint),
                )
            })
            .child(div().flex_1());
        // Open file, Discard (Changes only) and the row's action show while
        // the pointer is on the row; at rest only the status letter shows.
        let open_path = self.repos[ix].root.join(&path);
        let mut actions = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .opacity(0.)
            .group_hover(CHANGE_ROW, |style| style.opacity(1.))
            .child(
                icon_button(
                    id(format!("open-{name}-{path_text}")),
                    "Open file",
                    small_icon(Codicon::GoToFile, theme::MUTED),
                )
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(OpenFile(open_path.clone()));
                }))
                .test_support(),
            );
        if group == Group::Unstaged {
            let target = path.clone();
            actions = actions.child(
                icon_button(
                    id(format!("discard-{name}-{path_text}")),
                    "Discard changes",
                    small_icon(Codicon::Discard, theme::MUTED),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.discard(ix, target.clone(), window, cx);
                }))
                .test_support(),
            );
        }
        let (element, label, glyph) = match group {
            Group::Unstaged => ("stage", format!("Stage {file}"), Some(Codicon::Add)),
            Group::Staged => ("unstage", format!("Unstage {file}"), Some(Codicon::Remove)),
            Group::Merge => ("resolve", format!("Resolve {file}"), None),
        };
        let content = match glyph {
            Some(glyph) => small_icon(glyph, theme::MUTED).into_any_element(),
            None => div()
                .text_size(theme::text(theme::TEXT_INPUT))
                .child("\u{2197}")
                .into_any_element(),
        };
        let target = path.clone();
        let action = icon_button(id(format!("{element}-{name}-{path_text}")), label, content)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let path = target.clone();
                match group {
                    Group::Unstaged => this.run(ix, Op::Stage(path), window, cx),
                    Group::Staged => this.run(ix, Op::Unstage(path), window, cx),
                    Group::Merge => cx.emit(OpenMerge { repo: ix, path }),
                }
            }))
            .test_support();
        row.group(CHANGE_ROW)
            .child(actions.child(action))
            .child(
                div()
                    .flex_shrink_0()
                    .w(size(theme::CHANGE_STATUS_WIDTH))
                    .flex()
                    .justify_end()
                    .text_color(color(token))
                    .child(coris_git::status_letter(change.kind).to_string()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.select(ix, path.clone(), group, cx);
                // A Merge Changes row opens the merge editor (`032` FR-001).
                if group == Group::Merge {
                    cx.emit(OpenMerge {
                        repo: ix,
                        path: path.clone(),
                    });
                } else if let Some(side) = DiffSide::from_group(group) {
                    cx.emit(OpenDiff {
                        repo: ix,
                        path: Some(path.clone()),
                        side,
                    });
                }
            }))
            .test_support()
            .into_any_element()
    }

    /// A repository's More Actions menu at the pointer, over a backdrop
    /// that closes it. Every entry waits while a call runs for the block.
    fn render_menu(&self, ix: usize, at: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let block = &self.repos[ix];
        let mut list = div()
            .id("repo-menu")
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(theme::text(theme::TEXT_BASE))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)));
        for (n, group) in MoreItem::GROUPS.into_iter().enumerate() {
            if n > 0 {
                list = list.child(workspace_menu::separator());
            }
            for &item in group {
                let enabled = !block.busy && block.status.as_ref().is_some_and(|s| item.enabled(s));
                list = list.child(workspace_menu::item(
                    item.id(),
                    item.label(),
                    enabled,
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run_more_item(ix, item, window, cx)
                    }),
                ));
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("repo-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_menu(cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| this.close_menu(cx)),
                    )
                    .test_support(),
            )
            .child(deferred(anchored().position(at).child(list.test_support())))
            .into_any_element()
    }

    fn title_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut actions = Vec::new();
        for (view, element, label, glyph) in [
            (
                ChangeView::List,
                "view-list",
                "View as List",
                Codicon::ListFlat,
            ),
            (
                ChangeView::Tree,
                "view-tree",
                "View as Tree",
                Codicon::ListTree,
            ),
        ] {
            let token = if self.view == view {
                theme::PRIMARY
            } else {
                theme::MUTED
            };
            actions.push(
                icon_button(element.into(), label, small_icon(glyph, token))
                    .aria_selected(self.view == view)
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.set_view(view, cx)),
                    )
                    .test_support()
                    .into_any_element(),
            );
        }
        actions.push(
            sidebar::action("git-refresh", "Refresh", Codicon::Refresh)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.refresh(window, cx)))
                .test_support()
                .into_any_element(),
        );
        actions.push(
            sidebar::disabled_action(
                "git-more",
                "Views and More Actions",
                Codicon::Ellipsis,
                NOT_YET,
            )
            .into_any_element(),
        );
        actions
    }
}

/// Where a change row starts: depth 0 under its group, 1 under a directory.
/// Where a row's content starts. In tree view each level of depth is one
/// twisty further right, and a file leaves the room a folder keeps for its
/// twisty, so a file's icon lines up with its sibling folders' icons.
fn inset(depth: u8, tree: bool, file: bool) -> f32 {
    if !tree {
        return theme::CHANGE_ROW_INSET;
    }
    theme::CHANGE_ROW_INSET
        + theme::TREE_TWISTY_SIZE * f32::from(depth)
        + if file { theme::TREE_TWISTY_SIZE } else { 0. }
}

impl Render for GitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = self.title_actions(cx);
        let changes = self.changes_open.then(|| {
            let mut changes = div()
                .id("git-changes")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for ix in 0..self.repos.len() {
                changes = changes.child(self.render_block(ix, cx));
            }
            changes.test_support()
        });
        let open = self.changes_open;
        let menu = self
            .menu
            .filter(|(ix, _)| *ix < self.repos.len())
            .map(|(ix, at)| self.render_menu(ix, at, cx));
        div()
            .id("changes-view")
            .relative()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::on_commit))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(sidebar::title_row("Source Control", actions))
            .child(
                sidebar::section_header("git-section-changes", "Changes", open)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.changes_open = !this.changes_open;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .children(changes)
            .when(!open, |this| this.child(div().flex_1()))
            .children(menu)
            .test_support()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use coris_git::Head;
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, WindowHandle, px};

    use super::*;

    pub(crate) type Opened = (WindowHandle<Root>, Entity<GitPanel>);

    /// Opens the panel alone, as wide as the right sidebar.
    fn open_with(
        cx: &mut TestAppContext,
        build: impl FnOnce(&mut Window, &mut Context<GitPanel>) -> GitPanel + 'static,
    ) -> Opened {
        crate::tests::setup(cx);
        let mut panel = None;
        let window = cx.open_window(
            gpui_kit::size(px(theme::RIGHT_SIDEBAR_WIDTH), px(theme::WINDOW_HEIGHT)),
            |window, cx| {
                let view = cx.new(|cx| build(window, cx));
                panel = Some(view.clone());
                Root::new(view, window, cx)
            },
        );
        cx.run_until_parked();
        (window, panel.expect("the window ran its builder"))
    }

    pub(crate) fn open_sample(cx: &mut TestAppContext) -> Opened {
        open_with(cx, GitPanel::sample)
    }

    fn open_repo(cx: &mut TestAppContext, name: &str, repo: Arc<SampleRepository>) -> Opened {
        let name = name.to_owned();
        open_with(cx, move |window, cx| {
            GitPanel::new(vec![Source::trusted(&name, repo, true)], window, cx)
        })
    }

    fn status(head: Head, changes: Vec<FileChange>) -> Arc<SampleRepository> {
        Arc::new(SampleRepository::from_status(RepoStatus {
            head,
            changes,
            rebase: None,
        }))
    }

    fn branch(upstream: Option<&str>) -> Head {
        Head::Branch {
            name: "topic".into(),
            upstream: upstream.map(str::to_owned),
        }
    }

    /// Renders a frame, then runs `f` in the window.
    pub(crate) fn with<R>(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        })
        .unwrap()
    }

    /// Clicks, lets the git call finish, and renders the result.
    pub(crate) fn click(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) {
        let id = id.to_owned();
        with(cx, window, |window, cx| window.click(id, cx));
        cx.run_until_parked();
    }

    pub(crate) fn present(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> bool {
        let id = id.to_owned();
        with(cx, window, |window, _| window.try_find(id).is_some())
    }

    fn height(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, window, |window, _| window.find(id).bounds().size.height)
    }

    pub(crate) fn label(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> String {
        let id = id.to_owned();
        with(cx, window, |window, _| {
            window.find(id).label().unwrap_or_default().to_owned()
        })
    }

    fn draft(
        cx: &mut TestAppContext,
        panel: &Entity<GitPanel>,
        ix: usize,
    ) -> Entity<TextareaState> {
        cx.update(|cx| {
            panel.read(cx).repos[ix]
                .draft
                .clone()
                .expect("the block is open")
        })
    }

    fn type_message(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        draft: &Entity<TextareaState>,
        text: &str,
    ) {
        let draft = draft.clone();
        let text = text.to_owned();
        with(cx, window, move |window, cx| {
            draft.update(cx, |draft, cx| draft.set_value(text, window, cx))
        });
    }

    #[gpui_kit::test]
    fn parts_have_the_designed_sizes(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert_eq!(
            height(cx, window, "repo-api"),
            px(theme::REPO_HEADER_HEIGHT)
        );
        assert_eq!(
            height(cx, window, "group-api-staged"),
            px(theme::ROW_HEIGHT_COMPACT)
        );
        assert_eq!(
            height(cx, window, "file-api-changes-src/models.rs"),
            px(theme::ROW_HEIGHT_COMPACT)
        );
        assert_eq!(
            height(cx, window, "commit-field-api"),
            px(theme::CONTROL_HEIGHT)
        );
        assert_eq!(height(cx, window, "commit-api"), px(theme::FIELD_HEIGHT));
    }

    /// `024-graph-stashes-tags`: the Repositories section is gone, and the
    /// Changes section reaches the bottom of the panel (FR-003).
    #[gpui_kit::test]
    fn changes_fill_the_panel_without_the_repositories_section(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert!(!present(cx, window, "git-refs"));
        assert!(!present(cx, window, "git-section-refs"));
        let bottom = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, window, move |window, _| {
                window.find(id).bounds().bottom()
            })
        };
        assert_eq!(bottom(cx, "git-changes"), bottom(cx, "changes-view"));
    }

    #[gpui_kit::test]
    fn blocks_collapse_and_empty_repositories_say_so(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        assert_eq!(cx.update(|cx| panel.read(cx).changed_paths()), 7);
        assert!(present(cx, window, "file-api-changes-src/models.rs"));
        click(cx, window, "repo-toggle-api");
        assert!(!present(cx, window, "file-api-changes-src/models.rs"));
        assert!(!present(cx, window, "commit-field-api"));
        click(cx, window, "repo-toggle-api");
        assert!(present(cx, window, "file-api-changes-src/models.rs"));

        // web starts closed, as in the design.
        assert!(!present(cx, window, "commit-field-web"));
        click(cx, window, "repo-toggle-web");
        assert!(present(
            cx,
            window,
            "file-web-changes-src/cart/total.test.ts"
        ));

        // infra has no changes: no toolbar; opening it shows the commit
        // field and no groups, as in VS Code.
        assert!(!present(cx, window, "stage-all-infra"));
        click(cx, window, "repo-toggle-infra");
        assert!(present(cx, window, "commit-field-infra"));
        assert!(!present(cx, window, "group-infra-changes"));
        click(cx, window, "repo-toggle-infra");
        assert!(!present(cx, window, "commit-field-infra"));
    }

    #[gpui_kit::test]
    fn a_failed_call_opens_the_error_dialog_and_changes_nothing(cx: &mut TestAppContext) {
        let repo = Arc::new(SampleRepository::new(&sample::REPOS[0]));
        let (window, panel) = open_repo(cx, "api", repo.clone());
        let draft = draft(cx, &panel, 0);
        type_message(cx, window, &draft, "Refund orders");
        repo.set_failing(true);

        click(cx, window, "stage-api-tests/refund.rs");
        assert!(present(cx, window, "dialog"));
        assert!(present(cx, window, "dialog-details"));
        assert!(cx.update(|cx| panel.read(cx).repos[0].error.is_some()));

        click(cx, window, "dialog-cancel");
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, "file-api-changes-tests/refund.rs"));
        assert!(!present(cx, window, "file-api-staged-tests/refund.rs"));
        assert_eq!(cx.update(|cx| draft.read(cx).value()), "Refund orders");
    }

    /// `057` FR-002: the drafted message keeps its subject and body lines.
    #[gpui_kit::test]
    fn a_filled_message_keeps_its_lines(cx: &mut TestAppContext) {
        let repo = Arc::new(SampleRepository::new(&sample::REPOS[0]));
        let (window, panel) = open_repo(cx, "api", repo);
        let root = cx.update(|cx| panel.read(cx).repos[0].root.clone());
        let message = "feat: refund orders\n\n- add the refund call\n- test it";
        let p = panel.clone();
        with(cx, window, move |window, cx| {
            p.update(cx, |panel, cx| {
                panel.repos[0].message_draft =
                    Some(coris_agent::drafts::CommitDraft::start("Fake", "", 1, true));
                panel.draft_ended(&root, Ok(message.to_owned()), window, cx)
            })
        });
        let draft = draft(cx, &panel, 0);
        assert_eq!(cx.update(|cx| draft.read(cx).value()), message);
    }

    #[gpui_kit::test]
    fn sync_is_disabled_without_an_upstream(cx: &mut TestAppContext) {
        let change = || vec![FileChange::new("a.rs", ChangeKind::Modified, false)];
        let local = status(branch(None), change());
        let (window, _) = open_repo(cx, "x", local.clone());
        let sync = with(cx, window, |window, _| window.find("sync-x"));
        assert_eq!(sync.disabled(), Some(true));
        assert_eq!(sync.description(), Some("No upstream branch"));
        click(cx, window, "sync-x");
        assert_eq!(local.sync_count(), 0);
        assert!(!present(cx, window, "dialog"));

        let detached = status(
            Head::Detached {
                short_id: "abc1234".into(),
            },
            change(),
        );
        let (window, _) = open_repo(cx, "y", detached.clone());
        let sync = with(cx, window, |window, _| window.find("sync-y"));
        assert_eq!(sync.disabled(), Some(true));
        assert_eq!(sync.description(), Some("Not on a branch"));
        assert_eq!(label(cx, window, "repo-toggle-y"), "y");

        let tracking = status(branch(Some("origin/topic")), change());
        let (window, _) = open_repo(cx, "z", tracking.clone());
        click(cx, window, "sync-z");
        assert_eq!(tracking.sync_count(), 1);
    }

    #[gpui_kit::test]
    fn stage_and_unstage_move_files_between_groups(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 2");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 3");
        assert_eq!(
            label(cx, window, "stage-api-src/models.rs"),
            "Stage models.rs"
        );

        click(cx, window, "stage-api-src/models.rs");
        assert!(present(cx, window, "file-api-staged-src/models.rs"));
        assert!(!present(cx, window, "file-api-changes-src/models.rs"));
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 3");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 2");

        click(cx, window, "unstage-api-src/models.rs");
        assert!(present(cx, window, "file-api-changes-src/models.rs"));
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 2");

        click(cx, window, "stage-all-api");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 0");
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 5");
        assert_eq!(label(cx, window, "group-api-merge"), "Merge Changes 1");
        assert!(present(cx, window, "file-api-merge-src/routes/mod.rs"));
    }

    /// A folder of the tree view stages, unstages and discards every file
    /// below it; Discard asks first.
    #[gpui_kit::test]
    fn folders_stage_unstage_and_discard_their_files(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert_eq!(label(cx, window, "stage-dir-api-src"), "Stage Changes");
        // Staged Changes holds `src / routes`; it only unstages.
        assert!(present(cx, window, "unstage-dir-api-src/routes"));
        assert!(!present(cx, window, "discard-dir-api-src/routes"));

        click(cx, window, "unstage-dir-api-src/routes");
        assert!(!present(cx, window, "group-api-staged"));
        assert!(present(cx, window, "file-api-changes-src/routes/orders.rs"));
        assert!(present(
            cx,
            window,
            "file-api-changes-src/routes/payments.rs"
        ));

        click(cx, window, "stage-dir-api-src");
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 3");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 2");
        // The conflicted file below it stays in Merge Changes.
        assert!(present(cx, window, "file-api-merge-src/routes/mod.rs"));

        click(cx, window, "discard-dir-api-tests");
        assert!(present(cx, window, "dialog"));
        click(cx, window, "dialog-confirm");
        assert!(!present(cx, window, "file-api-changes-tests/refund.rs"));
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 1");
    }

    #[gpui_kit::test]
    fn a_file_staged_and_modified_again_is_in_both_groups(cx: &mut TestAppContext) {
        let repo = status(
            branch(None),
            vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("a.rs", ChangeKind::Modified, false),
            ],
        );
        let (window, panel) = open_repo(cx, "x", repo);
        assert!(present(cx, window, "file-x-staged-a.rs"));
        assert!(present(cx, window, "file-x-changes-a.rs"));
        assert_eq!(cx.update(|cx| panel.read(cx).changed_paths()), 1);
    }

    #[gpui_kit::test]
    fn resolve_asks_for_the_merge_view(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        cx.update(|cx| {
            cx.subscribe(&panel, move |_, event: &OpenMerge, _| {
                seen.borrow_mut().push(event.clone())
            })
            .detach()
        });
        click(cx, window, "resolve-api-src/routes/mod.rs");
        let open = OpenMerge {
            repo: 0,
            path: "src/routes/mod.rs".into(),
        };
        assert_eq!(*events.borrow(), vec![open.clone()]);
        // A click on the row opens it too (`032` FR-001).
        click(cx, window, "file-api-merge-src/routes/mod.rs");
        assert_eq!(*events.borrow(), vec![open.clone(), open]);
    }

    #[gpui_kit::test]
    fn discard_asks_first_and_cancel_is_the_default(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        let row = "file-api-changes-src/models.rs";
        assert_eq!(with(cx, window, |w, _| w.find(row).selected()), Some(true));

        click(cx, window, "discard-api-src/models.rs");
        let cancel = with(cx, window, |w, _| w.find("dialog-cancel"));
        assert_eq!(cancel.focused(), Some(true));
        with(cx, window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, row));

        click(cx, window, "discard-api-src/models.rs");
        click(cx, window, "dialog-cancel");
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, row));

        click(cx, window, "discard-api-src/models.rs");
        click(cx, window, "dialog-confirm");
        assert!(!present(cx, window, row));

        // Rows in Staged Changes and Merge Changes have no Discard.
        click(cx, window, "file-api-staged-src/routes/orders.rs");
        assert!(present(cx, window, "open-api-src/routes/orders.rs"));
        assert!(!present(cx, window, "discard-api-src/routes/orders.rs"));
        click(cx, window, "file-api-merge-src/routes/mod.rs");
        assert!(present(cx, window, "open-api-src/routes/mod.rs"));
        assert!(!present(cx, window, "discard-api-src/routes/mod.rs"));
    }

    #[gpui_kit::test]
    fn the_commit_button_follows_staging_and_conflicts(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let button = with(cx, window, |w, _| w.find("commit-api"));
        assert_eq!(button.label(), Some("Resolve conflicts first"));
        assert_eq!(button.disabled(), Some(true));

        let repo = status(
            branch(None),
            vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("b.rs", ChangeKind::Added, true),
            ],
        );
        let (window, panel_x) = open_repo(cx, "x", repo);
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Commit 2 staged"));
        assert_ne!(button.disabled(), Some(true));

        click(cx, window, "unstage-x-a.rs");
        click(cx, window, "unstage-x-b.rs");
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Commit"));
        assert_eq!(button.disabled(), Some(true));
        let draft = draft(cx, &panel_x, 0);
        type_message(cx, window, &draft, "Nothing");
        click(cx, window, "commit-x");
        assert_eq!(label(cx, window, "group-x-changes"), "Changes 2");
        assert_eq!(cx.update(|cx| draft.read(cx).value()), "Nothing");
        drop(panel);
    }

    /// Folders added or removed: a repository shown before keeps its message
    /// and its place; Ctrl+Enter commits in the block that holds the field.
    #[gpui_kit::test]
    fn new_sources_keep_the_message_of_a_repository_still_shown(cx: &mut TestAppContext) {
        let staged = || {
            status(
                branch(None),
                vec![FileChange::new("a.rs", ChangeKind::Modified, true)],
            )
        };
        let (window, panel) = open_repo(cx, "x", staged());
        let draft_x = draft(cx, &panel, 0);
        type_message(cx, window, &draft_x, "Keep me");
        let x = cx.update(|cx| panel.read(cx).repos[0].repo.clone());
        let y: Arc<dyn Repository> = staged();
        with(cx, window, |window, cx| {
            panel.update(cx, |panel, cx| {
                let sources = vec![
                    Source::trusted("y", y.clone(), true),
                    Source::trusted("x", x.clone(), true),
                ];
                panel.set_sources(sources, window, cx)
            })
        });
        cx.run_until_parked();
        assert!(present(cx, window, "repo-y"));
        assert_eq!(draft(cx, &panel, 1), draft_x);
        assert_eq!(cx.update(|cx| draft_x.read(cx).value()), "Keep me");
        with(cx, window, |window, cx| {
            draft_x.update(cx, |draft, cx| draft.focus(window, cx));
        });
        with(cx, window, |window, cx| window.press(COMMIT_KEY, cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "group-x-staged"));
        assert!(present(cx, window, "group-y-staged"));
    }

    /// FR-019 on the panel alone: an untrusted source asks, and the confirm
    /// trusts the folder once.
    #[gpui_kit::test]
    fn an_untrusted_folder_asks_before_the_first_write(cx: &mut TestAppContext) {
        let repo = status(
            branch(None),
            vec![FileChange::new("a.rs", ChangeKind::Modified, false)],
        );
        let (window, panel) = open_with(cx, move |window, cx| {
            let mut source = Source::trusted("x", repo, true);
            source.trusted = false;
            GitPanel::new(vec![source], window, cx)
        });
        let trusted = Rc::new(RefCell::new(Vec::new()));
        let seen = trusted.clone();
        cx.update(|cx| {
            cx.subscribe(&panel, move |_, event: &TrustFolder, _| {
                seen.borrow_mut().push(event.0.clone())
            })
            .detach()
        });
        // Refresh reads only.
        click(cx, window, "git-refresh");
        assert!(!present(cx, window, "dialog"));

        click(cx, window, "stage-x-a.rs");
        assert!(present(cx, window, "dialog"));
        with(cx, window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "dialog"), "Enter is Cancel");
        assert!(present(cx, window, "file-x-changes-a.rs"));
        assert!(trusted.borrow().is_empty());

        click(cx, window, "stage-x-a.rs");
        click(cx, window, "dialog-confirm");
        assert!(present(cx, window, "file-x-staged-a.rs"));
        assert_eq!(*trusted.borrow(), [PathBuf::from("x")]);
        click(cx, window, "unstage-x-a.rs");
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, "file-x-changes-a.rs"));
    }

    #[gpui_kit::test]
    fn committing_clears_the_staged_group_and_the_message(cx: &mut TestAppContext) {
        let staged = || {
            status(
                branch(None),
                vec![
                    FileChange::new("a.rs", ChangeKind::Modified, true),
                    FileChange::new("b.rs", ChangeKind::Modified, false),
                ],
            )
        };
        let (window, panel) = open_repo(cx, "x", staged());
        let draft_x = draft(cx, &panel, 0);
        type_message(cx, window, &draft_x, "  Fix totals  ");
        click(cx, window, "commit-x");
        assert!(!present(cx, window, "group-x-staged"));
        assert!(present(cx, window, "file-x-changes-b.rs"));
        assert_eq!(cx.update(|cx| draft_x.read(cx).value()), "");

        // Ctrl+Enter in the field does the same.
        let (window, panel) = open_repo(cx, "y", staged());
        let draft_y = draft(cx, &panel, 0);
        type_message(cx, window, &draft_y, "Fix totals");
        with(cx, window, |window, cx| {
            draft_y.update(cx, |draft, cx| draft.focus(window, cx));
        });
        with(cx, window, |window, cx| window.press(COMMIT_KEY, cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "group-y-staged"));
        assert_eq!(cx.update(|cx| draft_y.read(cx).value()), "");

        // An empty message commits nothing and focuses the field.
        let (window, panel) = open_repo(cx, "z", staged());
        let draft_z = draft(cx, &panel, 0);
        click(cx, window, "commit-z");
        assert!(present(cx, window, "group-z-staged"));
        let focused = with(cx, window, |window, cx| {
            draft_z.focus_handle(cx).is_focused(window)
        });
        assert!(focused);
    }

    #[gpui_kit::test]
    fn sections_fold_and_the_header_syncs_and_commits(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        click(cx, window, "git-section-changes");
        assert!(!present(cx, window, "repo-api"));
        click(cx, window, "git-section-changes");
        assert!(present(cx, window, "repo-api"));

        // The current branch's counts come from the branch list.
        assert_eq!(
            label(cx, window, "sync-api"),
            "Synchronize Changes, 0 behind, 1 ahead"
        );
        // api has a conflict: its Commit waits, like the button under the field.
        let commit = with(cx, window, |w, _| w.find("repo-commit-api"));
        assert_eq!(commit.disabled(), Some(true));
        // A closed repository with changes shows how many.
        assert!(present(cx, window, "repo-web"));

        let repo = status(
            branch(None),
            vec![FileChange::new("a.rs", ChangeKind::Modified, true)],
        );
        let (window, panel) = open_repo(cx, "x", repo.clone());
        let draft = draft(cx, &panel, 0);
        type_message(cx, window, &draft, "Fix");
        click(cx, window, "repo-commit-x");
        assert!(!present(cx, window, "group-x-staged"));
        assert_eq!(label(cx, window, "sync-x"), "Synchronize Changes");

        // Refresh reads the status again.
        repo.set_failing(false);
        click(cx, window, "git-refresh");
        assert!(!present(cx, window, "dialog"));
    }

    /// `042`: a read the user did not ask for (window focus, a file change)
    /// shows no progress bar; Refresh does.
    #[gpui_kit::test]
    fn only_a_call_of_the_user_shows_progress(cx: &mut TestAppContext) {
        let repo = status(
            branch(None),
            vec![FileChange::new("a.rs", ChangeKind::Modified, false)],
        );
        let (window, panel) = open_repo(cx, "x", repo);
        with(cx, window, |w, cx| {
            panel.update(cx, |p, cx| p.reload_all_status(w, cx))
        });
        assert!(with(cx, window, |_, cx| panel.read(cx).repos[0].busy));
        assert!(!present(cx, window, "repo-progress"));
        cx.run_until_parked();
        assert!(!with(cx, window, |_, cx| panel.read(cx).repos[0].busy));

        with(cx, window, |w, cx| w.click("git-refresh", cx));
        assert!(present(cx, window, "repo-progress"));
        cx.run_until_parked();
        assert!(!present(cx, window, "repo-progress"));
    }

    /// `016` US3.7: the bar is still over the whole width with less motion.
    #[gpui_kit::test]
    fn the_progress_bar_stands_still_with_less_motion(cx: &mut TestAppContext) {
        let (window, _) = open_repo(cx, "x", status(branch(None), vec![]));
        for reduced in [true, false] {
            cx.update(|cx| cx.set_reduce_motion(reduced));
            with(cx, window, |w, cx| w.click("git-refresh", cx));
            let (all, bar) = with(cx, window, |w, _| {
                let [all, bar] = ["repo-progress", "progress-bar"].map(|id| w.find(id).bounds());
                (all, bar)
            });
            let share = bar.size.width / all.size.width;
            if reduced {
                assert_eq!(bar, all);
            } else {
                assert!((share - 0.3).abs() < 0.01, "{share}");
                assert!(bar.left() < all.left(), "it comes in from the left");
            }
            cx.run_until_parked();
            assert!(!present(cx, window, "repo-progress"));
        }
    }

    /// `039`: with no change, the button publishes a branch with no
    /// upstream, then syncs one that is ahead, as VS Code's.
    #[gpui_kit::test]
    fn a_clean_branch_publishes_then_syncs(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let git = |dir: &std::path::Path, args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("a.txt"), "a\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "first"]);
        git(
            dir.path(),
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        let origin = dir.path().join("origin.git");
        git(
            &work,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );

        let repo: Arc<dyn Repository> = Arc::new(coris_git::GitRepository::open(&work).unwrap());
        let (window, _) = open_with(cx, move |window, cx| {
            GitPanel::new(vec![Source::trusted("x", repo, true)], window, cx)
        });
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Publish Branch"));
        assert_ne!(button.disabled(), Some(true));
        assert!(!present(cx, window, "repo-progress"));
        // Pressed, the push still running: the button spins, waits and says
        // so, and the progress bar runs under the header (`042`).
        with(cx, window, |w, cx| w.click("commit-x", cx));
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Publishing Branch\u{2026}"));
        assert_eq!(button.disabled(), Some(true));
        assert!(present(cx, window, "repo-progress"));
        cx.run_until_parked();
        assert!(!present(cx, window, "repo-progress"));
        assert!(!present(cx, window, "dialog"));
        assert_eq!(
            git(&work, &["rev-parse", "--abbrev-ref", "main@{upstream}"]),
            "origin/main"
        );
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Commit"));
        assert_eq!(button.disabled(), Some(true));

        git(&work, &["commit", "-q", "--allow-empty", "-m", "second"]);
        click(cx, window, "git-refresh");
        assert_eq!(label(cx, window, "commit-x"), "Sync Changes 1\u{2191}");
        with(cx, window, |w, cx| w.click("commit-x", cx));
        assert_eq!(
            label(cx, window, "commit-x"),
            "Synchronizing Changes\u{2026}"
        );
        cx.run_until_parked();
        assert!(!present(cx, window, "dialog"));
        assert_eq!(
            git(&origin, &["rev-parse", "main"]),
            git(&work, &["rev-parse", "HEAD"])
        );
        assert_eq!(label(cx, window, "commit-x"), "Commit");

        // A change brings the Commit button back, even when ahead.
        git(&work, &["commit", "-q", "--allow-empty", "-m", "third"]);
        std::fs::write(work.join("a.txt"), "b\n").unwrap();
        click(cx, window, "git-refresh");
        assert_eq!(label(cx, window, "commit-x"), "Commit");
    }

    #[gpui_kit::test]
    fn sync_shows_it_is_running_until_it_ends(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        // Clicked, not yet finished: the button says so.
        with(cx, window, |w, cx| w.click("sync-api", cx));
        assert_eq!(
            label(cx, window, "sync-api"),
            "Synchronizing Changes\u{2026}"
        );
        cx.run_until_parked();
        assert_eq!(
            label(cx, window, "sync-api"),
            "Synchronize Changes, 0 behind, 1 ahead"
        );
    }

    #[gpui_kit::test]
    fn group_headers_unstage_discard_and_stash_everything(cx: &mut TestAppContext) {
        let changes = || {
            vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("b.rs", ChangeKind::Modified, false),
                FileChange::new("n.rs", ChangeKind::Untracked, false),
            ]
        };
        let (window, _) = open_repo(cx, "x", status(branch(None), changes()));
        click(cx, window, "unstage-all-x");
        assert!(!present(cx, window, "group-x-staged"));
        assert_eq!(label(cx, window, "group-x-changes"), "Changes 3");

        // Discard All asks first and names the count; Cancel keeps the files.
        click(cx, window, "discard-all-x");
        assert_eq!(label(cx, window, "dialog-confirm"), "Discard 3 files");
        click(cx, window, "dialog-cancel");
        assert_eq!(label(cx, window, "group-x-changes"), "Changes 3");
        click(cx, window, "discard-all-x");
        click(cx, window, "dialog-confirm");
        assert!(!present(cx, window, "group-x-changes"));

        // Stash Staged keeps the rest; Stash All takes it, and lists the entries.
        let repo = status(branch(None), changes());
        let (window, panel) = open_repo(cx, "y", repo.clone());
        // The buttons ask the shell for a message (branch_picker.rs tests);
        // here the panel runs what the prompt would send.
        let stash = |cx: &mut TestAppContext, scope, message: Option<&str>| {
            let panel = panel.clone();
            let message = message.map(str::to_owned);
            with(cx, window, move |window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.run_stash(0, scope, message, window, cx)
                })
            });
            cx.run_until_parked();
        };
        stash(cx, StashScope::Staged, None);
        assert!(!present(cx, window, "group-y-staged"));
        assert_eq!(label(cx, window, "group-y-changes"), "Changes 2");
        stash(cx, StashScope::All, Some("wip on y"));
        assert!(!present(cx, window, "group-y-changes"));
        let stashes = repo.refs(RefKind::Stash).unwrap();
        assert_eq!(stashes.len(), 2);
        assert!(
            stashes[0]
                .detail
                .message
                .as_deref()
                .unwrap()
                .ends_with(": wip on y"),
            "{:?}",
            stashes[0].detail.message
        );
        // View Changes waits for the diff view of 005.
        assert!(!present(cx, window, "dialog"));
    }

    /// A repository's More Actions menu: its entries act on that repository,
    /// and one that cannot act there does nothing.
    #[gpui_kit::test]
    fn more_actions_opens_a_menu_for_the_repository(cx: &mut TestAppContext) {
        let changes = vec![
            FileChange::new("a.rs", ChangeKind::Modified, false),
            FileChange::new("n.rs", ChangeKind::Untracked, false),
        ];
        let (window, panel) = open_repo(cx, "x", status(branch(None), changes));
        assert!(!present(cx, window, "repo-menu"));
        click(cx, window, "more-x");
        for item in MoreItem::GROUPS.into_iter().flatten() {
            assert!(present(cx, window, item.id()), "{}", item.label());
        }

        // No upstream and nothing staged: Pull and Unstage All wait.
        click(cx, window, "repo-menu-pull");
        click(cx, window, "repo-menu-unstage-all");
        assert!(present(cx, window, "repo-menu"));
        assert!(!present(cx, window, "dialog"));

        click(cx, window, "repo-menu-stage-all");
        assert!(
            !present(cx, window, "repo-menu"),
            "an entry closes the menu"
        );
        assert_eq!(label(cx, window, "group-x-staged"), "Staged Changes 2");

        // A click outside closes it; Discard All asks first, as the header's.
        click(cx, window, "more-x");
        with(cx, window, |window, cx| {
            window.click_at("repo-menu-backdrop", gpui_kit::point(px(4.), px(4.)), cx)
        });
        cx.run_until_parked();
        assert!(!present(cx, window, "repo-menu"));
        click(cx, window, "more-x");
        click(cx, window, "repo-menu-unstage-all");
        click(cx, window, "more-x");
        click(cx, window, "repo-menu-discard-all");
        assert_eq!(label(cx, window, "dialog-confirm"), "Discard 2 files");
        click(cx, window, "dialog-cancel");

        // Checkout and Stash ask the shell for the picker and the prompt.
        let asked = Rc::new(RefCell::new(Vec::new()));
        let _subscriptions = cx.update(|cx| {
            let (picker, stash) = (asked.clone(), asked.clone());
            [
                cx.subscribe(&panel, move |_, event: &OpenBranchPicker, _| {
                    picker.borrow_mut().push(format!("checkout {}", event.0))
                }),
                cx.subscribe(&panel, move |_, event: &OpenStashPrompt, _| {
                    stash
                        .borrow_mut()
                        .push(format!("stash {} {:?}", event.repo, event.scope))
                }),
            ]
        });
        click(cx, window, "more-x");
        click(cx, window, "repo-menu-checkout");
        click(cx, window, "more-x");
        click(cx, window, "repo-menu-stash");
        assert_eq!(*asked.borrow(), ["checkout 0", "stash 0 All"]);

        // With an upstream, Pull runs for this repository.
        let (window, _) = open_repo(cx, "y", status(branch(Some("origin/main")), Vec::new()));
        click(cx, window, "more-y");
        click(cx, window, "repo-menu-pull");
        assert!(
            present(cx, window, "dialog"),
            "the sample repository cannot pull"
        );
    }

    #[gpui_kit::test]
    fn list_and_tree_views(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let hint = |cx: &mut TestAppContext| {
            with(cx, window, |w, _| {
                w.find("file-api-staged-src/routes/orders.rs")
                    .description()
                    .map(str::to_owned)
            })
        };
        // Tree: the directory is a row of its own, files carry no hint.
        assert_eq!(cx.update(|cx| panel.read(cx).view), ChangeView::Tree);
        assert_eq!(hint(cx), None);
        click(cx, window, "view-list");
        assert_eq!(cx.update(|cx| panel.read(cx).view), ChangeView::List);
        assert_eq!(hint(cx).as_deref(), Some("src / routes"));
        click(cx, window, "view-tree");
        assert_eq!(hint(cx), None);
    }

    /// A click on a directory or a group header folds it; the header's
    /// actions do not.
    #[gpui_kit::test]
    fn directories_and_groups_fold(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        let file = "file-api-staged-src/routes/orders.rs";
        assert!(present(cx, window, file));
        click(cx, window, "dir-api-staged-src / routes");
        assert!(!present(cx, window, file));
        assert!(present(cx, window, "dir-api-staged-src / routes"));
        click(cx, window, "dir-api-staged-src / routes");
        assert!(present(cx, window, file));

        click(cx, window, "group-api-staged");
        assert!(!present(cx, window, file));
        assert!(!present(cx, window, "dir-api-staged-src / routes"));
        assert!(present(cx, window, "file-api-changes-src/models.rs"));
        click(cx, window, "group-api-staged");
        assert!(present(cx, window, file));

        click(cx, window, "stage-all-api");
        assert!(present(cx, window, "file-api-staged-src/models.rs"));
    }

    /// A repository's linked worktrees follow it, as VS Code lists them; a
    /// worktree that is a folder itself keeps its own place and name.
    #[test]
    fn linked_worktrees_follow_their_repository() {
        let dir = tempfile::tempdir().unwrap();
        let git = |dir: &Path, args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
        };
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("a.txt"), "a\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "first"]);
        git(
            &work,
            &["worktree", "add", "-q", "-b", "one", "../work-one"],
        );
        git(
            &work,
            &["worktree", "add", "-q", "-b", "two", "../work-two"],
        );
        let one = dir.path().join("work-one");

        let listed = |projects: &[(String, PathBuf)]| {
            sources(projects, |folder| folder == work)
                .into_iter()
                .map(|s| (s.name, s.worktree, s.trusted, s.folder))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            listed(&[("work".to_owned(), work.clone())]),
            [
                ("work".to_owned(), false, true, work.clone()),
                ("work-one".to_owned(), true, true, work.clone()),
                ("work-two".to_owned(), true, true, work.clone()),
            ]
        );
        assert_eq!(
            listed(&[
                ("mine".to_owned(), one.clone()),
                ("work".to_owned(), work.clone())
            ]),
            [
                ("mine".to_owned(), false, false, one.clone()),
                ("work".to_owned(), false, true, work.clone()),
                ("work-two".to_owned(), true, true, work.clone()),
            ]
        );
        // Opened alone, a linked worktree does not bring its siblings.
        assert_eq!(listed(&[("mine".to_owned(), one.clone())]).len(), 1);
    }

    #[test]
    fn shared_folder_names_get_a_suffix() {
        let names = unique_names(["api", "web", "api", "api"].into_iter());
        assert_eq!(names, ["api", "web", "api-2", "api-3"]);
    }

    #[test]
    fn sync_tooltips_name_the_reason() {
        let with_head = |head| RepoStatus {
            head,
            changes: Vec::new(),
            rebase: None,
        };
        assert_eq!(
            sync_tooltip(&with_head(branch(None))),
            Some("No upstream branch")
        );
        assert_eq!(
            sync_tooltip(&with_head(Head::Detached {
                short_id: "abc1234".into()
            })),
            Some("Not on a branch")
        );
        assert_eq!(sync_tooltip(&with_head(branch(Some("origin/topic")))), None);
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    fn report(op: Op, error: GitError) -> Failure {
        failure(&op, &error, "agent/refund", Rc::new(|_, _| {}))
    }

    #[test]
    fn a_rejected_push_offers_pull_and_retry() {
        let rejected = GitError::Command(
            "! [rejected]  agent/refund -> agent/refund (non-fast-forward)".into(),
        );
        let f = report(Op::Sync, rejected);
        assert_eq!(f.title, "Push was rejected");
        assert!(f.message.contains("agent/refund"));
        assert_eq!(
            f.next.map(|(label, _)| label),
            Some("Pull and retry".into())
        );
    }

    #[test]
    fn other_failures_name_the_call_and_keep_the_output() {
        let f = report(
            Op::Commit("x".into()),
            GitError::Command("hook said no".into()),
        );
        assert_eq!(f.title, "Commit failed");
        assert_eq!(f.details, "hook said no");
        assert!(f.next.is_none());
        assert_eq!(
            report(Op::Sync, GitError::Conflict).title,
            "Sync stopped on conflicts"
        );
    }
}
