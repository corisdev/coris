# Data model: Interactive rebase

All types are in `coris_git` (public, our own; no `git2` type appears) unless marked `coris_ui`. Decisions are in [research.md](./research.md).

## `RebaseAction`

```rust
pub enum RebaseAction { Pick, Reword, Edit, Squash, Fixup, Drop }
```

- `ORDER`: `[Pick, Reword, Edit, Squash, Fixup, Drop]`, the cycle order of a click on the action chip (design `rbOrder`).
- `key()`: `p r e s f d`; `label()`: `pick`, `reword`, … ; `note()`: the design's grey note ("uses the message below" for reword, where the design says "stops to edit the message"; "stops here to amend", "melds into the commit above, messages combined", "melds into the commit above, message discarded", "removed", none for `pick`).
- `melds()`: `Squash | Fixup`. `kept()`: not `Drop`.

## `PlannedCommit`

| Field | Type | Notes |
|---|---|---|
| `id` | `CommitId` | |
| `short_id` | `String` | 7 characters |
| `summary` | `String` | first line |
| `message` | `String` | full message, trailing newline trimmed |
| `time` | `i64` | author time, for "9 min ago" |
| `published` | `bool` | reachable from a remote branch (R6) |

## `RebasePlan`

What `rebase_plan(onto)` returns; read-only.

| Field | Type | Notes |
|---|---|---|
| `head` | `CommitId` | HEAD when read; Start checks it (R7) |
| `head_name` | `Option<String>` | branch name; `None` when detached |
| `onto` | `PlannedCommit` | the base row; `published` unused |
| `onto_labels` | `Vec<String>` | branch and tag names at the base, for its chips |
| `commits` | `Vec<PlannedCommit>` | oldest first; no merges (R1) |
| `merges_skipped` | `usize` | merges in the range git will flatten |
| `upstream` | `Option<String>` | e.g. `origin/agent/refund` |
| `ahead` | `usize` | HEAD ahead of the upstream |
| `published_on` | `Vec<String>` | remote branches that hold any planned commit |

Validation: `onto` must be a commit; unborn HEAD is an error.

## `TodoEntry` and `RebaseTodo`

```rust
pub struct TodoEntry { pub commit: usize /* index into plan.commits */, pub action: RebaseAction, pub message: Option<String> }
pub struct RebaseTodo { entries: Vec<TodoEntry> }
```

Pure, unit-tested; the screen owns one.

| Method | Behavior |
|---|---|
| `new(&plan)` | every commit `Pick`, plan order |
| `reset(&plan)` | back to `new` (Reset chip) |
| `set_action(i, a)` | sets; clears `message` of the group heads it changes |
| `cycle(i)` | next in `ORDER`; on the first kept row, `Squash`/`Fixup` are skipped to `Drop` (design `cycle`) |
| `move_to(from, to)` / `move_up(i)` / `move_down(i)` | reorder; returns the selected row's new index; resets messages of groups it breaks |
| `groups()` | `Vec<Group { head: usize, members: Vec<usize> }>` over kept rows: a non-melding row and the melding rows after it, drops skipped |
| `needs_message(head)` | head is `Reword`, or the group has a `Squash` |
| `default_message(head, &plan)` | `Reword` alone: the commit's message; with `Squash`: head and squash members' messages, blank line between; `Fixup` adds nothing |
| `message(head, &plan)` | `entries[head].message` or the default |
| `set_message(head, text)` | stores the user's text |
| `commits_after()` | number of groups ("N commits after the rebase") |
| `problem()` | `Option<TodoProblem>`, `None` when Start may run |

```rust
pub enum TodoProblem {
    NothingKept,            // "Every commit is dropped. Use Reset current branch instead."
    NoCommitAbove(usize),   // first kept row melds: "The oldest commit has nothing below to meld into."
    EmptyMessage(usize),    // a group needing a message has a blank one
}
```

Invariant: `entries` is a permutation of `0..plan.commits.len()`; `start_rebase` re-checks it (R7).

## `RebaseOutcome`, `RebaseProgress`, `StopReason`

```rust
pub enum RebaseOutcome { Done, Stopped(RebaseProgress) }

pub struct RebaseProgress {
    pub onto: CommitId,
    pub head_name: Option<String>,   // None when the rebase started detached
    pub orig_head: CommitId,
    pub step: usize,                 // commit lines done
    pub total: usize,                // commit lines in all
    pub stopped_at: Option<StoppedCommit>,
    pub reason: StopReason,
}

pub struct StoppedCommit { pub id: CommitId, pub short_id: String, pub summary: String }

pub enum StopReason {
    Conflict,            // the index has conflicts
    Edit,                // stopped at an `edit` row
    Message(String),     // the amend that sets a message failed; git's output
    Other(String),       // e.g. untracked files in the way; git's output, may be empty
}
```

Read from `<gitdir>/rebase-merge` (R4). `RepoStatus` gains `rebase: Option<RebaseProgress>`, `None` when no interactive rebase is in progress. A rebase started outside Coris is read the same way; `Message` is only reported for Coris's own `exec` line.

## `GitError` additions

- `HeadMoved`: "the branch moved since the list was read". Nothing ran.

## Screen state (`coris_ui::rebase_view`)

```rust
pub struct RebaseScreen {
    repo: RepoId,
    plan: Option<RebasePlan>,  // None when opened on a rebase already in progress
    todo: Option<RebaseTodo>,
    selected: usize,
    stage: Stage,
    message_inputs: HashMap<usize /* group head commit */, Entity<InputState>>,
    error: Option<SharedString>,
}

enum Stage { Preparing, Stopped(RebaseProgress) }
// `Running` below is not a variant: it is the git block's busy flag while the rebase op runs.
```

Transitions:

```text
(menu) ──▶ Preparing ──Start──▶ Running ──Done──▶ (tab closed, graph reloaded)
              │  ▲                 │   └──Stopped──▶ Stopped ──Continue──▶ Running
              │  └──HeadMoved──────┘                    │
              └──Abort (nothing ran)──▶ (tab closed)    └──Abort──▶ Running ──▶ (tab closed, graph reloaded)
Running ──Err(Command)──▶ Preparing (error shown; nothing changed)
(status has rebase, tab not open) ──status bar / menu──▶ Stopped
```

Opened on a rebase in progress (after a restart, or one started in a terminal), there is no plan: the screen shows the progress and the stop only, without rows. While `Stopped`, the list is read-only; the header shows "Stopped at `<short id>` · N/M" and the reason, and the footer swaps Start for Continue (disabled while the status lists conflicts) beside Abort.
