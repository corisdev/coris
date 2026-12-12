# Contract: `coris_git::Repository`

The interface the git panel uses. Implemented by `coris_git::GitRepository` (real) and
`coris_ui::sample_repo::SampleRepository` (Part A). No `git2` type appears here (constitution V).

```rust
pub trait Repository: Send + Sync {
    fn status(&self) -> Result<RepoStatus, GitError>;
    fn stage(&self, path: &Path) -> Result<(), GitError>;
    fn unstage(&self, path: &Path) -> Result<(), GitError>;
    fn stage_all(&self) -> Result<(), GitError>;
    /// Discards the unstaged side of `path`: a tracked file goes back to its index version,
    /// an untracked file is deleted. Staged changes are kept.
    fn discard(&self, path: &Path) -> Result<(), GitError>;
    /// Unstages every staged change. Default: `unstage` per path.
    fn unstage_all(&self) -> Result<(), GitError>;
    /// `discard` on every change of the Changes group. Default: `discard` per path.
    fn discard_all(&self) -> Result<(), GitError>;
    /// A new stash entry: everything (untracked included), or only the staged changes.
    fn stash(&self, scope: StashScope) -> Result<(), GitError>;
    /// Commits the index. Err(NothingToCommit) when the index equals HEAD.
    fn commit(&self, message: &str) -> Result<CommitId, GitError>;
    fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError>;
    /// Pull (rebasing when `branch.<name>.rebase` or `pull.rebase` asks for it, merging otherwise), then push the current
    /// branch to its upstream. Err(Conflict) without pushing when the pull leaves conflicts; a stopped rebase stays in
    /// progress.
    fn sync(&self) -> Result<(), GitError>;
}
```

Methods take `&self`: implementations hold no open handle (research R3), so a block can share
one `Arc<dyn Repository>` across background tasks.

`GitRepository` reads with `git2` and writes with the `git` CLI (research R2), so `stage`,
`unstage`, `stage_all`, `unstage_all`, `discard`, `discard_all`, `stash`, `commit` and `sync` run the repository's hooks. A write that
fails, a hook's rejection included, returns `GitError::Command` with git's output and leaves the
repository as git left it; a rejected commit changes neither the index nor HEAD.

## Behavior every implementation keeps

| Call | Precondition | Result |
|---|---|---|
| `stage(p)` | `p` unstaged or untracked | `p` appears with `staged: true`; deleted files are removed from the index |
| `unstage(p)` | `p` staged | index entry reset to HEAD; on a repository with no commit, removed from the index |
| `stage_all()` | — | every unstaged and untracked change staged; conflicted files untouched |
| `discard(p)` | `p` unstaged | working tree file equals index; untracked file deleted; staged side kept |
| `unstage_all()` | — | no change left staged; on a repository with no commit, added files become untracked |
| `discard_all()` | — | the Changes group empty: tracked files equal the index, untracked files deleted; staged side and conflicts kept |
| `stash(All)` | no conflict | staged, unstaged and untracked changes gone from status; a new `stash@{0}` (`git stash push --include-untracked`) |
| `stash(Staged)` | no conflict | staged changes gone, the rest kept; a new `stash@{0}` (`git stash push --staged`, git 2.35 or later) |
| `stash(_)` | a conflicted file | `Err(Command)`, nothing changed |
| `commit(m)` | `m` trimmed not empty, index differs from HEAD | new commit on HEAD's branch; staged changes gone from status |
| `sync()` | HEAD detached or branch without upstream | `Err(Command)`, nothing changed (the panel disables Sync before this) |
| `sync()` | nothing to pull or push | `Ok(())` |
| `refs(Remote)` | — | URLs without userinfo (no `user:token@`) |
| `commit(m)` | a `pre-commit` or `commit-msg` hook exits non-zero | `Err(Command)` with the hook's output; index and HEAD unchanged |
| any | path outside the repository | `Err`, nothing changed |

## Free functions (pure, unit tested)

```rust
pub fn group(change: &FileChange) -> Group;
pub fn commit_action(status: &RepoStatus) -> CommitAction;
pub fn rows(changes: &[FileChange], view: ChangeView) -> Vec<Row>;
pub fn status_letter(kind: ChangeKind) -> char;
```

Types are described in `../data-model.md`.
