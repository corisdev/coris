# Implementation Plan: Format on save with the project's own formatter

**Branch**: `feat/086-project-formatters` | **Date**: 2026-12-25 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/086-project-formatters/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `3ab61d3`: `screens/ProjectFormatter.dc.html` cards 1–6,
`screens/SettingsGeneral.dc.html`, `screens/SettingsGeneralWorkspace.dc.html`, `screens/CodeEdits.dc.html`.

## Summary

A new module `coris_project::formatter` finds the configuration by name, decides from trust and the user's answer
what may run, runs the project's own program with the editor's text on its input, and reduces the result to small
edits. `coris_workspace` keeps the answer beside the folder's trust. In `coris_ui` the waiting save of `075` asks
the formatter first and the language server only when the formatter does not handle the file; the question is a
toast with choices, and Settings › General gets one row. All three programs were tried: one short process per
save is enough, also for ignored files (R1, R3).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: `similar` 2.7, new in `[workspace.dependencies]` and used only in `coris_project`; it is
already built through `gpui-component` (R10). `serde` in `coris_project`, already in the workspace.

**Storage**: state schema 16 with `project_formatter` (R9). No new setting.

**Testing**: `cargo test` with a stub `node`; GPUI window tests; ignored tests with the real programs
([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux. `node` with a script path, so no `.cmd` or shell on Windows (R4).

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a file of 500 lines saved within 500 ms (SC-005); the programs take 37 to 84 ms of it here.

**Constraints**: the text is on disk within 2.5 s of a save whatever the program does (SC-004); no file
access on the interface's thread for finding; nothing runs before the answer; no process between saves.

**Scale/Scope**: three formatters, files of up to 5 MiB, four user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Finding, deciding, running, reading the outcome and comparing are in `coris_project::formatter`; the row in `coris_workspace`. `coris_ui` asks, waits and draws. |
| II. Core logic is tested | yes | Quickstart's core table; window tests per story (FR-019). |
| III. Untrusted until the user says | yes | Names and data are read, nothing runs, until the folder is trusted and the user agreed to that formatter. Only the database holds the answer. Program and file must be inside the folder. |
| IV. No credentials | yes | None involved. The environment is the one language servers get; error text is shown and not logged. |
| V. Protocols behind our own types | yes | No type of `similar` in the public API. |
| VI. Simplicity | yes | One module, one table, one dependency that is already built. An enum of three formatters, no trait. |

## Project Structure

### Documentation (this feature)

```text
specs/086-project-formatters/
├── spec.md
├── plan.md
├── research.md            # R1–R13
├── data-model.md
├── contracts/{core-api,ui}.md
├── quickstart.md
└── tasks.md               # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                 # similar
crates/coris_project/src/
├── formatter.rs                           # NEW: Formatter, Config, Answer, decide, handles
├── formatter/{program,run,edits}.rs       # NEW: finding and running it, outcome, edits
└── worktree_setup.rs                      # the group's kill becomes shared
crates/coris_project/tests/
├── formatter_no_process.rs                # NEW: finding starts nothing
└── formatters_real.rs                     # NEW, ignored: the three programs
crates/coris_workspace/src/state.rs        # schema 16, set_trusted deletes
crates/coris_ui/src/
├── formatting.rs                          # the save asks the formatter, then the server
├── project_formatter.rs                   # NEW: the question, answers, the row in Settings
├── toast.rs                               # choices
├── general_view.rs                        # the row's place, the hint of "Format on save"
└── {lib,visual}.rs                        # state of the window, the views for screenshots
docs/ARCHITECTURE.md                       # crate table, dependencies, Code edits, Session state
specs/075-lsp-code-edits/spec.md           # scope row, "Format on save"
site/content/docs/{editor/editing,reference/settings,reference/privacy}.mdx
```

**Structure Decision**: `coris_project` owns what one folder holds and already runs a folder's commands
(`worktree_setup`). `coris_lsp` stays unaware of formatters; `coris_ui::formatting` is where both meet.

## Design notes

**One wait.** `format_first` keeps its meaning. Its answer becomes edits, "leave as it is" or a reason, whether
from the formatter or the server, and `finish_save` handles them alike. The edits carry the mark of the text that
was sent; `make_format` compares with it instead of the text at the end, as a formatter has no document version.

**Order for one file.** Decide → run → formatted, unchanged or failed: write. Not handled: ask the server with the
time that is left, if "Format on save" is on. A failure never reaches the server (FR-012).

**The question** follows Save and Save All only. "Format on Save" formats the files of that save in the folder
whose text is still the saved one, and then saves them through the same path.

**Trust** is read again when the job is made, not only when the save starts.

## Order of work

1. **Core**: find and decide; program and run; outcome; edits. Then the table. The ignored tests with the real
   programs come here, since everything rests on R3.
2. **US1 and US2 together**: save through the formatter, then the toast's choices and the question.
3. **US3**: the row in Settings.
4. **US4**: Format Document.
5. Documents (FR-020), gates, screenshots, checks by hand. US1 to US4 ship here.

## Risks

| Risk | Handling |
|---|---|
| A new version of a formatter answers in another way | An unknown answer is a failure: the file is saved as it is and the reason shows. Only oxfmt's "Unsupported file type" is matched by words |
| pnpm with a store shared by all projects links packages out of the folder | Refused as FR-018 asks, with a reason of its own (R4). If it turns out to be common, the rule needs a decision of the user |
| Biome 1: a kind turned off looks like an ignored file | Left as it is; the language server does not step in (R3) |
| Starting Node.js is slow the first time, over 2 s | Saved as it is, "did not answer in time"; the next save is fast |
| A plugin leaves its process group | Cannot be prevented; the question says it is code from the repository |

## Spec adjustments found while planning

1. **Assumptions**: Biome leaves ignored files alone when given the real path (R1).
2. **User Story 2.3**: two more reasons, "installed outside this folder" and "needs Node.js" (R4).
3. **SC-003**: for files with `\n` line ends, since other files keep their own (Edge Cases).
4. **User Story 2.6**: with Biome 1, a kind that is turned off is written as it is (R3).

Found when the spec was read again: which saves bring the question, what it formats after Save All, an open question
while the answer or the trust changes, two agreed formatters that meet, ignore files above the configuration, Save on
a file without changes, `package.yaml`.

## Complexity Tracking

No violation.
