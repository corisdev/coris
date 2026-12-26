# Implementation Plan: Run tests after the agent's turn

**Branch**: `feat/082-tests-after-turn` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/082-tests-after-turn/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `46d598a`: `screens/TestsAfterTurn.dc.html` cards 1–5.

## Summary

When a turn ends, Coris compares the files of the working copy with those at its start, picks the packages with a changed file, and starts the same run as
the Tests view does. A new core module `coris_project::testing::after_turn` holds the choice, the changed packages and the order of the runs that wait;
`coris_agent::TestsLine` is the line under the turn, saved with the transcript, with all its words. `coris_ui::after_turn` listens to the sessions, asks
before it is turned on, starts and stops runs across windows, and draws the line.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new.

**Storage**: one table in SQLite, `tests_after_turn` (schema 19); one more entry of a saved transcript.

**Testing**: `cargo test` with the fake agent and the fake `cargo` of `077`; GPUI window tests ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: files are read off the interface's thread, at the start and at the end of a turn, and only in folders where it is on.

**Constraints**: no test process in a folder where it was not turned on (SC-003); at most one automatic run in Coris (SC-005).

**Scale/Scope**: a handful of sessions, repositories up to some 100,000 files.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Whether a turn causes a run, for which packages, and which run is next: `testing::after_turn`. The words of the line: `coris_agent`. |
| II. Core logic is tested | yes | The table of the quickstart; window tests of FR-014 and FR-015. |
| III. Untrusted until the user says | yes | Off by default; trust first, then a dialog with the command. The choice is beside the trust in SQLite and goes with it. Trust and choice are read again right before each run. No setting names it. |
| IV. No credentials | yes | The line keeps counts and names, no output. |
| V. Protocols behind our own types | yes | None is touched. |
| VI. Simplicity | yes | Runs, terminals, results and marks are those of `077`. No trait, no crate, no dependency. |

## Project Structure

### Documentation (this feature)

```text
specs/082-tests-after-turn/
├── spec.md
├── plan.md
├── research.md            # R1–R9
├── data-model.md
├── contracts/{core-api,ui}.md
├── quickstart.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_project/src/testing/
├── after_turn.rs, after_turn/tests.rs   # NEW: choice, files, packages, which run is next
crates/coris_workspace/src/state.rs      # the table, and trust that goes
crates/coris_agent/src/
├── tests_line.rs                        # NEW: the line, its words, the row's note
└── conversation.rs, driver.rs, transcript.rs, attempts.rs

crates/coris_ui/src/
├── after_turn.rs                        # NEW: turns, dialog, starting and stopping
├── after_turn/tests.rs                  # NEW: window tests
├── tests_line.rs                        # NEW: the line and its actions
├── testing.rs, tests_panel.rs           # a run for a turn; menu, eye
├── agent_sessions.rs, chat.rs, sessions.rs, compare_view.rs
├── palette.rs, keymap_view.rs, dialog.rs
└── visual.rs                            # the view `after-turn`
```

## Design notes

- **What changed** (R1). The first turn since the last finished run sets the base: the listing of `077`, which has time and size of each file that is not ignored. At the end of a turn the
  folder is listed again. A file counts when it differs or was written since. The base goes when a run is over or nothing changed, and stays when a new turn stopped
  the run or the turn did not end normally: so "files changed since the last finished run" needs no list of its own.
- **One place, several sessions** (R3). Everything hangs on the working copy, not on the session. A place is busy while a turn of any session goes on there, or
  while its files are read. Turns that ended wait together and get one run.
- **One automatic run** (R4). The order is kept once for all windows. After each turn, each end of a run and each press, `look` starts what may start.
- **The line** (R5) is an entry of the transcript with an id. Its actions are not saved: the window knows which test run belongs to the line, and offers them
  while that run is still the last of its working copy.
- **The end of a turn** (R6) counts once its sub-agents are done, and not at all when the queue sends the next message at once.

## Order of work

1. Core: choice and table, files and packages, the order, the line.
2. User Story 1 with 2: they ship together; the dialog comes first, as nothing can be on without it.
3. User Story 3: waiting, Run Now, a new turn, two sessions in one copy.
4. Edge cases, Compare, documents, screenshots, gates.

## Risks

| Risk | Answer |
|---|---|
| The agent changes a file before the base was read | What was written since the start of the turn counts by its time, whatever the base says. |
| A run starts between two messages of a queue | A turn whose queue goes on does not end for this feature. |
| A stopped run still ends while the next one starts | The next run waits until the stopped one is over. |
| Trust or the choice goes while a run waits | Both are read again right before a run starts. |
| A large repository | Files are read on another thread, and only where it is on. |

## Spec adjustments found while planning

- **Two sessions in one working copy**: the line of the one that ended reads "Tests wait for another turn" while the other is at work; the design only has
  "Tests wait for another run". A new turn of either stops the run for both.
- **A run in the same working copy**: `077` has one run for each working copy. A user who presses Run there while the automatic one goes on reads "Tests are
  already running", as for any run. In other copies nothing waits (FR-007).
- **The menu on a worktree's row** has no "Run After Each Turn": the choice is that of its folder, which its worktrees follow.
- **After Stop or Cancel** the files of that turn are done with: they do not make the tests run again after a turn that changed nothing.
- **All Tests** names the folder: "Tests of api".

## Complexity Tracking

No deviation from the constitution.
