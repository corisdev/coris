# Contract: `coris_git` additions

The types are in [data-model.md](../data-model.md). Every call here is a write: it runs the `git` program through `run_git` (no shell, `GIT_TERMINAL_PROMPT=0`), and only after the UI's trust check. Reads that run before a call (ancestry, state files) use `git2` and run nothing from the repository.

## `Repository` additions

```rust
fn create_tag(&self, id: &CommitId, name: &str, message: Option<&str>) -> Result<(), GitError>;
fn merge_commit(&self, id: &CommitId) -> Result<(), GitError>;
fn reset(&self, id: &CommitId, mode: ResetMode) -> Result<(), GitError>;
fn fetch(&self, prune: bool) -> Result<(), GitError>;
```

| Call | Checked first | git | On failure |
|---|---|---|---|
| `create_tag` | `is_valid_tag_name(name)`, else `InvalidTagName` | `git tag <name> <id>`; with a non-empty message `git tag -a -F - <name> <id>`, with the message on stdin | `Command(output)` (for example "already exists"); no tag is created |
| `merge_commit` | HEAD exists; `id` is not HEAD and not an ancestor of HEAD, else `AlreadyMerged` | `git merge --no-ff --no-edit <id>` | if `MERGE_HEAD` now exists and did not before: `git merge --abort`, then `MergeConflict(output)`; any other failure is `Command(output)` |
| `reset` | none | `git reset -q --soft\|--mixed\|--hard <id>` | `Command(output)`; unchanged |
| `fetch` | none | `git fetch --all [--prune]` | `Command(output)` |

After any `Err` the branch, index and working tree are what they were before the call (FR-002). The one exception is `fetch`: remote refs that git already updated before the failure stay updated, as in a terminal.

`SampleRepository` (UI tests) answers `Unsupported` to all four.

## Free functions and methods (pure)

```rust
pub fn is_valid_tag_name(name: &str) -> Result<(), GitError>;
impl RepoStatus { pub fn discarded_by_hard_reset(&self) -> usize; }
impl CommitInfo { pub fn matches(&self, query: &str) -> bool; }
```

## Change to `005`

`pick_or_revert` checks whether `CHERRY_PICK_HEAD` or `REVERT_HEAD` existed before running. It aborts only when the state file did not exist before the call and does exist after it.

## Tests

Unit tests (`lib.rs`, `branch.rs` or a new `ops.rs` beside `repo.rs`):

- `is_valid_tag_name` accepts `v1.0.0` and `release/2026-12`. It refuses an empty name, `-x`, `a b`, `a..b` and `x.lock`.
- `discarded_by_hard_reset`:
  - counts a staged file, an unstaged file and a conflicted file;
  - counts a file staged and modified once;
  - does not count untracked files.
- `matches`:
  - finds a substring of the summary in another case;
  - finds a word of the body, the author name, the email and a 7-character id prefix;
  - does not match a hash substring that is not a prefix;
  - does not match an empty query.

Integration tests (`tests/operations.rs`, with temporary repositories and `common`):

- **Tag**:
  - a lightweight tag points at the commit;
  - an annotated tag carries the message, including one that starts with `-`;
  - an existing name returns `Command` containing "already exists";
  - an invalid name returns `InvalidTagName` and runs nothing.
- **Merge**:
  - a clean merge creates a commit with two parents, HEAD's old commit and `id`;
  - when a fast-forward is possible, a merge commit is still created;
  - a conflict returns `MergeConflict` and leaves HEAD, the index, the working tree and the absence of `MERGE_HEAD` as they were;
  - an ancestor or HEAD returns `AlreadyMerged`;
  - an unrelated local change is kept through both a clean merge and an aborted one;
  - a merge the user had already started in progress is not aborted.
- **Reset**:
  - Soft keeps the index and working tree;
  - Mixed unstages;
  - Hard restores tracked files and keeps untracked ones;
  - the branch tip is `id` in each mode.
- **Fetch**:
  - a commit pushed to the origin by another clone appears under `refs/remotes/origin`;
  - with `prune`, a branch deleted on the origin disappears from `refs/remotes`;
  - an unreachable remote URL returns `Command`.
- **Pick or revert**: a cherry-pick in progress before the call is not aborted.
