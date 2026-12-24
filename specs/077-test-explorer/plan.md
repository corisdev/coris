# Implementation Plan: Tests: run one, see its result by the code

**Branch**: `feat/077-test-explorer` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `2392c37`: `screens/Tests.dc.html`, `screens/MenuBar.dc.html`, `screens/Tasks.dc.html`, `screens/Main.dc.html`.

## Summary

`coris_project::testing` finds tests by parsing source files (R1, R2), builds the command for a selection (R4, R5), and
turns a run's output into results (R6, R7). A run is a terminal of `033`; the copy of its output that `076` takes for
problems is also read for results. `coris_agent` writes the text for the agent. `coris_ui` adds the Tests view, the
marks and the failure beside the code, and the commands.

Reasons are in [research.md](./research.md) (R1–R13), types in [data-model.md](./data-model.md), functions in
[contracts/core-api.md](./contracts/core-api.md), what Coris and its reporters say to each other in
[contracts/reporter.md](./contracts/reporter.md), and the checks in [quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (1.100.1). Two small reporter
files in JavaScript, built into the program.

**Primary Dependencies**: new in `coris_project`: `tree-sitter` 0.27, `tree-sitter-rust` 0.24,
`tree-sitter-typescript` 0.23. All three are already built through `gpui-kit`, at these versions.

**Storage**: results in memory only (FR-013). The reporter files are written to Coris's data folder. The Tests tab
joins the saved layout.

**Testing**: unit tests in the core crates with recorded output of each tool; an integration test that listing starts
no process; GPUI window tests (FR-017); ignored tests that need real tools (SC-002, SC-003) or a release build (SC-005).

**Target Platform**: macOS and Linux. **Project Type**: desktop app.

**Performance Goals**: 10,000 tests listed within 2 s in a release build (SC-005). The trial parsed this repository
(314 files, 10 MB, 3,049 tests) in 0.45 s on one thread and 0.15 s on four. The tree follows a change within 2 s.

**Constraints**: no parsing on the UI thread; the terminal never waits for the reader; at most
30,000 characters of test names in a command.

**Scale/Scope**: about 9 new files; three tools; one new sidebar view.

## Constitution Check

*Checked before research and again after the design: no violation.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Finding, tree, commands, reading and results are in `coris_project`; the agent's text in `coris_agent`. The parsers come from the `tree-sitter` crates, not from `gpui-kit`. |
| II. Core logic is tested | yes | Tests come with each part, from recorded output; window tests per story. |
| III. Untrusted until the user says | yes | Listing only reads files, checked by a test. Every run starts with a click and goes through `when_trusted`. A missing tool is never downloaded: Coris starts the file in `node_modules/.bin`, not `npx`. |
| IV. No credentials | yes | Output is neither logged nor written to disk by Coris (R7). "Send to agent" fills the message box only. |
| V. Protocols behind our own types | yes | `tree-sitter` types stay private to `coris_project::testing`. |
| VI. Simplicity | yes | No crate and no trait: an enum of three tools. The dependencies are used in this change and pinned in `[workspace.dependencies]`. |

## Project Structure

### Documentation (this feature)

```text
specs/077-test-explorer/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/core-api.md, contracts/reporter.md
└── tasks.md                                     # made by /speckit-tasks
```

### Source Code

```text
crates/coris_project/src/testing.rs              # NEW: types, listing a folder (R1)
crates/coris_project/src/testing/rust.rs         # NEW: packages, targets, modules, tests (R2)
crates/coris_project/src/testing/script.rs       # NEW: Vitest and Jest files (R3)
crates/coris_project/src/testing/command.rs      # NEW: selection to commands (R4, R5)
crates/coris_project/src/testing/read.rs         # NEW: output to events: libtest, reporters (R6, R7)
crates/coris_project/src/testing/results.rs      # NEW: results, runs, rows, filter, out of date (R8, R9)
crates/coris_project/src/testing/{vitest.mjs,jest.cjs}   # NEW: reporters (R7)
crates/coris_project/tests/{tests_no_process,tests_real_tools}.rs  # NEW: SC-004; SC-002 and SC-003 (ignored)
crates/coris_project/src/problems/lines.rs       # shared with testing; hands over Coris's own sequence
crates/coris_project/src/tasks/{runs,fill}.rs    # runs that are not tasks; values held in variables
crates/coris_project/src/watch.rs                # watching a folder's tree (R9)
crates/coris_agent/src/lib.rs                    # test_failures_message (R11)
crates/coris_workspace/src/{lib,menu,editor_menu}.rs     # the tab, View › Tests, two context menu items
crates/coris_ui/src/tests_panel.rs               # NEW: the view
crates/coris_ui/src/testing.rs                   # NEW: listing, running, reading, commands, sending
crates/coris_ui/src/test_marks.rs                # NEW: marks, failure line, hover card, mark's menu (R10)
crates/coris_ui/src/{editor,task_problems,tasking,terminals,right_sidebar,menus,commanding,workspace_actions,toast,visual,theme,lib}.rs
crates/coris_ui/src/icons/mod.rs, assets/icons/  # the marks and the beaker
docs/ARCHITECTURE.md, specs/{033-tasks,035-menu-bar,084-editor-context-menu}/spec.md   # FR-018
```

**Structure Decision**: a module of `coris_project`, beside `tasks` and `problems`, whose parts it uses. It is named
`testing` because `tests` is what unit test modules are called.

## Order of work

1. Core for Rust: finding, commands, reading, results. Tested without a window.
2. Running from the shell, then the marks (US1), the view (US2), sending (US3). These ship together.
3. Vitest and Jest: finding, commands, reporters (US4).
4. Documents, then the checks with real tools and the release measurement.

## Risks

| Risk | Handling |
|---|---|
| libtest's text changes; its JSON form needs nightly | Recorded output per form; the counts are checked against the tool's summary, and a difference is shown (FR-008) |
| A test prints something that looks like a result | Results are read only between "running N tests" and the failures; the rest shows as a difference |
| macOS allows few watched paths: a tenth of the open-file limit | One recursive watch per folder there, filtered by known directories (R9) |
| The agent bar and the marks share one strip of the editor | Coris draws both in files with tests; a window test checks the order and that neither moves (R10) |
| Vitest's name filter changed its separator between major versions | The pattern accepts both forms; tried with 3.2.7 and 5.1.2 (R5) |

## Changes made to the spec

Agreed on 2026-12-24 and written into `spec.md` (Clarifications, Session 2026-12-24): a Rust test that ends the program,
time per target for Rust, the oldest Vitest and Jest, and the severity mark in FR-010. After `/speckit-analyze`: the
exception in FR-006, one run at a time, the order of states in a group, the line of a mark, and numbers for "quick".

## Complexity Tracking

Nothing to justify.
