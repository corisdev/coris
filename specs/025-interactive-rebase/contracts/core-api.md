# Contract: `coris_git` additions

The types are in [data-model.md](../data-model.md). Reads use `git2` and the files under `<gitdir>/rebase-merge`, and run nothing. Writes run the `git` program through `run_git` and only after the UI's trust check.

## Reads

```rust
fn rebase_plan(&self, onto: &CommitId) -> Result<RebasePlan, GitError>;
fn status(&self) -> Result<RepoStatus, GitError>;   // unchanged signature; RepoStatus.rebase is new
```

| Call | Result |
|---|---|
| `rebase_plan(onto)` | commits of `onto..HEAD`, oldest first, merges skipped and counted; `published` per commit; upstream, ahead, `published_on` (research R1, R6). Empty `commits` when `onto` is HEAD or its descendant. `Err(Command)` on an unborn HEAD; `Err(Git)` when `onto` is not a commit. |
| `status()` | `rebase: Some(RebaseProgress)` while `<gitdir>/rebase-merge` exists (research R4), else `None`. |

## Writes

```rust
fn start_rebase(&self, plan: &RebasePlan, todo: &RebaseTodo) -> Result<RebaseOutcome, GitError>;
fn continue_rebase(&self) -> Result<RebaseOutcome, GitError>;
fn abort_rebase(&self) -> Result<(), GitError>;
```

| Call | Checked first | git | Result |
|---|---|---|---|
| `start_rebase` | HEAD == `plan.head` and the todo is a permutation of the plan, else `HeadMoved`; `todo.problem()` is `None`, else `Command(text)`; no rebase in progress | writes `<gitdir>/coris-rebase/{todo,msg-<n>}`, then `git rebase -i --empty=drop <onto>` with `GIT_SEQUENCE_EDITOR=cp '<todo>'`, `GIT_EDITOR=:` | `Done`; `Stopped(progress)`; `Command(output)` when git refused to start (dirty tree, `pre-rebase` hook): nothing changed |
| `continue_rebase` | a rebase in progress, else `Command` | `git rebase --continue`, `GIT_EDITOR=:` | `Done`; `Stopped(progress)` (next stop); `Command(output)` when git refused (conflicts left): nothing changed |
| `abort_rebase` | a rebase in progress, else `Command` | `git rebase --abort` | `()`: HEAD, branch, index and tree as before Start (FR-001) |

`<gitdir>/coris-rebase/` is emptied at Start and removed after `Done` and after abort.

### Todo written for the screen's list (research R2)

| Rows (oldest first) | Lines |
|---|---|
| `pick A` | `pick A` |
| `edit A` | `edit A` |
| `drop A` | `drop A` |
| `reword A` | `pick A` · `exec <git> commit --amend --only --allow-empty -q -F '<msg-0>'` |
| `pick A`, `fixup B` | `pick A` · `fixup B` |
| `pick A`, `squash B`, `drop C`, `fixup D` | `pick A` · `fixup B` · `drop C` · `fixup D` · `exec … -F '<msg-1>'` |

Only `pick`, `edit`, `fixup`, `drop` and `exec` appear; git never opens an editor (FR-004).

## `Repository` trait

The three writes and `rebase_plan` are added to the trait. `sample_repo` and other test doubles answer `Err(Unsupported)`; their `status` returns `rebase: None`.

## Tests

- `src/rebase.rs` unit tests: `RebaseTodo` (cycle skipping squash/fixup on the first kept row, `move_to`, groups across drops, default messages, `commits_after`, each `TodoProblem`), the todo script text, quoting of paths with spaces and `'`, and progress parsing from sample `rebase-merge` folders.
- `tests/rebase.rs` integration tests on temporary repositories (`tests/common`):
  - plan: order, merges skipped, `onto` = HEAD, `published` with and without upstream, detached HEAD.
  - start: reorder, drop, fixup, squash with an edited message, reword, all in one run, checked against `git log --format=%s%n%b`.
  - stops: a conflict (progress, reason, conflicted file), an `edit` (staging a change and continuing amends it), a `commit-msg` hook that refuses the reword (`Message`).
  - continue with conflicts left is refused and changes nothing.
  - abort after each stop restores HEAD, the branch, every ref and `status --porcelain` (FR-001).
  - `HeadMoved` after a commit made between plan and Start; a dirty tree refused with nothing changed.
  - `core.editor` and `sequence.editor` set to a command that fails (`false`): every path above still passes (FR-004).
