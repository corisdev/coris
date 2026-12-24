# Feature Specification: Problems from tasks, and tasks from tasks.json

**Feature Branch**: `feat/076-task-problems` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Problem matchers: put the errors in a task's output into PROBLEMS, useful also when language servers are off; and user-defined tasks read from `.vscode/tasks.json`, run only in a trusted folder"

**Design reference**: `shoaldev/shoal-design` @ `0084a46`

**Screens**: `screens/Tasks.dc.html` (the task tree and the runs), `screens/Main.dc.html` (the PROBLEMS panel, the error line, the status bar counts). No new screen.

**Depends on**: `033-tasks` (sources, runs, trust), `019-lsp` (PROBLEMS, the drawing of problems in the editor). `071-terminal-links-find-split` finds file names in terminal output; both should read paths the same way.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`033-tasks` left out problem matchers, user-defined tasks and task dependencies. This feature adds them.

| Left out | Where it goes |
|---|---|
| Results of single tests | `077-test-explorer` |
| A task file of Coris's own | Not planned: `.vscode/tasks.json` is in many repositories already |
| Tasks of the user for every workspace | A later spec |
| Matchers added by VS Code extensions | Not possible without extensions; an unknown name is reported (FR-010) |
| Starting a task when a folder opens (`runOn: folderOpen`) | Never (constitution III) |
| Editing `tasks.json` with a form | Not planned; "Open definition" opens it in the editor |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Which tasks give problems? → A: All of them. A task that names no matcher is read with the built-in ones, and a line counts only when it has the exact form of a known tool and names a file that exists. Cargo and npm tasks then work with no setup.
- Q: How long do problems from a task stay? → A: Until the same task runs again, or the user clears them. They say which run they come from, because fixing the code does not remove them.
- Q: The same error from a language server and from a task? → A: One row, the server's, as it follows edits.
- Q: Does a task that needs something Coris does not have still show? → A: Yes, disabled, with the reason. A task that vanished without a word would look like a fault.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See a task's errors in PROBLEMS (Priority: P1)

A developer runs `cargo build` in a folder with language servers off. Its errors are listed in PROBLEMS and marked in the code.

**Why this priority**: An error list works in every folder, also one where no server is wanted, and saves reading a long output.

**Independent Test**: With servers off, run a Cargo build with two errors and a warning: PROBLEMS lists the three, a click opens the file at the line and column, and fixing them and building again empties the list.

**Acceptance Scenarios**:

1. **Given** a task that prints an error in a known form, **When** the line is printed, **Then** PROBLEMS lists it within a second, before the task ends, under its file, with severity, message, the task as its source, line and column (`019` US3.2).
2. **Given** such a problem, **When** its file is open, **Then** it is drawn in the code as a server's problem is (`019` US2), and F8 reaches it.
3. **Given** servers off for the folder and problems from tasks, **When** PROBLEMS shows, **Then** it lists them, with the "Turn on for <folder>" line below; the status bar counts them.
4. **Given** a run that ended, **When** the same task starts again, **Then** its old problems go at once; those of other tasks stay.
5. **Given** problems from tasks, **When** the user presses "Clear Task Problems" in PROBLEMS, **Then** they go; those of servers stay.
6. **Given** a failed run that gave problems, **When** its row under RUNNING AND RECENT renders, **Then** it shows their number, and a click on the number opens PROBLEMS.
7. **Given** a problem from a task, **When** the user presses "Send to agent", **Then** it works as for a server's problem (`019` US3).

---

### User Story 2 - Run the tasks of tasks.json (Priority: P1)

A repository made in VS Code has its build and start commands in `.vscode/tasks.json`. They are in the Tasks view, ready to run.

**Why this priority**: Without it, a team's own commands are missing from a view that promises the folder's tasks.

**Independent Test**: Open a folder whose `tasks.json` has a shell task with arguments, a working directory and a variable: it is listed, nothing runs; press Run: the command runs in that directory with the variable filled in.

**Acceptance Scenarios**:

1. **Given** a folder with `.vscode/tasks.json`, **When** the Tasks view lists it, **Then** a source "Tasks" with ".vscode/tasks.json" in muted text comes first, with one row per task: its label and its command.
2. **Given** a task, **When** it runs, **Then** its command, arguments, working directory and environment are those of the file, with the part for the user's system (`linux`, `osx`) applied.
3. **Given** a command with variables, **When** it runs, **Then** those of the table below are filled in from the active editor and folder.
4. **Given** a task that asks for input (`${input:…}`), **When** it runs, **Then** Coris asks for the text or the choice first, with the file's description and default; Escape runs nothing.
5. **Given** a task marked `hide`, **When** the view lists, **Then** it is not shown, but tasks that depend on it can use it.
6. **Given** a folder that is not trusted, **When** the user presses Run, **Then** the "Trust and continue" dialog asks first (`033` FR-007).
7. **Given** a change to the file, **When** it is saved, **Then** the list follows within 2 seconds.

---

### User Story 3 - Tasks that need other tasks (Priority: P2)

"Start all" starts the database, then the server and the site side by side.

**Why this priority**: Common in real files, but single tasks are useful before it.

**Independent Test**: A task that depends on two others in sequence runs them in order; when the first fails, the second and the task itself do not run.

**Acceptance Scenarios**:

1. **Given** a task with `dependsOn`, **When** it runs, **Then** those tasks run first, side by side, or one after another with `dependsOrder: sequence`, each in its own terminal and with its own row.
2. **Given** one of them fails, **When** it ends, **Then** what waits for it does not run, and its row says "Not run: <task> failed".
3. **Given** a background task (`isBackground`) with a matcher that knows when it is ready, **When** it is ready, **Then** what waits for it starts, though it still runs.
4. **Given** Stop on the task that started the others, **When** pressed, **Then** those not started yet do not start; those running go on and have their own Stop.
5. **Given** tasks that depend on each other in a circle, or on one that does not exist, **When** the user presses Run, **Then** nothing runs and a message names them.

---

### User Story 4 - Matchers and watchers (Priority: P2)

A task names its matcher, or runs a watcher that builds again on each save.

**Why this priority**: The built-in forms cover the usual tools; this covers the others.

**Independent Test**: A task with a matcher of its own turns lines like `ERR a.txt(3): msg` into problems. A `tsc --watch` task: fixing the error and saving empties the list without a new run.

**Acceptance Scenarios**:

1. **Given** a task with a built-in matcher name, **When** it runs, **Then** only that matcher reads its output; an empty list turns reading off.
2. **Given** a matcher written in the file, with one or several line patterns, a severity, an owner and a base for paths, **When** the task runs, **Then** it is used as VS Code uses it.
3. **Given** a watcher whose matcher has a begin and an end line, **When** a new round begins, **Then** the problems of the round before go when the new round ends, not before, so the list does not flicker.

### Edge Cases

- **Coloured output, and lines the terminal wraps**: read as the program wrote them.
- **A path with no file behind it, or outside the folder**: not a problem. A file of a dependency is listed but opened read only.
- **A run in a session's worktree** (`033` FR-016): paths belong to the worktree; the problems show for its files, not the folder's.
- **Edits after the run**: a problem's place moves with the text, as a server's does; one whose line is deleted goes.
- **A very long list**: 1,000 problems per run are kept; the panel says "First 1,000 shown".
- **A file with comments or trailing commas**: read as VS Code does. One that cannot be read shows "Could not read tasks.json" with the reason (`033` Edge Cases).
- **An old file (`version` 0.1.0)**: the same row, with "Written for an old version of VS Code".
- **A workspace file from VS Code with tasks in it**: not read; only the folder's own file is.
- **A task typed into a terminal by hand**: gives no problems, only tasks do.
- **`npm` tasks in the file**: run the script as `033` does. Other task types that an extension provides are shown disabled.
- **A password input** (`password: true`): the field hides the text, and it is used for that run only.

## Requirements *(mandatory)*

### Functional Requirements

**Problems**

- **FR-001**: The output of every task run MUST be read for problems by the matcher the task names, else by the built-in ones: Rust (`rustc`, Cargo), TypeScript, ESLint (both of its usual forms), GCC and Clang, and Go.
- **FR-002**: Without a named matcher, a line MUST count only when it has the full form of one tool and its file exists in the folder.
- **FR-003**: PROBLEMS, the marks in the code, F8 and the status bar counts MUST show problems of servers and tasks together, each with its source, whether servers are on or off.
- **FR-004**: Problems with the same file, line, severity and message from a server and a task MUST show once, as the server's.
- **FR-005**: Problems of a run MUST go when the same task runs again, when the user clears them, or when the folder leaves the workspace; they MUST NOT be saved.
- **FR-006**: Reading output MUST NOT slow the terminal or block the window, whatever the patterns and the output are; a pattern that cannot be used safely MUST be refused with the reason on the task's row.

**tasks.json**

- **FR-007**: `.vscode/tasks.json` at a folder's root MUST be a source of `033`, listed by reading it only. Nothing in it MUST start by itself, `runOn: folderOpen` included.
- **FR-008**: These parts MUST work: `label`, `type` (`shell`, `process`, `npm`), `command`, `args`, `options` (`cwd`, `env`), `linux` and `osx`, `hide`, `isBackground`, `dependsOn`, `dependsOrder`, `problemMatcher` and `inputs` (text and choice). Parts about how VS Code shows terminals MUST be ignored without a message.
- **FR-009**: These variables MUST work: `workspaceFolder`, `workspaceFolderBasename`, `file`, `relativeFile`, `fileBasename`, `fileBasenameNoExtension`, `fileExtname`, `fileDirname`, `cwd`, `lineNumber`, `selectedText`, `pathSeparator`, `env:<name>` and `input:<id>`. One that needs an open file MUST stop the run with a message when none is open.
- **FR-010**: A task that uses another variable, an extension's type or an unknown matcher name MUST be listed; for the first two it is disabled with the reason, for the last it runs and its row says that its problems are not read.
- **FR-011**: A value filled into a command, such as a file name or selected text, MUST NOT be able to run as a command of its own.
- **FR-012**: An answer to an input MUST NOT be saved or logged; a password's MUST NOT be shown (constitution IV).
- **FR-013**: The trust, terminal, Stop and "Send to agent" rules of `033` MUST hold for these tasks, and for each one started by another.

**Design of the change**

- **FR-014**: Reading the file, filling variables, ordering dependent tasks and matching output MUST live in core crates and be tested without a window, with samples of real output per tool (constitution I, II).
- **FR-015**: Task output and problems MUST NOT be logged or sent anywhere (constitution IV).
- **FR-016**: Window tests MUST cover problems of a task in PROBLEMS and in the code with servers off, their clearing, an input prompt, a disabled task and a chain that fails.
- **FR-017**: The same change MUST update `033` (Out of scope), `019` (US3, FR-010) and `docs/ARCHITECTURE.md`.

### Key Entities

- **Problem**: file, place, severity, message, and its source: a server, or a task and its run.
- **Matcher**: name, line patterns, severity, owner, base for paths, and for a watcher its begin and end lines.
- **Task**: as in `033`, plus its environment, variables, inputs, matcher, what it depends on, and why it is disabled if it is.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| PROBLEMS source text | "rust-analyzer" | A task's name for its problems | Says which run to repeat |
| "Clear Task Problems" | Not drawn | An action in the panel's heading, only while there are any | They do not go by themselves |
| Number of problems on a run's row | Not drawn | After "exit <code>" | The way from the run to its errors |
| Input prompt | Not drawn | The quick pick of `008` | Same as Run Task… |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: For recorded output of each built-in tool, every error and warning is found with the right file, line and column, and output of passing runs and of other programs gives none.
- **SC-003**: Opening and listing a folder whose `tasks.json` starts tasks on open starts no process, in 100% of test runs.
- **SC-004**: A task that prints 100,000 lines takes at most 5% longer with reading on than off, in a release build.
- **SC-005**: File names and selected text holding shell characters run nothing of their own, in tests.
- **SC-006**: From a failed build, a developer reaches the first error in the code in two clicks.

## Assumptions

- Files of real projects use mostly the parts of FR-008; the others can follow when asked for.
- Matcher patterns are written for JavaScript; the few forms Coris cannot run are refused by FR-006.
- User Stories 1 and 2 are independent and can ship in either order.
