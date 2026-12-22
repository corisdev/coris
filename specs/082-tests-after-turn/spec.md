# Feature Specification: Run tests after the agent's turn

**Feature Branch**: `feat/082-tests-after-turn` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Run the tests by itself after each turn of the agent, for folders where the user turned it on"

**Design reference**: `corisdev/coris-design` @ `2392c37`

**Screens**: `screens/Tests.dc.html` (the Tests view and its marks), `screens/Main.dc.html` (the end of a turn, the sessions list). The switch, its question and the line under a turn are not drawn; to be requested in `../coris-design` before the plan.

**Depends on**: `077-test-explorer`, which must be built first (finding, running, results, "Send failures"), `027-agent-sessions` (turns, worktrees). Works with `066-parallel-attempts`, whose Compare shows the last test run.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`077` shows whether tests pass when the developer asks. With three agents at work, asking after every turn is what gets forgotten. This feature asks for them.

| Left out | Where it goes |
|---|---|
| Sending failures to the agent by itself | Not planned: agent and tests could go round for hours, spending tokens with nobody watching (`027` FR-018) |
| Running on each save | A later spec, if asked for |
| Running tasks other than tests (lint, build) | A later spec |
| Sessions whose agent runs in a terminal | Not possible: Coris does not know when a turn ends there |
| Holding back a commit or a merge when tests fail | Not planned |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Is it on by default? → A: No. The user turns it on for one folder at a time, and is told what that means.
- Q: What does it mean? → A: Tests are code, and the agent may have just written them. Running them by itself runs that code without the question the agent's own commands would get. The dialog says so in plain words.
- Q: Can a repository turn it on? → A: No. The choice is kept in Coris's own database, like trust, never in a settings file (constitution III).
- Q: Which tests run? → A: Those of the packages with files changed in the turn, or all of the folder, as the user picks. The line names what ran, so that "passed" is not read as more than it is.
- Q: What if a new turn starts while tests run? → A: The run is stopped, and the tests run after that turn. Results from files that change meanwhile say nothing, and a build that holds the folder's lock would slow the agent down.
- Q: Do failures interrupt the user? → A: No window or tab opens. The turn's end and the session's row say it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know after each turn whether tests pass (Priority: P1)

The agent says it is done. Under its answer the developer reads "Tests of api · 41 passed · 2 failed" without having asked.

**Why this priority**: This is the feature.

**Independent Test**: With it on for a folder, let a fake agent change a file so that one test fails: when the turn ends the tests of that package run once, the line under the turn shows the failure, and the agent receives nothing.

**Acceptance Scenarios**:

1. **Given** it is on for the session's folder, **When** a turn ends normally and files of a package changed during it, **Then** the tests run in the session's working copy, its worktree if it has one.
2. **Given** such a run, **When** it goes on, **Then** a line under the turn reads "Running tests of api… 12s" with Stop, and afterwards "Tests of api · 41 passed · 2 failed · 12s" with Show and "Send failures".
3. **Given** the line, **When** the user presses Show, **Then** the Tests view opens with the filter "Failed" on, or without it when all passed.
4. **Given** failures, **When** the user presses "Send failures", **Then** the message box of that session gets them as in `077` US3; nothing is sent.
5. **Given** failures, **When** the sessions list renders, **Then** the session's row says "2 tests failed" until the next turn starts or a later run of its tests passes.
6. **Given** a turn that changed no file of any package, **When** it ends, **Then** nothing runs and no line shows.

---

### User Story 2 - Turn it on, knowing what it does (Priority: P1)

The developer turns it on for one folder, after reading what will run.

**Why this priority**: It runs code without a click, so it cannot ship without this.

**Independent Test**: Turn it on in a trusted folder: a dialog names the commands and the risk; Cancel leaves it off. In a folder that is not trusted it cannot be on.

**Acceptance Scenarios**:

1. **Given** the Tests view, **When** the user opens a folder row's menu, **Then** "Run After Each Turn" offers Off, Changed Packages and All Tests, with a check at the one in use; Off at first.
2. **Given** Changed Packages or All Tests picked while it was off, **When** the dialog opens, **Then** it names the folder and the command, and says: "Tests are code, and an agent may have written them. They will run after each turn without asking you." with Turn On and Cancel.
3. **Given** a folder that is not trusted, **When** the user picks either, **Then** the question of trust comes first, as for any run (`033` FR-007); without trust it stays off.
4. **Given** it is on, **When** trust is taken from the folder, **Then** it is off, and stays off when trust is given again.
5. **Given** it is on, **When** the Tests view renders, **Then** the folder's row shows a mark for it, with the choice in its tooltip.
6. **Given** a workspace opened again, **When** a turn ends, **Then** the choice still holds. In another copy of the repository it is off.

---

### User Story 3 - Several agents at once (Priority: P2)

Three sessions finish within a minute, each in its own worktree. Their tests do not bring the machine down.

**Why this priority**: Parallel sessions are common in Coris, and a full build each is heavy.

**Independent Test**: End turns of three sessions together: one run goes on at a time, the two others wait, and each session ends with its own result.

**Acceptance Scenarios**:

1. **Given** a run started by a turn, **When** another turn ends, **Then** its run waits, and its line reads "Tests wait for another run", with Run Now and Cancel.
2. **Given** a turn that starts in a session whose run waits or goes on, **When** it starts, **Then** that run is dropped or stopped, its line reads "Stopped: a new turn started", and tests run after the new turn, for the files changed since the last finished run.
3. **Given** attempts of `066`, **When** their tests have run, **Then** Compare shows those counts as the last run of each.

### Edge Cases

- **A queued message (`028`)**: the next turn starts at once, so tests run after the last one of the queue.
- **A turn the user stopped, or that failed**: nothing runs; the files count for the next turn that ends normally.
- **Background commands or subagents still at work (`073`, `049`)**: tests wait until the session's subagents end. They do not wait for background commands, which may be servers that never end.
- **A turn that starts by itself when a background task ends (`073`)**: a turn like any other.
- **The code does not build**: the line reads "Tests of api · did not build", with Show Problems and "Send to agent".
- **Tests that never end**: the run is stopped after 10 minutes; the line reads "Stopped after 10 minutes".
- **Worktree setup failed or was skipped (`065`)**: nothing runs; the line reads "Tests did not run: the worktree is not set up".
- **The test tool is not installed**: nothing is downloaded; the line says so, as in `077`.
- **Two sessions in the same working copy**: tests wait until neither is in a turn, and run once for both.
- **A run by the user goes on in that working copy**: the automatic one waits for it.
- **Tests that change files**: files a test run writes do not count as changes of the agent and never start another run.
- **Unsaved edits**: as in `077`, the line adds "without unsaved changes".
- **More than 5 packages changed**: the line reads "Tests of 7 packages", with their names in its tooltip.
- **The session is closed or Coris quits**: its run is stopped, as tasks are (`033`).

## Requirements *(mandatory)*

### Functional Requirements

**When**

- **FR-001**: Tests MUST run by themselves only for folders where the user turned it on in the dialog of User Story 2, only while the folder is trusted, and only after a turn that ended normally and changed files.
- **FR-002**: The choice MUST be kept in Coris's database per folder. No settings layer and no file of a repository MUST turn it on or change it (constitution III).
- **FR-003**: Each turn MUST cause at most one run, and a run MUST NOT cause another.
- **FR-004**: Files changed in a turn MUST count however the agent changed them, by edits or by commands; ignored files MUST NOT count.

**What**

- **FR-005**: Runs MUST be those of `077`: the same commands, terminals, results, marks and rows under RUNNING AND RECENT, which MUST say that a turn started them.
- **FR-006**: "Changed Packages" MUST run all tests of each package with a changed file, and the line MUST name the packages. It MUST NOT claim more: packages that depend on them are not run.
- **FR-007**: At most one automatic run MUST go on at a time in Coris. Runs the user starts MUST NOT wait for it.

**Showing**

- **FR-008**: The line under the turn MUST show the state, the counts and the actions of User Story 1. It MUST be saved with the session as text, without its actions once a later run has replaced its results.
- **FR-009**: An automatic run MUST NOT open a tab, move the focus, scroll the chat away from where the user reads, or show a notification of its own.
- **FR-010**: The line and the row's text MUST be told to screen readers, and tell passed from failed by words, not colour alone.

**Agents**

- **FR-011**: Nothing of a run MUST reach the agent unless the user sends it. Coris MUST NOT start a turn because of a result (`027` FR-018).
- **FR-012**: Test output MUST NOT be logged or sent anywhere (constitution IV).

**Design of the change**

- **FR-013**: Deciding whether a turn causes a run, for which packages, and the order of waiting runs MUST live in core crates and be tested without a window (constitution I, II).
- **FR-014**: Tests MUST prove that nothing runs when it is off, in a folder that is not trusted, after trust is taken away, and when a repository's files ask for it.
- **FR-015**: Window tests MUST cover turning it on with its dialog, a turn that breaks a test, a new turn during a run, two sessions at once, and "Send failures".
- **FR-016**: The same change MUST update `077` (Left out), `066` (where Compare's counts come from) and `docs/ARCHITECTURE.md`.

### Commands

| Command | Key | Where |
|---|---|---|
| Run Tests After Each Turn… | none | Palette (asks for the folder, then the choice), the folder row's menu in the Tests view |

### Key Entities

- **Choice**: a folder, and Off, Changed Packages or All Tests. Kept beside the folder's trust.
- **Automatic run**: the session and turn that caused it, its working copy, the packages, its state (waiting, running, done, stopped with the reason), and its test run of `077`.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| The line under a turn | Not drawn | Beside the summary of changed files | To be drawn before the plan |
| Menu of a folder row, its mark, the dialog | Not drawn | The menus and dialogs Coris has (`013`) | The same |
| "2 tests failed" in the sessions list | Not drawn here | As `066` writes "1 test failed" for an attempt | One wording for both |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: With it on, a developer learns that a turn broke a test without a single click.
- **SC-003**: In 100% of test runs, no test process starts in a folder where it was not turned on.
- **SC-004**: In 100% of test runs, the agent receives nothing that the user did not send.
- **SC-005**: With three sessions ending together, never more than one automatic run goes on, and each session gets its own result.
- **SC-006**: A run that goes on when a new turn starts is stopped within 5 seconds, the time a task gets to end (`033` FR-009).

## Assumptions

- `077` is built and used for a while first; what is learned there may change the choices here.
- A package's own tests are the best quick answer. The full answer is All Tests, or Run All in the Tests view.
- User Stories 1 and 2 ship together; 3 as well if sessions run in parallel, which they do today.
