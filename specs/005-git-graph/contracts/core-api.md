# Contract: `coris_git` additions

Types are in [data-model.md](../data-model.md). Reads use `git2` and run nothing from the repository; writes run the `git` program through `run_git` (no shell, `GIT_TERMINAL_PROMPT=0`).

## Reads

```rust
fn graph(&self, filter: Option<&str>) -> Result<GraphWalker, GitError>;
fn commit_diffs(&self, id: &CommitId) -> Result<CommitDiffs, GitError>;
```

- `graph(None)` walks HEAD, every local and remote branch and every tag; `graph(Some(branch))` only the commits reachable from that branch. An unknown branch is `GitError::Git`. A repository without commits gives a walker with `total() == 0`.
- `GraphWalker::next_page(limit)` returns up to `limit` rows in topological order (a commit after all its children), newest first on ties; lanes continue across pages; after the last row it returns an empty `Vec` and `done()` is true.
- `commit_diffs` returns `CommitDiffs { files, total_files }`: one `FileDiff` per changed file with `side = DiffSide::Commit`, at most 300 of the `total_files` (the UI says "and N more files" for the rest); a root commit is compared with the empty tree; a merge commit with its first parent.

Free function (pure):

```rust
impl LaneState { pub fn new() -> Self; pub fn push(&mut self, id: &CommitId, parents: &[CommitId], is_head: bool) -> LaneRow; }
```

## Writes (after the UI's trust check)

```rust
fn checkout_commit(&self, id: &CommitId) -> Result<(), GitError>;   // detached HEAD
fn cherry_pick(&self, id: &CommitId) -> Result<(), GitError>;
fn revert_commit(&self, id: &CommitId) -> Result<(), GitError>;
```

| Call | git | Notes |
|---|---|---|
| `checkout_commit` | `git switch --detach <id>` | refused for colliding changes: `WouldOverwrite { files }` |
| `cherry_pick` | `git cherry-pick [-m 1] <id>` | on a non-zero exit: `git cherry-pick --abort`, then `Command(output)` |
| `revert_commit` | `git revert --no-edit [-m 1] <id>` | same with `git revert --abort` |

`-m 1` is added for a commit with more than one parent. After an error the repository, index and working tree equal what they were before the call.

## Tests (`crates/coris_git/src/lanes.rs`, `tests/graph.rs`)

- Lanes: linear history stays in lane 0; a fork opens a lane with the next color; a merge joins two lanes; an octopus merge; a lane is freed after its last commit and reused; HEAD's chain has color 0; colors keep along a lane; pushing in two pages equals pushing in one; a synthetic 100,000-commit DAG finishes and never exceeds the open-branch count in lanes.
- Walker: order and parents of a repository with a fork and a merge; refs (HEAD, branch, remote, tag, no `origin/HEAD`); `You` versus `Other`; filter to one branch; paging boundaries and `done()`; empty repository; `#[ignore]` 100,000-commit first page under 1 s.
- `commit_diffs`: modified, added, deleted, renamed, binary, root commit, merge commit, more than 300 files.
- Operations: checkout detaches HEAD; refused checkout lists files; cherry-pick applies and creates a commit; revert creates the inverse commit; conflicting cherry-pick and revert are aborted and leave the repository unchanged; merge commit with `-m 1`.
