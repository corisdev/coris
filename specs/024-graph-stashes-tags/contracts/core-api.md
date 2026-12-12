# Contract: `coris_git` additions

The types are in [data-model.md](../data-model.md). The reads (lists, walker) use `git2` and run nothing. The writes run the `git` program through `run_git` (no shell, `GIT_TERMINAL_PROMPT=0`), and only after the UI's trust check.

## Reads

```rust
fn refs(&self, kind: RefKind) -> Result<Vec<RefEntry>, GitError>;          // unchanged signature
fn graph(&self, options: &GraphOptions) -> Result<GraphWalker, GitError>;  // was (filter, remotes)
impl GraphWalker { pub fn position(&self, id: &CommitId) -> Option<usize>; }
```

- `refs(Stash)` fills `commit`, `base`, `untracked`, `message` and `time` for each entry. `refs(Tag)` fills `commit`, `message` and `time`.
- `graph`, when `options.stashes` is on, inserts each stash right above its base (research R2). With no filter, the bases are walk tips. With a filter, a stash shows only when its base is in the walk. When `options.tags` is off, no `Tag` labels are added.
- A stash row has `stash: Some(StashMark)`, `commit.parents == [base]`, no ref labels, and `color == STASH_COLOR`.

## Writes

```rust
fn apply_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError>;
fn pop_stash(&self, stash: &StashRef) -> Result<StashApplied, GitError>;
fn drop_stash(&self, stash: &StashRef) -> Result<(), GitError>;
fn branch_from_stash(&self, stash: &StashRef, name: &str) -> Result<StashApplied, GitError>;
```

| Call | Checked first | git | Result |
|---|---|---|---|
| `apply_stash` | reflog entry `index` of `refs/stash` has `id`, else `StashMoved` | `git stash apply -q stash@{n}` | `Clean`; `Conflicts` (stash kept); `Command(output)` (nothing changed) |
| `pop_stash` | same | `git stash pop -q stash@{n}` | `Clean` (stash gone); `Conflicts` (stash kept); `Command(output)` |
| `drop_stash` | same | `git stash drop -q stash@{n}` | `()`; `Command(output)` |
| `branch_from_stash` | same; `is_valid_branch_name(name)`, else `InvalidBranchName` | `git stash branch <name> stash@{n}` | `Clean` (on the new branch, stash gone); `Conflicts` (on the new branch, stash kept); `Command(output)` (for example, the branch exists) |

`Conflicts` means git exited non-zero and the index then has conflicted entries. Any other non-zero exit is `Command` with git's output (FR-002).

`SampleRepository` (UI tests) answers `Unsupported` to the four writes and takes `GraphOptions` in `graph`.

## Lanes

```rust
impl LaneState { pub fn push_stash(&mut self, id: &CommitId, base: &CommitId, base_is_head: bool) -> LaneRow; }
pub const STASH_COLOR: u8 = 4;
```

`push_stash` opens a lane in the first free slot, colored `STASH_COLOR`, waiting for `base`, and does not change the color the next branch gets. When no lane waits for `base` yet, it first opens one for `base` in the color `base` would get on its own (0 when `base_is_head`), so the stash curves into its base's lane. `push` never lets a stash lane own a commit.

## Tests

- **Unit** (`lanes.rs`): a stash above HEAD opens lane 1 and joins HEAD's lane at the base; two stashes on one base take two lanes; the color rotation is unchanged after a stash.
- **Integration** (`tests/graph.rs`, `tests/stash.rs`, temporary repositories):
  - Lists: stash entries carry base, commit, message, and `untracked` with and without `-u`; an annotated tag's message, and a lightweight tag's commit summary.
  - Walker: a stash row sits right above its base with `parents == [base]`; its index and untracked commits never become rows; with a branch filter, a stash on another branch is left out; `stashes: false` gives no stash rows and `tags: false` gives no tag labels, with the same commit rows either way; a stash whose base no branch reaches still shows under Show All; `position` matches the row index after paging.
  - Writes: clean apply keeps the stash; clean pop removes it; drop removes it; a conflicting apply and a conflicting pop return `Conflicts`, keep the stash and leave conflicted entries; apply over an overlapping local change returns `Command` and changes nothing; a `StashRef` made stale by a new stash returns `StashMoved` and changes nothing; `branch_from_stash` creates the branch at the base, switches to it and drops the stash, and an existing name returns `Command`.
