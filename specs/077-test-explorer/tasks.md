# Tasks: Tests: run one, see its result by the code (077)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R13),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/reporter.md](./contracts/reporter.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-016, FR-017 and the constitution. A core task includes its unit tests; each story ends with
its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and nothing unfinished
needed.

## Phase 1: Setup

- [X] T001 Work on branch `feat/077-test-explorer` (CONTRIBUTING.md), and check that `cargo test -p coris_project -p coris_agent -p coris_workspace -p coris_ui` passes before any change in `crates/`
- [X] T002 Try the marks' column in a throwaway change to `crates/coris_ui/src/editor.rs`: the decorations column made wider, the component's bar transparent, Coris's own bar and an element with a click beside it, placed from `row_bounds` in prepaint (R10). Look at scrolling, a wrapped line, a fold, a severity mark on the same line, and blame. Write what was seen, and the fallback if one is needed, into `specs/077-test-explorer/research.md`; correct T017 to match; drop the throwaway code
- [X] T003 Pin `tree-sitter` 0.27, `tree-sitter-rust` 0.24 and `tree-sitter-typescript` 0.23 in `Cargo.toml` at the versions already in `Cargo.lock`, and create `crates/coris_project/src/testing.rs` (module in `crates/coris_project/src/lib.rs`) with the types of `data-model.md`, "Finding". Each dependency goes into `crates/coris_project/Cargo.toml` with the first code that uses it (T004, T030)

## Phase 2: Foundational: Rust without a window (blocks every story)

- [X] T004 In `crates/coris_project/src/testing/rust.rs`, find packages, targets, modules and tests by R2, with `data-model.md` `Target.kind`, `data-model.md` `Package.tool`, `data-model.md` `Item.line` (the line of `fn` or `mod`), `data-model.md` `Item.kind`, `data-model.md` `Item.skipped` and `data-model.md` `Target.features`. Unit tests: a workspace above the folder, and two in it; `path`, `test = false`, `harness = false`, `autotests`, `required-features`; `mod x;` as `x.rs` and `x/mod.rs`, `#[path]`, inline modules; attributes of other libraries that end in `test`; `#[ignore]`; a file in two targets; a file with errors; test-like text in strings and comments
- [X] T005 In `crates/coris_project/src/testing.rs`, `list_tests`, `items_of` and `at_line` (`contracts/core-api.md`), with four parsing threads, `data-model.md` `TestId.package` as the manifest's directory and `data-model.md` `TestId.path`, empty for a target; and `crates/coris_project/tests/tests_no_process.rs` for SC-004, in the manner of `crates/coris_project/tests/tasks_no_process.rs`. Unit tests: ignored files, two packages of one name, an unreadable file counted in `data-model.md` `FolderTests.unread`, the innermost item at a line (needs T004)
- [X] T006 [P] In `crates/coris_project/src/tasks/fill.rs`, offer to the crate what holds a value in a variable when it is not made of plain characters, and its form in single quotes for showing (R5, "Values in a command"). Unit test with `sh`, `bash` and `zsh` where present: a quote, `$(…)`, a line feed and a leading `-` reach the program unchanged and run nothing
- [X] T007 In `crates/coris_project/src/testing/command.rs`, `commands` for Cargo by R4, giving `data-model.md` `TestCommand.shown`, `data-model.md` `TestCommand.script` and `data-model.md` `TestCommand.env` (needs T005, T006). Unit tests for FR-006: each row of R4's table; one name in two targets gives two commands; a module whose path is part of another test's name; one ignored test alone, and in a group; `--features` for a target, a package and a folder; names split at the limit; two Cargo workspaces in one folder; a package name with shell text in it
- [X] T008 [P] In `crates/coris_project/src/problems/lines.rs`, share `Lines` with `testing`, and hand over the content of the sequence `7077` with a limit of 64 KB while other strings are still dropped (`contracts/reporter.md`). Unit tests: cut at every byte, ended by BEL and by `ESC \`, over the limit, between two parts of one line
- [X] T009 In `crates/coris_project/src/testing/read.rs`, `Reader` for libtest by R6, with the limits of `data-model.md` `Failure.message`, `data-model.md` `Failure.expected` and `data-model.md` `Failure.actual`, and `data-model.md` `Failure.place` only for a line in the folder (needs T008). Record output in `crates/coris_project/tests/output/` for: pass, fail, ignored with and without a reason, `should_panic` in both failures, `assert_eq` with text over several lines, `assert_ne`, `Result` errors, a panic in another thread, with and without the thread's number, a printed `test x ... ok`, one thread, `exit(3)`, a stack overflow, a build error, several targets. Unit tests: the events of each, bytes cut anywhere, a gap
- [X] T010 In `crates/coris_project/src/testing/results.rs`, `Results` by R8 and `data-model.md`, "State of a test": `begin`, `apply`, `command_ended`, `of`, `failed`; `data-model.md` `TestResult.state`, with the result of a target itself; `data-model.md` `TestRun.before` put back on Stop, no build and an ended program; `data-model.md` `TestRun.end` with the difference of FR-008; one run at a time per folder or worktree; unknown tests added under their package with `data-model.md` `Item.line` 0 (FR-003) (needs T005, T007, T009). Unit tests: every arrow of the state diagram; a group's state for each mix; a program that ends with one and with several tests open; several commands and Stop in the first
- [X] T011 [P] In `crates/coris_project/src/watch.rs`, `watch_tree` and `unwatch_tree` (R9, `contracts/core-api.md`): one recursive watch on macOS, a batch of directories elsewhere. Unit tests: a change in a followed directory is reported once; one in `target` is not; a new directory shows as a change of its parent; releasing keeps the watches others hold
- [X] T012 In `crates/coris_project/src/testing.rs` and `crates/coris_project/src/testing/results.rs`, listing again (`list_tests` with the listing before) and `files_changed` (FR-004, FR-009), setting `data-model.md` `TestResult.out_of_date` (needs T010). Unit tests: a file changed, renamed, deleted, added in a new directory; only changed files are parsed; a file written just before a run leaves its result; one written after it, or deleted, does not; another package's results stay; results of tests that are gone are dropped
- [X] T013 [P] In `crates/coris_project/src/tasks/runs.rs`, runs that are not tasks: they do not become `last()` (R12). Unit test: Run Last Task still names the task that ran before a test
- [X] T014 Create `crates/coris_ui/src/testing.rs` (module in `crates/coris_ui/src/lib.rs`): list folders and worktrees in the background when the Tests view or a file that may hold tests is first opened (R1), follow them through T011 and T012 with 300 ms of rest and at most 1 s, from `on_fs_event` in `crates/coris_ui/src/lib.rs`; drop what leaves the workspace (needs T011, T012)
- [X] T015 In `crates/coris_ui/src/testing.rs` and `crates/coris_ui/src/task_problems.rs`, run a selection: `when_trusted`, a row in the run list named "test", a terminal for each command one after another with those after the first behind, the one tap read for problems by `$rustc` and for results, Stop for the whole run, a closed terminal as Stop, the note "Without unsaved changes", and "Tests are already running" (R7, R12, FR-005) (needs T007, T010, T013, T014). Window tests with a scripted terminal: a folder that is not trusted asks and Cancel runs nothing; two commands in order; Stop in the first starts no second; Run during a run starts nothing and says so; a build error is in PROBLEMS and no test has a result

**Checkpoint**: a selection can be run from a test and its results are kept. Nothing in the interface asks for it yet.

## Phase 3: User Story 1 — Run a test from the code (P1) 🎯 MVP

**Goal**: marks in the editor, the failure at its line, the mark's menu.

**Independent test**: open a Rust file with a passing and a failing test and run each from its mark: one shows passed,
the other failed with its message at the failing line, and only the chosen test ran each time.

- [X] T016 [US1] In `crates/coris_ui/src/icons/mod.rs`, `assets/icons/` and `crates/coris_ui/src/theme.rs`, the shapes and sizes of the marks from `screens/Tests.dc.html` and the `beaker` icon, with `assets/icons/README.md`
- [X] T017 [US1] Create `crates/coris_ui/src/test_marks.rs` and use it in `crates/coris_ui/src/editor.rs`: the column of R10 in files with tests, the agent bar drawn by Coris there, a mark on the first line of each test and group in the six looks of US1.1 and US1.5, with role, name and state (FR-010, FR-012); a click runs it. The open text is parsed again in the background 100 ms after an edit (R9) (needs T002, T015, T016)
- [X] T018 [US1] In `crates/coris_ui/src/test_marks.rs`, the failure: its first line after the end of the line that failed with the row's tint, in place of inline blame, at the test's first line when the place is not in the folder (FR-011); and the hover card on the message and the mark, with expected over actual, Run Again and Show Output
- [X] T019 [US1] In `crates/coris_ui/src/test_marks.rs`, the menu of a mark: Run, Show Output, Copy Command (US1.6); "Send to agent" comes with T028
- [X] T020 [US1] In `crates/coris_ui/src/{testing,menus,commanding}.rs` and `crates/coris_workspace/src/editor_menu.rs`, Run Test at Cursor, Run Tests in File and Run Last Test Again, in the palette and Settings › Keymap; the first two also in the editor's context menu at the place `084` FR-002 gives them, only in files with tests. Unit test of the menu's groups in `crates/coris_workspace/src/editor_menu.rs`
- [X] T021 [US1] Window tests in `crates/coris_ui/src/test_marks.rs` for US1.1–1.6: a mark in each state; only the clicked test is in the command; a failure at its line and in the card; the innermost test at the cursor; out of date after an edit and after a save; the menu. For FR-010: blame, agent lines, a warning and a mark on one line, in order and without overlap, and the text at the same place before and after a result; no column in a file without tests; a failure is not in PROBLEMS (FR-011)

**Checkpoint**: US1 works alone for Rust.

## Phase 4: User Story 2 — The Tests view (P1)

**Goal**: every test of the workspace with its last result, in the right sidebar.

**Independent test**: open a workspace with a Rust folder: its tests show and no process starts. Run All: the counts add
up to the tool's own summary.

- [X] T022 [P] [US2] In `crates/coris_project/src/testing/results.rs`, `rows` with `Filter` (text, and Failed only) and collapsed groups; labels by R2 without a last `tests`; the time of a target from `data-model.md` `TestResult.time` (US2.1, US2.5). Unit tests: order, worst state, both filters, tests added by a run; and the ignored release test `ten_thousand` for SC-005, listing and filtering
- [X] T023 [US2] In `crates/coris_workspace/src/{lib,menu}.rs`, `LayoutTab::Tests` and View › Tests after Tasks, with their tests; in `crates/coris_ui/src/{right_sidebar,workspace_actions,menus,lib}.rs`, `RightTab::Tests` with the `beaker` icon after Tasks, and Show Tests (needs T016)
- [X] T024 [US2] Create `crates/coris_ui/src/tests_panel.rs` from `screens/Tests.dc.html`, card 3: the title row with Run All, Run Failed, Filter, Refresh and Collapse All, the counts, a virtual list of the rows with their actions, Stop on running rows, "No tests found", a context menu on each row with every action of a mark, and a note when watching failed; click, arrows and Enter (US2.1–2.7, FR-012) (needs T022, T023)
- [X] T025 [US2] In `crates/coris_ui/src/{tests_panel,testing}.rs`, card 5 without the install message: "Did not build" with Show Problems, "Results may be incomplete" with both numbers and Show Output (FR-008); Run All Tests and Run Failed Tests in the palette
- [X] T026 [US2] Window tests in `crates/coris_ui/src/tests_panel.rs` for US2.1–2.7 and SC-004: opening the view starts nothing; Run on a group, Run All and Run Failed ask for the right tests; rows and counts change during a run; the Failed filter; a click opens the test or the line that failed; Stop puts results back; a worktree after its folder, run in its own directory; a row gone after its file is; after the window is opened again no result is there (FR-013)

**Checkpoint**: US1 and US2 work for Rust.

## Phase 5: User Story 3 — Hand failures to the agent (P1)

**Goal**: failing tests, with place, message and command, in the message box of the folder's session.

**Independent test**: with a session on the folder and two failing tests, press "Send failures": the message box holds
both and nothing is sent.

- [X] T027 [P] [US3] In `crates/coris_agent/src/lib.rs`, `FailedTest` and `test_failures_message` by R11, sharing the fence with `task_failure_message`. Unit tests: one and many; cut at the limit with the number left out and the command kept; a single message over the limit; backticks in a message; no place
- [X] T028 [US3] In `crates/coris_ui/src/{testing,tasking,tests_panel,test_marks}.rs`, "Send failures" beside the counts, "Send to agent" on a failed row, mark and card and for "Did not build", through the composer part of `send_run_to_agent` made common; disabled with "No session for <folder>" (US3.1–3.4, FR-014) (needs T019, T025, T027)
- [X] T029 [US3] Window tests in `crates/coris_ui/src/testing.rs` for US3.1–3.4 and SC-006: a draft in the box is kept before the text; nothing is sent; the session of a worktree gets the worktree's failures; no session; the output of a run is in no log (FR-015)

**Checkpoint**: Rust is complete. This can ship.

## Phase 6: User Story 4 — Vitest and Jest (P2)

**Goal**: the same for a TypeScript or JavaScript folder.

**Independent test**: in a folder with Vitest, run one test inside two nested groups: only it runs, and its result
shows by the code.

- [X] T030 [P] [US4] In `crates/coris_project/src/testing/script.rs`, find test files and their groups by R3, with `data-model.md` `Package.run_dir`, with the line of the call as `data-model.md` `Item.line`, and list them in `crates/coris_project/src/testing.rs`; add npm folders to `crates/coris_project/tests/tests_no_process.rs`. Unit tests: nested groups, `.skip`, `.only`, `.todo`, `.each`, `.for`, template and variable names as `data-model.md` `Item.kind` `Pattern`, `.ts` with `<T>x` casts, TSX, a test function that is not the tool's; the tool in the package, above it, both tools, none
- [X] T031 [US4] Create `crates/coris_project/src/testing/vitest.mjs`, `crates/coris_project/src/testing/jest.cjs` and `write_reporters` in `crates/coris_project/src/testing.rs`, by `contracts/reporter.md` (R7). Unit test: files are written once, and again when their content differs
- [X] T032 [US4] In `crates/coris_project/src/testing/command.rs`, commands for Vitest and Jest and `CannotRun` by R5 (needs T030, T031). Unit tests: names with every special character of a pattern; both separators; `v/a.test.ts` beside `sub/v/a.test.ts`; two files with and without a common pattern; a row made while running, beside a test its name could match; a test skipped in the code; the program in a parent's `node_modules`; not installed; Vitest 2 and Jest 26
- [X] T033 [US4] In `crates/coris_project/src/testing/read.rs`, `Reader` for the reporters' events, and rows made while running under their pattern's row in `crates/coris_project/src/testing/results.rs` (needs T031). Record output of Vitest 3 and 5 and Jest 30 in `crates/coris_project/tests/output/`. Unit tests: another run's value is ignored; "skipped" for a test not chosen is ignored; a file that does not load; totals that differ
- [X] T034 [US4] In `crates/coris_ui/src/{testing,toast}.rs`, the messages of US4.3 and US4.4: not installed, with Run install when the folder has that task, and too old, with both versions; Run off with a reason on a test skipped in the code (needs T032)
- [X] T035 [US4] Window tests in `crates/coris_ui/src/testing.rs` for US4.1–4.4, with a scripted terminal that writes recorded events: marks and tree of a TypeScript file; one test in two groups; real names under `it.each`; no terminal when the tool is missing or too old

**Checkpoint**: all stories work.

## Phase 7: Close

- [X] T036 Create `crates/coris_project/tests/tests_real_tools.rs`, ignored by default, for SC-002, SC-003, FR-006 and FR-007 as `quickstart.md` lists them; run it, and write the numbers into `specs/077-test-explorer/quickstart.md`
- [X] T037 Measure SC-005 in a release build with `ten_thousand`, the filter too, and by typing while a folder of that size is listed; the result in `specs/077-test-explorer/quickstart.md`
- [X] T038 [P] FR-018: `docs/ARCHITECTURE.md` (dependencies, the design of tests, watching a tree), `specs/033-tasks/spec.md` (Out of scope), `specs/035-menu-bar/spec.md` (View › Tests), and `specs/084-editor-context-menu/spec.md` where it says that the two items wait for `077`
- [X] T039 Add a `tests` view to `crates/coris_ui/src/visual.rs` and the list in `crates/coris_ui/examples/shot.rs`, compare it and the marks with `screens/Tests.dc.html`, and walk through "By hand" of `quickstart.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T040 Full gates (SC-001): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; set the status in `specs/077-test-explorer/spec.md`

## Dependencies

```text
Setup (T001–T003) → Foundational (T004–T015) → US1 (T016–T021) → US2 (T022–T026) → US3 (T027–T029) → US4 (T030–T035) → Close
```

- US2 needs only T016 of US1 (icons), so the two can go on side by side after it.
- US3 adds to the marks (T019) and the view (T025); T027 needs neither.
- US4's core (T030–T033) needs only Phase 2; its messages and window tests need US1 and US2.

## Side by side

| Phase | Tasks |
|---|---|
| Foundational | T006, T008, T011 and T013 beside T004 and T005 |
| US1 and US2 | T022 beside T017; T023 after T020, as both change `menus.rs` |
| US3 | T027 at any time after Setup |
| US4 | T030, then T031 (both change `testing.rs`), beside US1–US3 |
| Close | T038 beside T036 and T037 |

`crates/coris_ui/src/testing.rs` is changed by T014, T015, T020, T025, T028 and T034: these follow each other.

## Strategy

1. **MVP**: Phases 1 to 3. One Rust test runs from its mark and shows its result.
2. **First release**: with Phases 4 and 5, as the spec's Assumptions ask: stories 1, 2 and 3 ship together for Rust.
   T036 to T040 are done for Rust before it.
3. **Second**: Phase 6, then the checks of Phase 7 again for Vitest and Jest.
