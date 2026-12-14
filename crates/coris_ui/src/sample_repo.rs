//! An in-memory `coris_git::Repository` over the sample data, so the git
//! panel runs on the design's content before it talks to real repositories
//! (Part A of `004-git-panel`). It keeps the behavior every implementation
//! keeps (`specs/004-git-panel/contracts/repository.md`).

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{
    BranchChoice, ChangeKind, CommitDiffs, CommitId, DiffSide, FileChange, FileDiff, GitError,
    Head, RefDetail, RefEntry, RefKind, RepoStatus, Repository, ResetMode, StashScope,
    SwitchOutcome,
};

use crate::sample::{SampleRef, SampleRepo};

pub struct SampleRepository {
    state: Mutex<State>,
    /// When set, every write fails as git would, so the error dialog can be shown.
    failing: AtomicBool,
    commits: AtomicUsize,
    syncs: AtomicUsize,
}

struct State {
    status: RepoStatus,
    refs: Vec<RefEntry>,
}

impl SampleRepository {
    pub fn new(repo: &SampleRepo) -> Self {
        let status = RepoStatus {
            rebase: None,
            head: Head::Branch {
                name: repo.branch.to_owned(),
                upstream: repo.upstream.map(str::to_owned),
            },
            changes: repo
                .changes
                .iter()
                .map(|c| FileChange::new(c.path, c.kind, c.staged))
                .collect(),
        };
        let now = now();
        let mut refs = Vec::new();
        for (kind, list) in [
            (RefKind::Branch, repo.branches),
            (RefKind::Remote, repo.remotes),
            (RefKind::Stash, repo.stashes),
            (RefKind::Tag, repo.tags),
        ] {
            refs.extend(list.iter().map(|r| ref_entry(kind, r, now)));
        }
        Self::with(status, refs)
    }

    /// A repository showing the given status and no refs, for window tests
    /// of states the sample does not draw (no upstream, a detached HEAD, a
    /// file both staged and modified again).
    #[cfg(test)]
    pub fn from_status(status: RepoStatus) -> Self {
        Self::with(status, Vec::new())
    }

    fn with(status: RepoStatus, refs: Vec<RefEntry>) -> Self {
        Self {
            state: Mutex::new(State { status, refs }),
            failing: AtomicBool::new(false),
            commits: AtomicUsize::new(0),
            syncs: AtomicUsize::new(0),
        }
    }

    /// Makes every write fail with sample git output.
    #[cfg(test)]
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// How many times Sync ran.
    #[cfg(test)]
    pub fn sync_count(&self) -> usize {
        self.syncs.load(Ordering::SeqCst)
    }

    fn write(
        &self,
        path: Option<&Path>,
        f: impl FnOnce(&mut State) -> Result<(), GitError>,
    ) -> Result<(), GitError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(GitError::Command(
                "error: unable to write the index\nfatal: sample failure".into(),
            ));
        }
        if let Some(path) = path {
            check_inside(path)?;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut state)
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn ref_entry(kind: RefKind, r: &SampleRef, now: i64) -> RefEntry {
    RefEntry {
        kind,
        name: r.name.to_owned(),
        current: r.current,
        detail: RefDetail {
            upstream: r.upstream.map(str::to_owned),
            ahead: r.ahead,
            behind: 0,
            merged: r.merged,
            url: r.url.map(str::to_owned),
            message: r.message.map(str::to_owned),
            time: r.age.map(|age| now - age),
            ..RefDetail::default()
        },
    }
}

/// A path must be relative and stay inside the repository.
fn check_inside(path: &Path) -> Result<(), GitError> {
    let inside = path
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if inside {
        Ok(())
    } else {
        Err(GitError::Command(format!(
            "fatal: {}: is outside repository",
            path.display()
        )))
    }
}

fn not_changed(path: &Path) -> GitError {
    GitError::Command(format!(
        "error: pathspec '{}' did not match any files",
        path.display()
    ))
}

/// Moves the unstaged side of `path` to the index, merging with a staged side.
fn stage_path(changes: &mut Vec<FileChange>, path: &Path) -> Result<(), GitError> {
    let ix = changes
        .iter()
        .position(|c| c.path == path && !c.staged && c.kind != ChangeKind::Conflicted)
        .ok_or_else(|| not_changed(path))?;
    let change = changes.remove(ix);
    if !changes.iter().any(|c| c.path == path && c.staged) {
        let kind = match change.kind {
            ChangeKind::Untracked => ChangeKind::Added,
            kind => kind,
        };
        changes.insert(ix, FileChange::new(change.path, kind, true));
    }
    Ok(())
}

/// Moves the staged side of `path` back to the working tree.
fn unstage_path(changes: &mut Vec<FileChange>, path: &Path) -> Result<(), GitError> {
    let ix = changes
        .iter()
        .position(|c| c.path == path && c.staged)
        .ok_or_else(|| not_changed(path))?;
    let change = changes.remove(ix);
    if !changes.iter().any(|c| c.path == path && !c.staged) {
        let kind = match change.kind {
            ChangeKind::Added => ChangeKind::Untracked,
            kind => kind,
        };
        changes.insert(ix, FileChange::new(change.path, kind, false));
    }
    Ok(())
}

/// Runs `op` on every file at or under `path` that `wanted` picks, as git
/// does with a directory pathspec; nothing picked is git's pathspec error.
fn for_each_under(
    changes: &mut Vec<FileChange>,
    path: &Path,
    wanted: impl Fn(&FileChange) -> bool,
    op: impl Fn(&mut Vec<FileChange>, &Path) -> Result<(), GitError>,
) -> Result<(), GitError> {
    let files: Vec<PathBuf> = changes
        .iter()
        .filter(|c| c.path.starts_with(path) && wanted(c))
        .map(|c| c.path.clone())
        .collect();
    if files.is_empty() {
        return Err(not_changed(path));
    }
    for file in files {
        op(changes, &file)?;
    }
    Ok(())
}

impl Repository for SampleRepository {
    fn status(&self) -> Result<RepoStatus, GitError> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Ok(state.status.clone())
    }

    fn stage(&self, path: &Path) -> Result<(), GitError> {
        self.write(Some(path), |s| {
            for_each_under(
                &mut s.status.changes,
                path,
                |c| !c.staged && c.kind != ChangeKind::Conflicted,
                stage_path,
            )
        })
    }

    fn unstage(&self, path: &Path) -> Result<(), GitError> {
        self.write(Some(path), |s| {
            for_each_under(&mut s.status.changes, path, |c| c.staged, unstage_path)
        })
    }

    fn stage_all(&self) -> Result<(), GitError> {
        self.write(None, |s| {
            let paths: Vec<PathBuf> = s
                .status
                .changes
                .iter()
                .filter(|c| !c.staged && c.kind != ChangeKind::Conflicted)
                .map(|c| c.path.clone())
                .collect();
            for path in paths {
                stage_path(&mut s.status.changes, &path)?;
            }
            Ok(())
        })
    }

    fn discard(&self, path: &Path) -> Result<(), GitError> {
        self.write(Some(path), |s| {
            for_each_under(
                &mut s.status.changes,
                path,
                |c| !c.staged && c.kind != ChangeKind::Conflicted,
                |changes, file| {
                    changes.retain(|c| c.path != file || c.staged);
                    Ok(())
                },
            )
        })
    }

    fn commit(&self, message: &str) -> Result<CommitId, GitError> {
        if message.trim().is_empty() {
            return Err(GitError::Command(
                "Aborting commit due to empty commit message.".into(),
            ));
        }
        self.write(None, |s| {
            let changes = &mut s.status.changes;
            if changes.iter().any(|c| c.kind == ChangeKind::Conflicted) {
                return Err(GitError::Command(
                    "error: Committing is not possible because you have unmerged files.".into(),
                ));
            }
            if !changes.iter().any(|c| c.staged) {
                return Err(GitError::NothingToCommit);
            }
            changes.retain(|c| !c.staged);
            Ok(())
        })?;
        let n = self.commits.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(CommitId(format!("{n:040x}")))
    }

    fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Ok(state
            .refs
            .iter()
            .filter(|r| r.kind == kind)
            .cloned()
            .collect())
    }

    fn stash(&self, scope: StashScope, message: Option<&str>) -> Result<(), GitError> {
        let message = message.map(str::trim).filter(|m| !m.is_empty());
        self.write(None, |s| {
            let changes = &mut s.status.changes;
            if changes.iter().any(|c| c.kind == ChangeKind::Conflicted) {
                return Err(GitError::Command(
                    "error: could not write index\nsample: files need merge".into(),
                ));
            }
            let before = changes.len();
            match scope {
                StashScope::All => changes.clear(),
                StashScope::Staged => changes.retain(|c| !c.staged),
            }
            if changes.len() == before {
                return Ok(());
            }
            // The new entry is stash@{0}; the others move down one.
            let stashes = s.refs.iter_mut().filter(|r| r.kind == RefKind::Stash);
            for (n, entry) in (1..).zip(stashes) {
                entry.name = format!("stash@{{{n}}}");
            }
            s.refs.insert(
                0,
                RefEntry {
                    kind: RefKind::Stash,
                    name: "stash@{0}".into(),
                    current: false,
                    detail: RefDetail {
                        message: Some(match message {
                            Some(message) => format!("On {}: {message}", s.status.head.label()),
                            None => format!("WIP on {}", s.status.head.label()),
                        }),
                        time: Some(now()),
                        ..RefDetail::default()
                    },
                },
            );
            Ok(())
        })
    }

    fn sync(&self) -> Result<(), GitError> {
        self.write(None, |s| match &s.status.head {
            Head::Detached { .. } => Err(GitError::Command("fatal: not on a branch".into())),
            Head::Branch { upstream: None, .. } => Err(GitError::Command(
                "fatal: the current branch has no upstream branch".into(),
            )),
            Head::Branch { .. } => Ok(()),
        })?;
        self.syncs.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn diff(&self, _path: &Path, _side: DiffSide) -> Result<FileDiff, GitError> {
        Err(GitError::Unsupported)
    }

    fn diff_to(&self, _rev: &str) -> Result<Vec<FileDiff>, GitError> {
        Err(GitError::Unsupported)
    }

    fn branch_choices(&self) -> Result<Vec<BranchChoice>, GitError> {
        Err(GitError::Unsupported)
    }

    fn stage_hunk(&self, _diff: &FileDiff, _hunk: usize) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn unstage_hunk(&self, _diff: &FileDiff, _hunk: usize) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn discard_hunk(&self, _diff: &FileDiff, _hunk: usize) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn switch(&self, _branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        Err(GitError::Unsupported)
    }

    fn create_branch(&self, _name: &str, _start: Option<&str>) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn stash_and_switch(&self, _branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        Err(GitError::Unsupported)
    }

    fn migrate_and_switch(&self, _branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        Err(GitError::Unsupported)
    }

    fn graph(
        &self,
        _options: &coris_git::GraphOptions,
    ) -> Result<coris_git::GraphWalker, GitError> {
        Err(GitError::Unsupported)
    }

    fn commit_diffs(&self, _id: &CommitId) -> Result<CommitDiffs, GitError> {
        Err(GitError::Unsupported)
    }

    fn checkout_commit(&self, _id: &CommitId) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn cherry_pick(&self, _id: &CommitId) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn revert_commit(&self, _id: &CommitId) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn create_tag(
        &self,
        _id: &CommitId,
        _name: &str,
        _message: Option<&str>,
    ) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn merge_commit(&self, _id: &CommitId) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn reset(&self, _id: &CommitId, _mode: ResetMode) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn fetch(&self, _prune: bool) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn apply_stash(
        &self,
        _stash: &coris_git::StashRef,
    ) -> Result<coris_git::StashApplied, GitError> {
        Err(GitError::Unsupported)
    }

    fn pop_stash(&self, _stash: &coris_git::StashRef) -> Result<coris_git::StashApplied, GitError> {
        Err(GitError::Unsupported)
    }

    fn drop_stash(&self, _stash: &coris_git::StashRef) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn branch_from_stash(
        &self,
        _stash: &coris_git::StashRef,
        _name: &str,
    ) -> Result<coris_git::StashApplied, GitError> {
        Err(GitError::Unsupported)
    }

    fn rebase_plan(&self, _onto: &CommitId) -> Result<coris_git::RebasePlan, GitError> {
        Err(GitError::Unsupported)
    }

    fn start_rebase(
        &self,
        _plan: &coris_git::RebasePlan,
        _todo: &coris_git::RebaseTodo,
    ) -> Result<coris_git::RebaseOutcome, GitError> {
        Err(GitError::Unsupported)
    }

    fn continue_rebase(&self) -> Result<coris_git::RebaseOutcome, GitError> {
        Err(GitError::Unsupported)
    }

    fn abort_rebase(&self) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn default_branch(&self) -> Result<Option<String>, GitError> {
        Err(GitError::Unsupported)
    }

    fn worktrees(&self) -> Result<Vec<coris_git::WorktreeInfo>, GitError> {
        Err(GitError::Unsupported)
    }

    fn add_worktree(&self, _path: &Path, _branch: &str, _base: &str) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn remove_worktree(&self, _path: &Path) -> Result<(), GitError> {
        Err(GitError::Unsupported)
    }

    fn is_merged(&self, _branch: &str, _into: &str) -> Result<bool, GitError> {
        Ok(false)
    }

    fn force_switch(&self, _branch: &BranchChoice) -> Result<SwitchOutcome, GitError> {
        Err(GitError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    fn api() -> SampleRepository {
        SampleRepository::new(&sample::REPOS[0])
    }

    fn sides(repo: &SampleRepository, path: &str) -> Vec<(ChangeKind, bool)> {
        repo.status()
            .unwrap()
            .changes
            .into_iter()
            .filter(|c| c.path == Path::new(path))
            .map(|c| (c.kind, c.staged))
            .collect()
    }

    #[test]
    fn stage_and_unstage_move_a_file_between_sides() {
        let repo = api();
        repo.stage(Path::new("tests/refund.rs")).unwrap();
        assert_eq!(
            sides(&repo, "tests/refund.rs"),
            vec![(ChangeKind::Added, true)]
        );
        repo.unstage(Path::new("tests/refund.rs")).unwrap();
        assert_eq!(
            sides(&repo, "tests/refund.rs"),
            vec![(ChangeKind::Untracked, false)]
        );
    }

    #[test]
    fn stage_all_leaves_conflicts() {
        let repo = api();
        repo.stage_all().unwrap();
        let status = repo.status().unwrap();
        assert!(
            status
                .changes
                .iter()
                .all(|c| c.staged || c.kind == ChangeKind::Conflicted)
        );
        assert_eq!(
            sides(&repo, "src/routes/mod.rs"),
            vec![(ChangeKind::Conflicted, false)]
        );
    }

    #[test]
    fn discard_keeps_the_staged_side() {
        let repo = SampleRepository::from_status(RepoStatus {
            rebase: None,
            head: Head::Branch {
                name: "main".into(),
                upstream: None,
            },
            changes: vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("a.rs", ChangeKind::Modified, false),
            ],
        });
        repo.discard(Path::new("a.rs")).unwrap();
        assert_eq!(sides(&repo, "a.rs"), vec![(ChangeKind::Modified, true)]);
    }

    #[test]
    fn commit_needs_staged_files_and_no_conflict() {
        let repo = api();
        assert!(matches!(repo.commit("x"), Err(GitError::Command(_))));
        repo.discard(Path::new("tests/refund.rs")).unwrap();
        let clean = SampleRepository::new(&sample::REPOS[2]);
        assert_eq!(clean.commit("x"), Err(GitError::NothingToCommit));
    }

    #[test]
    fn paths_outside_the_repository_are_refused() {
        let repo = api();
        assert!(repo.stage(Path::new("../other/file")).is_err());
        assert!(repo.discard(Path::new("/etc/hosts")).is_err());
    }

    #[test]
    fn a_failing_repository_fails_every_write() {
        let repo = api();
        repo.set_failing(true);
        assert!(matches!(
            repo.stage(Path::new("tests/refund.rs")),
            Err(GitError::Command(_))
        ));
        assert_eq!(
            sides(&repo, "tests/refund.rs"),
            vec![(ChangeKind::Untracked, false)]
        );
    }

    #[test]
    fn stash_puts_changes_away_and_lists_the_entry_first() {
        // api has a conflict: git refuses to stash.
        assert!(api().stash(StashScope::All, None).is_err());
        let repo = SampleRepository::from_status(RepoStatus {
            rebase: None,
            head: Head::Branch {
                name: "topic".into(),
                upstream: None,
            },
            changes: vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("b.rs", ChangeKind::Modified, false),
            ],
        });
        repo.stash(StashScope::Staged, None).unwrap();
        assert_eq!(sides(&repo, "a.rs"), vec![]);
        assert_eq!(sides(&repo, "b.rs"), vec![(ChangeKind::Modified, false)]);
        repo.stash(StashScope::All, None).unwrap();
        assert!(repo.status().unwrap().changes.is_empty());
        let names: Vec<_> = repo
            .refs(RefKind::Stash)
            .unwrap()
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, ["stash@{0}", "stash@{1}"]);
        // Nothing left: no new entry.
        repo.stash(StashScope::All, None).unwrap();
        assert_eq!(repo.refs(RefKind::Stash).unwrap().len(), 2);
    }

    #[test]
    fn unstage_all_and_discard_all_act_on_their_group() {
        let repo = api();
        repo.unstage_all().unwrap();
        assert!(!repo.status().unwrap().changes.iter().any(|c| c.staged));
        repo.discard_all().unwrap();
        // The conflict stays; everything else is gone.
        let left: Vec<_> = repo
            .status()
            .unwrap()
            .changes
            .into_iter()
            .map(|c| c.kind)
            .collect();
        assert_eq!(left, [ChangeKind::Conflicted]);
    }

    #[test]
    fn sync_needs_an_upstream() {
        assert!(api().sync().is_ok());
        assert!(SampleRepository::new(&sample::REPOS[1]).sync().is_err());
    }
}
