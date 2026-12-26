# Feature Specification: Tests: run one, see its result by the code

**Feature Branch**: `feat/077-test-explorer` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented; the walk by hand of the quickstart in the running app, and a run on Linux, are still to do (T039)

**Input**: User description: "Test Explorer: list the tests of a folder, run one or many, show the result beside the code, and send failing tests to the agent"

**Design reference**: `shoaldev/shoal-design` @ `2392c37`

**Screens**: `screens/Tests.dc.html` (this feature), `screens/MenuBar.dc.html` (View › Tests), `screens/Tasks.dc.html` (runs under RUNNING AND RECENT), `screens/Main.dc.html` (the `beaker` icon after Tasks in the icon bar)

**Depends on**: `033-tasks` (terminals, trust, worktrees, the target session) and `076-task-problems` (compile errors from a run).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

An agent says "all tests pass". This feature lets the developer check that, test by test, and hand back what fails. Today `033` can only run a whole test task and send its whole output.

| Left out | Where it goes |
|---|---|
| Debugging a test | With a debugger, not planned yet |
| Coverage | A later spec |
| Running tests on each save | A later spec, if asked for; it runs code without a click |
| Running tests after each agent turn | `082`, only where the user turned it on |
| pytest, Go and other tools | A later spec, on the same parts |
| Rust doc tests, benches, `cargo nextest` | Later; a task still runs them |
| End-to-end tools (Playwright, Cypress) | Later |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Which tools first? → A: Rust's `cargo test`, then Vitest and Jest: the languages `033` puts first.
- Q: How are tests found before anything has run? → A: By reading the source files. Asking the tool would build and run the project's code just to show a list (constitution III). Tests that only exist while running, such as those a macro or a loop makes, appear after the first run.
- Q: Where do they run? → A: In a terminal, as a task does, so the user sees the real command and its output.
- Q: Which copy of the code is tested when a session has its own worktree? → A: The one the row belongs to. Worktrees are listed after their folder, as in the Tasks view.
- Q: Does a failing test go to the agent by itself? → A: No. "Send to agent" fills the message box and the user sends it, as `033` does.

### Session 2026-12-24

Found while planning ([research.md](./research.md)).

- Q: Which test failed when a Rust test ends the whole program? → A: The test only when it is known; otherwise its target. Tests run in parallel, and `cargo test` names one only once it has ended (R6).
- Q: How long did a Rust test take? → A: Only the time of its target is shown; the stable tool gives none per test (R6).
- Q: Which versions of Vitest and Jest? → A: Vitest 3 or newer, Jest 27 or newer. An older one gets a message and nothing runs (R7).
- Q: What of the severity marks of PROBLEMS beside the line numbers? → A: They keep their place, between the test mark and the line number (R10).

Found by `/speckit-analyze`.

- Q: Can "only the tests chosen" always be kept? → A: Except where the tool itself cannot tell two tests apart: tests of one Vitest or Jest file whose joined names are equal, or match the name of a row made while running (FR-006).
- Q: What happens to a click on Run while a run goes on in the same folder or worktree? → A: Nothing starts, and a message says "Tests are already running". It does not wait in a queue.
- Q: A test writes a file of its package while it runs. Is its result out of date? → A: Yes, by FR-009. That can say so once too often, but never keeps an old result as new.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Run a test from the code (Priority: P1)

The developer reads a test the agent wrote, clicks the mark beside it, and sees it pass or fail there.

**Why this priority**: It answers "does this test really pass?" where the question comes up.

**Independent Test**: Open a Rust file with a passing and a failing test, run each from its mark: one shows passed, the other failed with its message at the failing line; only the chosen test ran each time.

**Acceptance Scenarios**:

1. **Given** a file with tests, **When** it is open, **Then** each test, and each group of tests, has a mark on the line that names it (`fn`, `mod`, or the call of `it` or `describe`; not that of an attribute): not run, running, passed, failed or skipped, told apart by shape as well as colour.
2. **Given** a mark, **When** the user clicks it, **Then** that test or group runs, and only that.
3. **Given** a failed test, **When** its result arrives, **Then** its message shows at the end of the line that failed, and resting the mouse there shows all of it, with the expected and the actual value one above the other when the tool gives them.
4. **Given** the cursor inside a test, **When** the user runs "Run Test at Cursor", **Then** the innermost test or group around it runs.
5. **Given** a result, **When** the file changes after it, **Then** the mark turns to "out of date" and keeps its last result in its tooltip.
6. **Given** a right click on a mark, **When** the menu opens, **Then** it offers Run, Show Output, Send to agent (for a failed one) and Copy Command.

---

### User Story 2 - The Tests view (Priority: P1)

The right sidebar lists every test of the workspace with its last result.

**Why this priority**: The marks answer for one file; checking an agent's work needs the whole.

**Independent Test**: Open a workspace with a Rust folder and a Vitest folder: both show their tests and no process starts. Run All on one folder: its counts add up to the tool's own summary.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** the user selects Tests, after Tasks in the icon bar, **Then** a tree shows folder, then package, then file or module, then test, with the result of each and, on each group, the first of these that a test under it has: running, failed, not run, passed, skipped. So a tick on a group means that nothing in it failed or was left out.
2. **Given** a workspace just opened, **When** the view lists it, **Then** tests are found by reading files and nothing has run.
3. **Given** any row, **When** the user presses Run or Enter on it, **Then** what is under it runs; the title row has Run All, Run Failed, Filter, Refresh and Collapse All.
4. **Given** a run, **When** results arrive, **Then** rows change as each test ends, and the row under the title counts them: "41 passed · 2 failed · 1 skipped · 12s".
5. **Given** the filter "Failed", **When** it is on, **Then** only failed tests and the rows above them show.
6. **Given** a click on a test, **When** its file can be found, **Then** the file opens at the test; for a failed one, at the line that failed.
7. **Given** a run, **When** the user presses Stop, **Then** it ends as a task does (`033` FR-009), and tests without a result go back to what they were.
8. **Given** a run in a folder or worktree, **When** the user runs other tests of it, **Then** nothing starts and a message says "Tests are already running".

---

### User Story 3 - Hand failures to the agent (Priority: P1)

Two tests fail. The developer sends just those, with their messages, to the session working on the folder.

**Why this priority**: This is what a test list is for in Coris, and a short message about two tests is better than 200 lines of output.

**Independent Test**: With a session on the folder and two failing tests, press "Send failures": the message box holds both tests with file, line, message and the command that runs them, and nothing is sent.

**Acceptance Scenarios**:

1. **Given** a failed test, **When** the user presses "Send to agent" on it, **Then** the target session (`033` FR-011) shows, with the test's name, file and line, message and the command to run it again added to its message box.
2. **Given** a run with failures, **When** the user presses "Send failures" beside the counts (tooltip "Send failures to agent"), **Then** all of them are added as one text, at most 16 KB; when it is cut, it says how many are left out.
3. **Given** either, **When** the text is in the box, **Then** nothing is sent until the user sends it.
4. **Given** no session for the folder, **When** the row renders, **Then** the button is disabled with "No session for <folder>".

---

### User Story 4 - Vitest and Jest (Priority: P2)

The same for a TypeScript or JavaScript folder.

**Why this priority**: The second language Coris serves; it reuses everything above.

**Independent Test**: In a folder with Vitest, run one test inside two nested groups: only it runs, and its result shows by the code.

**Acceptance Scenarios**:

1. **Given** a folder whose `package.json` depends on Vitest or Jest, **When** it is listed, **Then** its test files are read for `describe`, `it` and `test`, with groups inside groups.
2. **Given** a test whose name is made while running (`it.each`, a variable), **When** it is listed, **Then** it is one row with its source text as name; after a run the real ones are under it.
3. **Given** the runner is not installed in the folder, **When** the user runs a test, **Then** nothing is downloaded, and a message offers the folder's install task (`033`).
4. **Given** Vitest older than 3 or Jest older than 27, **When** the user runs a test, **Then** nothing runs, and a message names the version found and the one needed.

### Edge Cases

- **The code does not build**: no test gets a result; the run says "Did not build", its errors are in PROBLEMS (`076`), and "Send to agent" sends those. Vitest and Jest build nothing: for them it says "Did not start".
- **Two tests with the same name** in different packages or files: told apart by package and file, in the tree and when run.
- **A test that ends the whole program** (a crash or `exit`): the one that was running is marked failed with "Ended the test program" when it is known: the tool names it, or it alone has no result. Otherwise its target (Rust) or file is marked so. Tests without a result go back to what they were.
- **Output that looks like a result line, printed by a test**: the counts are checked against the tool's own summary; when they differ, the view says so.
- **Ignored Rust tests and `it.skip`**: shown as skipped; running one by its own mark runs it, for Rust. For Vitest and Jest, Run is disabled there, and the tooltip says that the test is skipped in the code.
- **Many tests**: a folder with 10,000 is listed within 2 seconds (SC-005); a change of the filter shows within 100 ms, and scrolling draws only the rows in view.
- **A folder that is not trusted**: tests are listed; running asks first, as for any task.
- **The agent runs the tests itself**: Coris does not read results from its commands; the marks show only runs made in Coris.
- **The folder's build is locked by a running agent**: the run waits as Cargo does, and its terminal says so.
- **A test file that cannot be loaded** (Vitest, Jest): the file's row is failed, with the reason; its tests go back to what they were.
- **Unsaved edits**: the run uses the files on disk; when a file of the folder has unsaved edits, the run's row says "without unsaved changes".
- **A file renamed or deleted since**: its rows go within 2 seconds.

## Requirements *(mandatory)*

### Functional Requirements

**Finding**

- **FR-001**: Tests MUST be found by reading the folder's files, without starting any program (constitution III), in every package of a Cargo or npm workspace, skipping ignored files.
- **FR-002**: For Rust, functions marked as tests MUST be found, also with attributes of other libraries that end in `test`; for Vitest and Jest, the files their usual naming picks.
- **FR-003**: Tests a run reports that were not found by reading MUST be added to the tree under their package.
- **FR-004**: The tree MUST follow files that change within 2 seconds.

**Running**

- **FR-005**: Tests MUST run only when the user asks, with the folder's own tool, in a terminal of `033`, under its rules for trust, directory, worktree, Stop and environment. The run MUST be listed under RUNNING AND RECENT.
- **FR-006**: Running a selection MUST run the tests chosen and no others. Where the tool cannot take the selection in one command, more than one MUST be run, one after another. The only exception is two tests of one Vitest or Jest file that the tool cannot tell apart by name: both run, and both get their results.
- **FR-007**: Running MUST NOT change or add any file in the folder beyond what the tool itself does.
- **FR-008**: Results MUST appear as tests end, and MUST match the tool's own summary; if they do not, the view MUST say that results may be incomplete.
- **FR-009**: A result MUST turn "out of date" when any file of its package changes after the run started.

**Showing**

- **FR-010**: The marks in the code MUST have a place of their own: they MUST NOT cover the line number, the bar of agent lines, blame, the severity mark of PROBLEMS (`019`), or the light bulb of `075`. From left to right: blame when it is on, the agent bar, the mark, the severity mark, the line number, the light bulb. The place MUST be there only in files that have tests, so that a result never moves the code.
- **FR-011**: A failure MUST show at the line that failed when that line is in the folder, and at the test's first line otherwise. It MUST NOT be counted in PROBLEMS.
- **FR-012**: The tree and the marks MUST work by keyboard, and name the test and its state to screen readers.
- **FR-013**: Results MUST be kept while the window is open, not saved.

**Agents**

- **FR-014**: "Send to agent" MUST only fill the message box of the target session of `033` FR-011, and add nothing else.
- **FR-015**: Test output MUST NOT be logged or sent anywhere else (constitution IV).

**Design of the change**

- **FR-016**: Finding tests, building the command and reading results MUST live in core crates and be tested without a window, with samples of each tool's output (constitution I, II). A shared part for the tools is justified by the two kinds built here (constitution VI).
- **FR-017**: Window tests MUST cover the marks in each state, running from a mark and from the tree, a failure by the code, Run Failed, the filter, and sending failures.
- **FR-018**: The same change MUST update `033` (Out of scope), `035` (menu items) and `docs/ARCHITECTURE.md`.

### Commands

| Command | Key | Where |
|---|---|---|
| Run Test at Cursor | none | Palette, editor's context menu |
| Run Tests in File | none | Palette, editor's context menu |
| Run All Tests, Run Failed Tests, Run Last Test Again | none | Palette, the Tests view |
| Show Tests | none | View menu, after Tasks |

Keys can be set in Settings › Keymap (`017`).

### Key Entities

- **Test**: folder or worktree, package, file, place, name with its groups, tool, state and last result.
- **Result**: passed, failed, skipped or not run; time taken, when the tool gives it (for Rust only per target); message, expected and actual value, failing place; and whether it is out of date.
- **Test run**: the tests asked for, its commands and terminals, its counts, and whether it built.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Stop | In the row under RUNNING AND RECENT only | Also on the running rows of the tree | User Story 2, scenario 7 |
| Time of a Rust test | On each test's row and in its hover | On its target's row only | Stable `cargo test` gives none per test |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In this repository, the tests found by reading cover at least 95% of those the tool lists, and after a full run 100%.
- **SC-003**: For a fixed set of projects, the counts of every run equal the tool's own summary.
- **SC-004**: Opening a workspace and the Tests view starts no process, in 100% of test runs.
- **SC-005**: A folder with 10,000 tests is listed within 2 seconds in a release build. Meanwhile, and while the filter changes, no work on the UI thread takes longer than 100 ms.
- **SC-006**: From opening a test file, a developer knows whether a test passes in one click, and hands a failure to the agent in two more.

## Assumptions

- The tools keep the output Coris reads stable, or offer a form made for programs; which one to use is for the plan.
- One package's change can affect the tests of another; "out of date" looks only at the test's own package, to keep it simple.
- User Stories 1, 2 and 3 ship together for Rust; 4 can follow.
