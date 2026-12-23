# Quickstart: Session saving that never gets in the way (070)

What must be true is in the [spec](./spec.md); names are in the
[contract](./contracts/session-saving.md) and the [data model](./data-model.md).

## 1. Measure first, and again at the end

```sh
cargo test --release -p coris_ui saving_time -- --ignored --nocapture
```

An ignored test with a database on disk and made-up sessions of 0.6, 3.2 and 9.7 MB. It prints the
longest and the median time the interface's thread is held when a turn ends, on a rename, and on
quit with five sessions of 9.7 MB, and the bytes written for the rename. Run it on today's code
before anything else and write both runs here, with the machine.

| Measure | Before | After | Limit |
|---|---|---|---|
| Interface's thread, turn ends, 9.7 MB | | | 2 ms at a time (SC-001) |
| The same, first save of an old session | | | 2 ms at a time (SC-001) |
| Bytes written, rename, 9.7 MB | | | under 100 KB (SC-002) |
| Quit, 5 × 9.7 MB, first quit after the update | | | not longer than before (SC-006) |
| Quit, 5 × 9.7 MB, later | | | not longer than before (SC-006) |
| Restored session shown, 9.7 MB | | | 200 ms (SC-007) |

## 2. Automated checks

```sh
cargo test -p coris_agent saved
cargo test -p coris_agent review
cargo test -p coris_workspace session
cargo test -p coris_ui saving
```

`coris_agent`:

| Check | Expect |
|---|---|
| FR-011: a fixed-seed series of appends, changes, cuts, clears, records, keeps, rejects, undos and comments, with partial saves at random points, some failing | after each good save, loading equals the session saved whole |
| US1.2, US1.3 | a rename collects no entry; a new entry collects only itself |
| `collect` with a zero budget while entries change between steps | ends, and `Ready` holds the last state |
| A late change to an early tool call | only that entry is collected |
| Failure, then success | the second save holds the parts of the first |
| Cut, then new entries at the same places | no dropped entry comes back |
| Interrupted turn with changes (R10) | loads with a `TurnSummary`; the next turn gets a new number |
| A head of version 4; a missing entry row | refused, with a reason |
| `no_environment_is_saved`, `image_bytes_and_cursors_are_not_saved` | also hold for the new form |

`coris_workspace`:

| Check | Expect |
|---|---|
| Schema 11 and 12 databases with sessions | open at 13; old rows unchanged until a save |
| Whole save stopped before the head | the old session still loads; the next whole save leaves no stray row |
| Save, delete, in that order while `run` is busy elsewhere | the session is gone |
| Partial save without a head | `SessionMissing`, nothing written |
| Same head, no parts | no page written (`total_changes` unchanged) |
| Two writers on one file | both succeed |
| A write on the first connection while a whole save runs | waits for one batch at most |
| Read-only database | the save fails, the file is unchanged |
| Copy and forget a workspace | all four tables follow |
| A child process killed while saving, 20 times | integrity ok, every session loads |

`coris_ui` window tests, fake agent:

| Scenario | Expect |
|---|---|
| US2.1 | a turn that streams for several seconds is in the database before it ends |
| US2.2, US2.3 | sessions loaded from a copy taken mid-turn: Idle, tools cancelled, Review offers Keep and Reject, the fake agent received nothing |
| US2.5 | an agent waiting for a permission: no write |
| US3.1 / SC-004 | quit, close and open another workspace right after a turn, 50 times: the last message is there |
| US3.2 | delete during a save: gone after a restart |
| US3.3 | Save Workspace As during a save: the newest message is under the new name |
| US3.4 | writes refused: one toast for several tries, a new one after a save that worked; the next change saves everything |
| Fork placed between two sessions | the order is the same after a restart |

## 3. Manual walk-through

1. Copy a user data directory written by v0.1.0-alpha.20 with sessions in every state. Start this
   build on the copy: compare each chat, review, queue and flag (SC-005).
2. Start a long turn with a real agent. `kill -9` Coris at a random moment, start it again: the
   chat is at most 5 s behind, reads Idle, and the changes can be reviewed. Repeat 20 times
   (SC-003).
3. Type in the editor while three sessions with long chats end their turns: no stutter.
4. Start v0.1.0-alpha.20 on the converted copy: it opens, and the sessions in the new form are
   neither listed nor changed. Start this build again: all are there (US4.4).
