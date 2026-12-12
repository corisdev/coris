# Contract: `coris_git` additions

Types are in [data-model.md](../data-model.md). Every method is on `coris_git::Repository` (implemented by `GitRepository`); reads use `git2`, writes run the `git` program through `004`'s `run_git` (no shell, `current_dir` = root, `GIT_TERMINAL_PROMPT=0`, paths after `--`). Paths are repository-relative and must stay inside the root (`004`'s `inside` check), else `GitError::Command`.

## Reads (run nothing from the repository)

```rust
fn diff(&self, path: &Path, side: DiffSide) -> Result<FileDiff, GitError>;
fn branch_choices(&self) -> Result<Vec<BranchChoice>, GitError>;
```

- `diff` of a path with no change on that side returns a `FileDiff` with no hunks.
- `diff` of an untracked file on `Unstaged`: `status = Untracked`, one hunk of added lines, `old_text = None`.
- `diff` on `Staged` in a repository without commits compares the empty tree with the index.
- Hunks have 3 lines of context; rename detection is on.

Free functions:

```rust
pub fn hunk_patch(diff: &FileDiff, hunk: usize) -> String;
pub fn is_valid_branch_name(name: &str) -> Result<(), GitError>; // InvalidBranchName(reason)
```

- `hunk_patch` output applies with `git apply --cached` to the index the diff was read from, and changes only that hunk.

## Writes (after the UI's trust check)

```rust
fn stage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>;   // side Unstaged
fn unstage_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>; // side Staged
fn discard_hunk(&self, diff: &FileDiff, hunk: usize) -> Result<(), GitError>; // side Unstaged
fn switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
fn create_branch(&self, name: &str, start: Option<&str>) -> Result<(), GitError>;
fn stash_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
fn migrate_and_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
fn force_switch(&self, branch: &BranchChoice) -> Result<SwitchOutcome, GitError>;
```

| Call | git | Notes |
|---|---|---|
| `stage_hunk` | `git apply --cached --whitespace=nowarn -` | untracked: `git add -- <path>` |
| `unstage_hunk` | `git apply --cached --reverse --whitespace=nowarn -` | added file whose last hunk leaves: the file leaves the index |
| `discard_hunk` | `git apply --reverse --whitespace=nowarn -` | untracked: `004`'s `discard` (delete) |
| `switch` local | `git switch <name>` | current branch: `Ok(Switched)`, nothing runs |
| `switch` remote `r/x` | `git switch x` if local `x` exists, else `git switch --track r/x` | |
| `create_branch` | `git switch -c <name> [<start>]` | checks `is_valid_branch_name` first |
| `stash_and_switch` | `git stash push --include-untracked -m "Coris: changes from <old>"`, then `switch` | |
| `migrate_and_switch` | stash as above, `switch`, `git stash pop` | pop conflicts: `Ok(MigratedWithConflicts)`, stash kept |
| `force_switch` | `git switch --discard-changes <name>` (remote: `--track` as above) | UI asks twice before calling |

Errors:

- A wrong side (`stage_hunk` on a `Staged` diff, …) or an index out of range: `GitError::Command` naming the misuse; nothing runs.
- `git apply` refusing (context no longer matches): `GitError::Command` with git's output; index and files unchanged.
- `switch` refused for colliding local or untracked files: `GitError::WouldOverwrite { files }`, parsed from git's message; repository unchanged.
- Other non-zero exits: `GitError::Command` (trimmed stderr and stdout), missing `git`: `GitError::GitMissing`, as in `004`.

## Tests (temporary repositories, `crates/coris_git/tests/diff.rs`, `tests/branch.rs`)

- Diff: modified (two hunks), added, deleted, untracked, renamed with edits, binary, no newline at end, CRLF file, empty repository (Staged side).
- `hunk_patch` of each hunk applies with `git apply --cached --check`.
- Stage the first of two hunks: staged diff has hunk 1, unstaged diff has hunk 2; unstage it back: the index equals HEAD; discard hunk 2: the file holds hunk 1's change only.
- A hunk whose file changed after the read is refused and nothing changes.
- `branch_choices` order and `origin/HEAD` exclusion (with a bare "remote" repository in the temp dir).
- Switch local; switch remote creates a tracking branch; switch remote with an existing local; create; create from; invalid and existing names.
- Refused switch lists the colliding files; stash & switch leaves a stash and a clean tree; migrate brings changes over; migrate with conflicts returns `MigratedWithConflicts` and keeps the stash; force discards.
