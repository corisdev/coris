# Implementation Plan: Problems from tasks, and tasks from tasks.json

**Branch**: `feat/076-task-problems` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `0084a46`: `screens/Tasks.dc.html`, `screens/Main.dc.html`.

## Summary

A task's terminal hands a copy of its bytes to a thread, where `coris_project::problems` turns lines into
problems (R1–R4). They go into the store of `coris_lsp` that already feeds PROBLEMS, the marks in the code, F8
and the counts, so each of these shows both kinds without a second path (R5). `coris_project::tasks::vscode`
reads `tasks.json`; `fill` puts variables in as environment variables, so that no value is ever shell text (R6);
`chain` decides what may start when (R7). `coris_ui` asks for inputs, starts terminals and draws.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `regex` and `jsonc-parser` are already used by `coris_project`.

**Storage**: none. Problems, answers and chains are in memory only (FR-005, FR-012).

**Testing**: unit tests in the core crates, with recorded output per tool; GPUI window tests (FR-016); an ignored
release measurement for SC-004.

**Target Platform**: macOS and Linux. **Project Type**: desktop app.

**Performance Goals**: a problem listed within a second (US1.1); at most 5% on 100,000 lines (SC-004).

**Constraints**: the terminal's reader thread only copies bytes; no matching on the UI thread; at most 8 MB of
output wait to be read, 16 KB of a line are looked at, 1,000 problems are kept per run.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Matching, reading, filling and ordering are in `coris_project`, the merged list in `coris_lsp`, the copy of the output in `coris_terminal`. |
| II. Core logic is tested | yes | Unit tests with each; window tests per story. |
| III. Untrusted until the user says | yes | Listing only reads. `runOn` is not looked at. Run goes through `when_trusted`. Filled values are never shell text. |
| IV. No credentials | yes | Answers live until the run starts; rows, messages and "Send to agent" use the command as the file writes it. |
| V. Protocols behind our own types | yes | `coris_lsp` takes problems in its own type; nothing of `lsp_types` is added to its API. |
| VI. Simplicity | yes | No crate, trait or dependency. |

## Structure

```text
crates/coris_terminal/src/tap.rs            # NEW: the copy of a program's output (R1)
crates/coris_project/src/problems.rs        # NEW: Reader: lines to problems, rounds (R2, R4)
crates/coris_project/src/problems/{lines,matcher,builtin}.rs   # NEW (R2, R3)
crates/coris_project/src/tasks/vscode.rs    # NEW: tasks.json (R8)
crates/coris_project/src/tasks/fill.rs      # NEW: variables (R6)
crates/coris_project/src/tasks/chain.rs     # NEW: dependent tasks (R7)
crates/coris_project/src/tasks.rs, tasks/runs.rs   # the source, waiting and not run
crates/coris_lsp/src/{diagnostics,registry}.rs     # problems of tasks beside those of servers (R5)
crates/coris_ui/src/task_problems.rs        # NEW: reads a run, PROBLEMS' folder, clear
crates/coris_ui/src/task_launch.rs          # NEW: tasks.json: inputs, chain, terminals
crates/coris_ui/src/task_prompt.rs          # NEW: one input (R9)
crates/coris_ui/src/{tasking,tasks_panel,problems,lsp,terminals,lib}.rs
docs/ARCHITECTURE.md, specs/{019-lsp,033-tasks}/spec.md   # FR-017
```

## Risks

| Risk | Handling |
|---|---|
| A program's own output looks like a tool's | Without a named matcher a line needs the tool's full form and a file that exists in the folder |
| A shell with other quoting (fish, nu) | Values are variables, not quoted text; a wrong guess of the quotes splits a value or fails, and never runs it |
| A command that hands text to another interpreter (`sh -c`, `eval`, `ssh`) | A value with anything but plain characters is refused there, and nothing runs (R6) |
| A chain starts terminals while the user types | Those started later do not take the focus or the center |

## Changes made to the spec

None to its requirements. Where it leaves a choice open, the choice is in [research.md](./research.md).
