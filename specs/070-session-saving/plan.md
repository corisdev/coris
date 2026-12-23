# Implementation Plan: Session saving that never gets in the way

**Branch**: `perf/070-session-saving` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/070-session-saving/spec.md`

**Design reference**: none; nothing new is drawn.

## Summary

A saved session is split into a small head, one row per transcript entry and one row per reviewed
file, so a save writes only what changed (R1). The core marks what changed where it changes (R2).
The interface's thread copies the marked parts for at most 1 ms at a time (R4); JSON and SQLite
run on the background executor through a second connection per window (R5), with the database in
WAL mode so layout saves and reads do not wait (R6). Sessions are saved one second after a change,
also during a turn (R8). Sessions from earlier versions stay as they are until they next change
(R7). Quitting, closing and switching wait for the same queue.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new one. `rusqlite` 0.44 (bundled SQLite 3.55.0), `serde_json`,
`gpui-kit`'s background executor.

**Storage**: `state.sqlite3`, schema 12 → 13: three new tables, `journal_mode=WAL`.

**Testing**: `cargo test`; core tests with a fixed-seed series of changes; stores on temporary
files; a child process that is killed; GPUI window tests with the fake agent; an ignored timing
test in release. See [quickstart.md](./quickstart.md).

**Target Platform**: macOS and Linux; nothing specific to either.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: SC-001 (2 ms at a time at 10 MB), SC-002 (rename under 100 KB), SC-006,
SC-007.

**Constraints**: FR-001 to FR-010. An earlier Coris must be able to open the database read-only.

**Scale/Scope**: sessions of 10 MB, several per window, several windows.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Marks, collecting, the stored form and loading are in `coris_agent`; the queue, transactions and tables in `coris_workspace`. `coris_ui` holds the timer, passes rows across and shows the message. |
| II. Core logic is tested | yes | Quickstart §2, including FR-011 as a series-of-changes test; window tests for each story. |
| III. Untrusted until the user says | yes | Nothing is run or approved. Trust records keep `synchronous=FULL`, so a removed trust stays removed. |
| IV. No credentials | yes | The same fields as today, in the same database; the two existing tests are extended to the new form. |
| V. Protocols behind our own types | yes | `rusqlite` stays in `coris_workspace`; the rows are plain strings. |
| VI. Simplicity | yes | No crate, trait or dependency. One new module; it needs a type of its own because it is used from another thread. |

Post-design re-check: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/070-session-saving/
├── plan.md
├── research.md                    # R0–R10
├── data-model.md
├── quickstart.md
├── contracts/session-saving.md
└── tasks.md                       # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── conversation.rs       # marks in mirror(); clear(); the saved form of one entry
├── review.rs             # marks in record/keep/reject/undo; taking and loading files
├── saved.rs              # SaveState, SessionSave, head version 3, from_rows
└── lib.rs                # pub use
crates/coris_workspace/src/
├── session_writer.rs     # new: SessionWriter, Job, SessionRows, whole and partial saves
├── state.rs              # schema 13, WAL, shared in-memory database, load both forms,
│                         # copy and forget; save_session and delete_session go
└── lib.rs                # mod session_writer
crates/coris_ui/src/
├── agent_sessions.rs     # SaveState per view; events that mark; the save loop; flush; restore
├── agent_sessions/checkpoints.rs  # a fork placed in the middle marks the sessions after it
├── lib.rs                # Shell: the writer, whether a failure was shown
└── workspace_actions.rs  # tests that call save_session
docs/ARCHITECTURE.md      # session state, Workspace, Saved sessions (FR-012)
specs/027-agent-sessions/spec.md   # deviation "Saving" points here (FR-012)
```

**Structure Decision**: one new core module, `coris_workspace::session_writer`. The rest extends
the files that own the data today.

## Design notes

**Order of work.** Measure today's code first (quickstart §1). Then the store, then the core marks
and the new form, then the window. The window switches to the new form in one step, so no version
in between writes both.

**The save loop** (`Shell::schedule_save`). Wait 1 s. For each session on the `dirty` list, call
`collect` once per turn of the executor until it is not `More`; push each `Ready`; push the
deletions. Run the queue in the background. Back on the interface's thread: `take_done`, report,
and schedule again if something changed meanwhile.

**Flush** (`flush_sessions`, used by `stop_agents`, Save As and Add Folder). Drop the loop's task,
`run()` what is queued, `take_done`, collect the rest without a limit, `run()`, `take_done`. The
first `run()` matters: parts of a save under way that failed must be in the last one.

**No workspace to save under.** The marks stay in memory and nothing is queued. If the window gets
a workspace later, its sessions are saved then.

**Restore.** Each session is parsed once; the agent's name for the composer comes from the parsed
session instead of a second parse.

**Events that now mark a session**: `Conversation`, `FileChanged`, `Usage`, `Modes`, `Config`. Side
chats, resolvers and drafts are still never marked (`029`, `031`, `032`).

## Spec adjustments found while planning

- **FR-007** now also lists saving the workspace under a new name, including the Untitled one made
  by adding a folder (agreed 2026-12-23). Both copy the saved sessions to the new key while the
  interface waits, as today. A copy in the background would need a state in which the new key has
  only some of the sessions.
- **US4.4 in detail.** An earlier Coris opens the database read-only and lists only the sessions
  still in the old form. The others are untouched but not visible there. The spec's words allow
  this; the release notes should say it.

## Risks

- **One large entry.** An Earlier attempt of several MB is copied in one step and written in one
  transaction (R1, "Limit"), so it can pass SC-001's 2 ms once per restore. The timing test
  includes one. If it does, `Restore.dropped` becomes an `Arc`.
- **First quit after the update** writes in whole each old session that changed since the start and
  is not yet saved. Usually that is none, because the loop has saved it a second after the change.
- **Schema number.** Other planned specs may also raise it; the later one takes the next.

## Complexity Tracking

No violations.
