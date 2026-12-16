# Implementation Plan: Tasks view

**Branch**: `feat/033-tasks` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/033-tasks/spec.md`

**Design reference**: `corisdev/coris-design` @ `adafc19` (`screens/Tasks.dc.html`, `screens/MenuBar.dc.html`). Current with the design repository's `main`.

## Summary

The Tasks icon of the right sidebar stops being a placeholder. The view lists, per workspace folder, the tasks its build files declare, runs one in a terminal on the user's click, keeps the running and recent runs on top, and hands a failed run's output to the folder's session. Everything that is not drawing lives in core crates and is tested without a window:

- `coris_project::tasks` (new module): the sources and their parsers (files only), the parsers of tool output and the one function that runs a tool on Refresh, the run list and its rules, the rows and the filter.
- `coris_workspace`: the tool-listed cache in the state database (schema 7); collapsed rows, pins and the Tasks tab in `Layout`.
- `coris_terminal`: `Terminal::interrupt` and `Terminal::kill` on the process group.
- `coris_agent`: the failure message and the choice of the target session.
- `coris_ui`: `tasks_panel.rs` (the view) and `tasking.rs` (the shell's side: trust, starting the terminal, the exit, Stop, sending, the menu items and the pickers), with small changes to the terminal list, the dialogs, the palette and the menus.

Decisions and their reasons are in [research.md](./research.md) (R1–R15); types in [data-model.md](./data-model.md); the core functions in [contracts/core-api.md](./contracts/core-api.md); the walk-through in [quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: New in `[workspace.dependencies]`: `toml = "1"` (already in `Cargo.lock` through GPUI) with the P1 sources; `saphyr = "0.4"` with the P3 sources (Taskfile, Compose), version checked when it is added. `coris_project` also gains `jsonc-parser` and `serde_json`, both already in the workspace; the tool run of R5 is `std::process`; `coris_workspace`, `coris_terminal` and `coris_agent` gain nothing. The crate graph of `docs/ARCHITECTURE.md` is unchanged (`coris_ui` already depends on all of them).

**Storage**: SQLite state database: table `task_cache` (schema 6 → 7); `Layout` JSON gains `collapsed_tasks`, `pinned_tasks` and `LayoutTab::Tasks`. Nothing is written in a folder. Runs and their output are memory only.

**Testing**: `cargo test`: per-format parser tests with sample and malformed files; the no-process test of SC-002; tool-output parsers on recorded output and `list_with_tool` on stub scripts; run list, rows, filter; failure message; target session; cache and migration; `/bin/sh` tests for `interrupt` and `kill`; `#[gpui_kit::test]` window tests with `program_factory("/bin/sh", …)` and the fake agent (R15).

**Target Platform**: macOS and Linux desktop. Signals are `#[cfg(unix)]` with the existing `ChildKiller` as the fallback; paths through `std::path`; the shell is the one `020` resolves.

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_project`, `crates/coris_workspace`, `crates/coris_terminal`, `crates/coris_agent`, `crates/coris_ui`, the root `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: the tree of 5 folders with every P1 source within 300 ms of opening the view (SC-003): listing on the background executor, one job per folder; a changed source file shows within 2 s (300 ms debounce on the existing watcher).

**Constraints**: no GPUI and no parser types in core APIs; `unsafe` forbidden; listing starts no process; tool listing only on Refresh in a trusted folder, 60 s limit, no shell; task output never logged or stored; a failure reaches an agent only through `AgentSessions::send` or the composer.

**Scale/Scope**: a handful of folders, tens of tasks per folder, at most 10 finished runs plus the running ones; 14 source kinds (4 in P1).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: parsing, tool listing, run rules, rows, filter, cache, message and target are in `coris_project`, `coris_workspace` and `coris_agent`; `coris_ui` draws rows, owns timers and dialogs, and forwards. |
| II. Core logic tested | Pass: every function of contracts/core-api.md has a test task; each source format has sample and malformed files (SC-001); interactive behaviour has window tests (SC-006). |
| III. Untrusted repositories | Pass: opening and listing read files only, checked by a test (SC-002); the first run and any tool listing in a folder that is not trusted ask with the `004` dialog; tool listing is on Refresh only; Compose status asks Docker on Refresh only; `asks first` tasks confirm; nothing is auto-approved for an agent: a failure is a user message. |
| IV. No credentials | Pass: nothing stored; output is kept in memory for the recent rows only and sent only on the user's action; "Send to agent" lets the user read it first. |
| V. Library types behind ours | Pass: `toml`, `saphyr`, `jsonc-parser` values stay inside `coris_project::tasks`; `nix` signals inside `coris_terminal`; runs refer to a terminal by a `u64`. |
| VI. Simplicity | Pass: no new crate or trait. Two dependencies, each used in the change that adds it; `toml` costs no new build. `dialog::trust_git` gains its text as a parameter instead of a second dialog. |

Re-checked after design: unchanged. No violations.

## Project Structure

### Documentation (this feature)

```text
specs/033-tasks/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── core-api.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code

```text
Cargo.toml                                   # workspace dependencies: toml; saphyr (P3)
crates/coris_project/Cargo.toml              # toml, jsonc-parser, serde_json; saphyr (P3)
crates/coris_project/src/lib.rs              # pub mod tasks
crates/coris_project/src/tasks.rs            # SourceKind, TaskSource, TaskDef, FolderTasks, TaskKey, list_folder, rows, filter
crates/coris_project/src/tasks/cargo.rs      # P1 parsers, one file each, tests beside them
crates/coris_project/src/tasks/npm.rs
crates/coris_project/src/tasks/just.rs
crates/coris_project/src/tasks/make.rs
crates/coris_project/src/tasks/more.rs       # P3: Taskfile, Compose, Composer, Deno, pyproject, Terraform
crates/coris_project/src/tasks/tool.rs       # P3: list_with_tool, gradle/rake/mix output, compose_running
crates/coris_project/src/tasks/runs.rs       # RunId, TaskRun, RunState, RunList, dir_in_worktree
crates/coris_project/tests/tasks_no_process.rs  # SC-002
crates/coris_project/tests/fixtures/tasks/   # sample files per source
crates/coris_workspace/src/state.rs          # schema 7: task_cache, StateStore::task_cache / save_task_cache
crates/coris_workspace/src/lib.rs            # Layout: collapsed_tasks, pinned_tasks; LayoutTab::Tasks
crates/coris_terminal/src/lib.rs             # Terminal::interrupt, Terminal::kill
crates/coris_terminal/tests/pty.rs           # their tests
crates/coris_agent/src/compose.rs            # task_failure_message
crates/coris_agent/src/lib.rs                # task_target, re-exports
crates/coris_ui/src/tasks_panel.rs           # TasksPanel: title row, recent rows, tree, footer, filter, keyboard, More menu
crates/coris_ui/src/tasking.rs               # impl Shell: list jobs, trust, run, exit, Stop, send, pins, menu handlers, pickers
crates/coris_ui/src/right_sidebar.rs         # the Tasks view_button and view
crates/coris_ui/src/lib.rs                   # RightTab::Tasks, the panel entity, FsEvent forwarding
crates/coris_ui/src/workspace_actions.rs     # layout <-> RightTab::Tasks, collapsed and pins
crates/coris_ui/src/terminals.rs             # TerminalTab.task; a task's tab stays open
crates/coris_ui/src/terminal_view.rs         # the end line of a task
crates/coris_ui/src/dialog.rs                # trust(body), confirm for "asks first"
crates/coris_ui/src/git_panel.rs             # caller of dialog::trust
crates/coris_ui/src/menus.rs                 # ShowTasks, RunTask, RunLastTask, ShowRunningTasks, StopTask
crates/coris_ui/src/palette.rs               # show_tasks picker
crates/coris_ui/src/icons                    # the Tasks icon, if missing
crates/coris_ui/src/visual.rs                # `tasks` for the shot example
docs/ARCHITECTURE.md                         # crates table, dependencies table, a "Tasks" design section, schema 7
```

**Structure Decision**: no new crate. The view follows the split of `search.rs` / `searching.rs`: an entity that renders and emits, and the shell's side that touches terminals, sessions and the state store.

## Phases

Each phase ends with the scoped tests and clippy of the crates it touched.

1. **Core listing, P1 (US1)**: dependencies; `tasks.rs` types; Cargo, npm, just and Make parsers with fixtures and malformed files; `list_folder`; `tree_rows` and the filter; the no-process test (SC-002).
2. **View, P1 (US1)**: `RightTab::Tasks`, the icon, `TasksPanel` with the tree, hover and selection, Enter, the footer, "No tasks found", background listing, layout round trip; window tests of the tree and its rows.
3. **Running (US1 8, US2)**: `Terminal::interrupt` / `kill`; `RunList`; `TerminalTab.task`, the end line, the tab that stays open; trust dialog before the first run; recent rows with the tick, Stop and its 5 s timer, click to show the terminal, the cap of 10; window tests of a passing and a failing run, Stop, and the dialog.
4. **Agents (US3)**: `task_failure_message`, `task_target`, `dir_in_worktree`; "Run and send failures", "Send to agent", the disabled state and tooltips, the worktree run, the ended-session edge cases; window tests with the fake agent (idle, in a turn, composer with a draft).
5. **Conveniences (US5)**: Filter, Refresh and the watcher's re-list, Collapse All, the More menu (Run in…, Copy command, Open definition, Pin), pins under the recent list, the Terminal menu items, View › Tasks and the pickers; their window tests.
6. **Other sources (US4)**: `saphyr`; Taskfile, Compose, Composer, Deno, pyproject, Terraform parsers; "asks first" confirmation; `task_cache` and schema 7; `list_with_tool`, the output parsers, Refresh with the trust dialog, "Press Refresh to list", "May be out of date", "<tool> not found", Compose status.
7. **Polish**: `docs/ARCHITECTURE.md`; the `tasks` shot against the design; spec Status and Deviations; the quickstart walk; the three quality gates.

## Open points for the spec

Found while planning; the plan follows the spec as written until they are decided (research R5, R7).

1. **Maven**: the tool lists nothing the file does not say; proposed to make it a parsed source that shows the lifecycle phases at once instead of a tool-listed one.
2. **Run in… › Active Terminal**: such a run cannot report its end, so it is not listed under RUNNING AND RECENT; proposed as an Edge Case.

## Complexity Tracking

No violations.
