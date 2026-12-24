# Implementation Plan: Background tasks

**Branch**: `feat/073-background-tasks` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/073-background-tasks/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `b882446`: `screens/BackgroundTasks.dc.html`.

## Summary

The spec expected tasks to come through another client's extension, and asked to try it first. Tried
with both adapters, it breaks FR-002: the output of Read calls disappears, and sub-agents lose their
type and their own Stop (R0). So Coris connects to its two built-in agents with ACP version 2, which
reports background work itself, streams its output and stops one item (R1). Other agents stay on
version 1.

The version stays inside `coris_agent::acp`; the driver keeps its types (R2). A new
`coris_agent::tasks` holds what a task is, how it ends, and what holds the agent's process (R3–R8).
Output is drawn by the terminal's emulator without a program behind it, so links and find of `071`
work in it (R9). `coris_ui` draws the card, chip, list, tab and questions.

## Decided with the user (2026-12-23)

The spec is updated for all three.

1. **A state "Ended"** for a command whose result the agent does not report (R4).
2. **No SSE servers for Claude Code**: version 2 has no such transport (`051`, R2).
3. **The spec's assumptions** say what was tried: version 2, monitors that can be stopped, output from
   Codex, no reason for a turn the agent starts.

The move to version 2 is about half of the work and changes no task on screen. It can be merged on
its own (step 1 below).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new crate. `agent-client-protocol` 5.9 with one more feature,
`unstable_protocol_v2`; `alacritty_terminal` 0.26; `base64` 0.22, already used by `coris_agent`;
`gpui-kit` 0.13. Adapters: Claude Code 0.117.1 and Codex 2.14.1, the pins of today, have version 2.

**Storage**: SQLite schema 14, table `session_task` (data model).

**Testing**: unit tests in `coris_agent`, `coris_terminal` and `coris_workspace`; the fake agent over
both versions; recorded conversations of the real adapters; GPUI window tests. See
[quickstart](./quickstart.md).

**Target Platform**: macOS and Linux.

**Project Type**: desktop app.

**Performance Goals**: an end shown within 1 s of its report (SC-001); output drawn at most 10 times
a second; 10,000 lines a second for a minute with at most 5 MB more memory (SC-004).

**Constraints**: 1 MB of output per task in memory, 200 lines and 64 KB saved; no file of an agent is
read; `unsafe` forbidden.

**Scale/Scope**: a handful of tasks per session, tens of sessions; one new tab kind, one list, about
ten questions.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Life of a task, what holds the idle stop and what questions name are in `coris_agent::tasks` and the driver; the emulator in `coris_terminal`. |
| II. Core logic is tested | yes | Tests with each module; driver tests over both versions; window tests per story. |
| III. Untrusted until the user says | yes | Requests in turns the agent starts pass the same `Policy`. Output cannot answer, copy or run anything (R9). |
| IV. No credentials | yes | Names and output stay out of logs and notifications. Recordings are cleaned of accounts before they are committed (R11). |
| V. Protocols behind our own types | yes | Version 2 lives in `acp/v2.rs`; `tests/boundary.rs` already covers `acp/`. |
| VI. Simplicity | yes | No crate or trait. Two versions behind `Conn` are two concrete uses: built-in agents, and agents the user added. |

## Project Structure

### Documentation (this feature)

```text
specs/073-background-tasks/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── acp-v2.md        # what each message becomes
│   ├── core-api.md      # coris_agent, coris_terminal, coris_workspace
│   └── ui.md            # texts, list, tab, questions
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                    # unstable_protocol_v2
crates/coris_agent/src/acp.rs                 # Conn over both versions, shared types
crates/coris_agent/src/acp/v1.rs              # today's connection, moved
crates/coris_agent/src/acp/v2.rs              # version 2 (contracts/acp-v2.md)
crates/coris_agent/src/tasks.rs               # BackgroundTask, TaskOutput, TaskList, ending
crates/coris_agent/src/driver.rs              # turns not ours, stop_task, IdleClock, close
crates/coris_agent/src/conversation.rs        # Entry::SelfStarted
crates/coris_agent/src/saved.rs               # tasks as parts of a save
crates/coris_agent/src/process.rs             # output kept out of the protocol log
crates/coris_agent/src/testing.rs             # the fake agent over version 2, new steps
crates/coris_agent/tests/{acp_versions.rs,fixtures/acp/}   # recordings compared (FR-002)
crates/coris_terminal/src/{lib,process}.rs    # Terminal::output, feed, plain_tail
crates/coris_workspace/src/{state,session_writer}.rs       # schema 14
crates/coris_ui/src/background_tasks.rs       # card, chip, list
crates/coris_ui/src/task_output.rs            # the output tab
crates/coris_ui/src/{chat,composer,sessions,agent_sessions,dialog,windows,worktree_run,adapter_updates,mcp_popover,lib,visual}.rs
docs/ARCHITECTURE.md                          # versions, tasks, idle stop, dependency (FR-015)
specs/{027-agent-sessions,051-*,052-*}/       # what this changes in them
```

**Structure Decision**: tasks belong to `coris_agent`, beside sub-agents, not to `coris_project`'s
tasks or `coris_terminal`: the agent owns the process, Coris only reports it. In names, "task" of
`033` stays in `tasking.rs` and `tasks_panel.rs`; the new files say `background_tasks`.

## Order of work

1. **Version 2, nothing visible.** Move today's connection to `acp/v1.rs`; write `acp/v2.rs`; run the
   driver's tests over both; record and compare; walk through step 8 of the quickstart. Built-in
   agents switch only when the comparison passes.
2. **US1**: `tasks.rs`, listing and ends, card, chip, list, sidebar; saving (schema 14).
3. **US2**: stop one task.
4. **US3**: the clock, closing the agent's session, every question of R10, restored tasks.
5. **US5**: turns the agent starts. Before US4, since it already happens today.
6. **US4**: `Terminal::output`, the tab.
7. **Close**: documents, SC-004 measured, full gates, by-hand checks with both agents.

## Risks

| Risk | Handling |
|---|---|
| Version 2 is a preview and may change under an adapter the user updates (`061`) | The pin is the tried version and "Use pinned version" goes back to it. An unknown message is ignored. The comparison runs again at each bump of a pin. |
| Moving the built-in agents breaks something that works | Step 1 stands alone, with the recordings, the driver's tests over both versions and the walk through seven earlier specs. |
| A turn's end is missed, and the session stays Running | Only an `idle` with a stop reason ends a turn; the process's exit and Stop still do, as today. Driver tests with repeated and reordered states. |
| End session leaves a task running in the shared process | `close` now sends `session/close`; a test looks for it. |
| Coris says "Finished" for a failed run | Without a result the state is "Ended" (R4). |
| A question is forgotten on some way to end a session | One function in `Shell` ends sessions, and it takes the answer; window tests go through the table of R10. |

## Complexity Tracking

None.
