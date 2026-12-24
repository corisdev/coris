# Feature Specification: Tasks view

**Feature Branch**: `feat/033-tasks`

**Created**: 2026-12-13

**Status**: Implemented (the walk of `quickstart.md` in the app, T048, and the visual check of the hover, running and failed rows are still to do; the tree was compared with the `tasks` shot). Two points of plan.md are open and built as written here: Maven is tool-listed, and a run in the active terminal is not tracked. See "Deviations in the build"

**Input**: A Tasks view in the right sidebar, after Source Control: the tasks each workspace folder already defines (Cargo, npm scripts, justfile, Makefile and other build tools), listed by reading their files, run in a terminal on the user's click, with the running and recent runs on top and a way to send a failed run's output to the session's agent. Nothing from the folder runs until the user presses Run; the only exception, listing tasks of tools that cannot be read without running them (Gradle, Maven, Rake, Mix), happens on Refresh. Depends on `003-main-shell` (the right sidebar's icon bar), `020-terminal` (where tasks run) and `027-agent-sessions` (sending failures to an agent).

**Design reference**: `shoaldev/shoal-design` @ `adafc19` (synced 2026-12-16: since `dae88b2`, `Tasks.dc.html` and `MenuBar.dc.html` changed only in the name Coris and in the shared chrome of the chat — the Answer chip in the sessions sidebar, the subagent block and the Agent map chip, the context ring and its popover — owned by `027`, `048` and `049`; the Tasks view, its icon and the Terminal menu's task items are unchanged)

**Screens**: `screens/Tasks.dc.html` (`Main` opened on the Tasks view: header, RUNNING AND RECENT, the folder › source › task tree, the footer line, the Tasks icon in the right sidebar's bottom bar); `screens/MenuBar.dc.html` (the Terminal menu's task items)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-16

- Q: With a session on its own worktree, where does "Run and send failures to the session's agent" run the task? → A: In the session's worktree, where the agent's changes are; plain Run in terminal always runs in the folder itself (User Story 3, scenario 6; FR-016).
- Q: Task output may hold secrets the task printed. Is a failure sent at once, or put in the composer for the user to read? → A: Both, by action: "Run and send failures" sends at once, since the user chose it before the run; "Send to agent" on a recent row puts the message in the session's composer and sends nothing (User Story 3, scenarios 2 and 7; FR-012).
- Since this spec was drafted, `028-chat-details` gave sessions a message queue. A failure sent to a session in a turn therefore waits in that queue instead of being refused with "Session busy" (User Story 3, scenario 4).

## Relation to other specs

- `003-main-shell`: the right sidebar's icon bar gains Tasks (play in a square), placed after Source Control. The bar, its active line and the view title row pattern are that spec's.
- `020-terminal`: a task runs in a terminal of the Terminal tab. Starting, showing and closing terminals are that spec's; this spec adds terminals started for a task and how they report the task's end.
- `027-agent-sessions`: "Send to agent" hands a failed run's output to a session as an ordinary user message. Sessions, their folders, their worktrees and their turns are that spec's.
- `028-chat-details`: a failure sent while the session is in a turn waits in that spec's message queue; the composer a failure is put in is that spec's too.
- `015-settings-permissions` and `004-git-panel`: the trusted folders and the "Trust and continue" warning dialog that guards the first time a restricted folder's code would run. This spec reuses both.
- `035-menu-bar`: the Terminal menu's Run Task…, Run Last Task, Show Running Tasks… and Stop Task…, and View › Tasks, are wired to this spec's behaviour (User Story 5). The menu itself is that spec's.
- `008-command-palette`: the pickers of User Story 5 use the palette's quick pick.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See and run a Cargo, npm, just or Make task (Priority: P1)

A developer opens the Tasks view and sees, per folder, the tasks the project already defines, read from its files. They run `cargo test` in a terminal with one click.

**Why this priority**: The four most common sources in the workspaces Coris targets (Rust and TypeScript), and running them without typing is the whole point of the view.

**Independent Test**: Open a workspace with a Rust folder (a `Cargo.toml` with two binaries and an alias, a `justfile`) and a TypeScript folder (`package.json` with scripts, a `Makefile`); the tree lists every task with its command, no process starts; press Run on `test`; a terminal opens in the folder and runs `cargo test`.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** it renders, **Then** the bottom bar shows the Tasks icon (play in a square) after Source Control, and selecting it shows the view titled "Tasks" with Filter, Refresh and Collapse All on the right of the title row.
2. **Given** a workspace, **When** the view opens, **Then** it shows a tree: one row per workspace folder (folder name, then the main language in muted text, "api Rust"), under it one row per source (name, then its file in muted text, "Cargo Cargo.toml"), under it one row per task (wrench, name, the command in muted mono).
3. **Given** a folder with a `Cargo.toml`, **When** it is listed, **Then** the Cargo source has build (`cargo build`), test (`cargo test`), clippy (`cargo clippy --all-targets`), one "run <binary>" per binary target (`cargo run --bin <binary>`) and one task per alias of `.cargo/config.toml`, shown as "alias · <expansion>".
4. **Given** a folder with a `package.json`, **When** it is listed, **Then** the "npm scripts" source has one task per entry of `scripts` with the script's text as its command, run with the package manager the folder's lockfile names (npm, pnpm, yarn or bun; npm when there is none), and an "install" task drawn dimmed with "install dependencies" as its text.
5. **Given** a folder with a `justfile` or a `Makefile`, **When** it is listed, **Then** each public recipe or explicit target is a task, with the first line of its body as the command; private recipes, pattern rules and special targets (such as `.PHONY`) are not listed.
6. **Given** any of these, **When** the folder is opened and listed, **Then** no program has been started: listing only reads files (constitution III).
7. **Given** a task row, **When** it is hovered or selected, **Then** three actions show on its right: Run in terminal, Run and send failures to the session's agent, More; Enter on a selected row is Run in terminal.
8. **Given** Run in terminal, **When** it is pressed, **Then** a new terminal opens in the Terminal tab, in the source's directory, running the command through the user's shell, and the task appears under RUNNING AND RECENT.
9. **Given** a folder without any known source, **When** the view renders, **Then** the folder row shows "No tasks found".
10. **Given** the footer, **When** the view renders, **Then** it reads "Read from the files of each folder. Nothing runs until you press Run."
11. **Given** a folder whose repository has linked worktrees (the ones Source Control lists after it, `git worktree`), **When** the view lists, **Then** each worktree follows its folder as a row of the same level, marked with the worktree icon and named by its directory, with the sources and tasks read from the worktree's own files (at the folder's place inside the repository); Run on one of its tasks runs in the worktree, and the list follows worktrees being added and removed.

---

### User Story 2 - Follow running and recent tasks (Priority: P1)

Runs stay visible on top of the view: what is running and for how long, what failed with which exit code, what passed and how long it took.

**Why this priority**: Without it, a run disappears into a terminal chip; seeing state at a glance is what makes the view better than typing the command.

**Independent Test**: Run a task that sleeps 3 s and exits 0, and one that exits 101; the first shows a spinner and elapsed time, then a check and "3s"; the second shows "exit 101" and "Send to agent".

**Acceptance Scenarios**:

1. **Given** a task was run, **When** the view renders, **Then** "RUNNING AND RECENT" sits above the tree with one row per run, newest first: "<task> <folder> · <command>".
2. **Given** a running task, **When** its row renders, **Then** it shows a spinner, the elapsed time updated every second ("1m 12s") and Stop.
3. **Given** Stop, **When** pressed, **Then** the task's process group is interrupted, and killed if it has not ended 5 seconds later; the row then shows how it ended.
4. **Given** a task that ended with a non-zero code, **When** its row renders, **Then** it shows "exit <code>" in the error colour and "Send to agent".
5. **Given** a task that ended with 0, **When** its row renders, **Then** it shows a check and its duration ("✓ 8s").
6. **Given** a recent row, **When** clicked, **Then** the terminal the task ran in is shown in the Terminal tab; when that terminal was closed, the row offers Run again only.
7. **Given** a task's terminal, **When** the task ends, **Then** the terminal stays open with its output and a last line saying how it ended, whatever the code (unlike a shell terminal, `020` FR-010).
8. **Given** more than 10 finished runs, **When** a new one finishes, **Then** the oldest finished row is dropped; running rows are never dropped.

---

### User Story 3 - Send a failure to the session's agent (Priority: P2)

A test fails; the developer sends the output to the agent working on the folder, without copying and pasting.

**Why this priority**: This is the link between tasks and agents that makes the view belong in an ADE; it builds on Stories 1 and 2.

**Independent Test**: With a session open on folder `api`, press "Run and send failures" on a test task that fails; the session receives one message naming the command, the exit code and the end of the output. Run it again with a passing test; nothing is sent. Press "Send to agent" on the failed row; the same message is in the session's composer and nothing is sent until Send.

**Acceptance Scenarios**:

1. **Given** "Run and send failures to the session's agent", **When** pressed, **Then** the task runs as with Run in terminal, and, if it ends with a non-zero code, its output is sent to the target session (FR-011); a passing run sends nothing.
2. **Given** a failed run, **When** the user presses "Send to agent" on its row, **Then** the target session is shown with the same message in its composer, after any text already there, and nothing is sent until the user presses Send.
3. **Given** the message, **When** it is sent or put in the composer, **Then** it reads "`<command>` failed with exit code <code> in <folder>:" followed by the last 200 lines of the output (at most 16 KB) in a code block, it appears in the chat as the user's message, and nothing else from the folder is attached.
4. **Given** a target session in a turn, **When** "Run and send failures" ends with a failure, **Then** the message joins the session's queue (`028` User Story 1) and goes out as that spec says; it is never sent as a second prompt during the turn.
5. **Given** no session bound to the task's folder, **When** the row renders, **Then** "Run and send failures" and "Send to agent" are disabled with the tooltip "No session for <folder>".
6. **Given** a target session on its own worktree, **When** "Run and send failures" is pressed, **Then** the task runs in the session's worktree, in the same directory relative to its root as the source has in the folder, and its row under RUNNING AND RECENT names the worktree's branch in place of the folder; Run in terminal always runs in the folder itself.
7. **Given** output that may contain secrets printed by the task, **When** it is handed to the agent, **Then** "Run and send failures" sends it at once, because the user chose that before the run, and its tooltip says the output of a failed run is sent without review; "Send to agent" only fills the composer (scenario 2), so the user can read and edit it first.

---

### User Story 4 - Other sources (Priority: P3)

The same tree lists the rest of the sources the design names: `Taskfile.yml`, Compose services, Composer scripts, Deno tasks, pyproject scripts, Terraform directories, and, on Refresh, Gradle, Maven, Rake and Mix.

**Why this priority**: Each serves fewer users of a Rust/TypeScript ADE; they reuse the rows and runs of Stories 1–3.

**Independent Test**: A folder with `Taskfile.yml`, `compose.yaml` (two services), `deno.json`, `composer.json`, `pyproject.toml` with scripts, `envs/dev/main.tf` and `build.gradle`; all but Gradle list at once; Gradle shows "Press Refresh to list"; in a trusted folder Refresh lists its tasks, and after a restart they are listed again from the cache without running Gradle.

**Acceptance Scenarios**:

1. **Given** `Taskfile.yml`, `composer.json` scripts, `deno.json` / `deno.jsonc` tasks or `pyproject.toml` scripts, **When** listed, **Then** each declared task is a row with its command, read from the file.
2. **Given** a Compose file (`compose.yaml`, `docker-compose.yml` and their variants), **When** listed, **Then** each service is a task running `docker compose up <service>`, and after Refresh the source row shows how many services are up ("1 of 2 up"), asked of Docker.
3. **Given** a directory holding `.tf` files (the folder or a subfolder up to three levels deep, ignored paths skipped), **When** listed, **Then** a Terraform source named by that directory ("Terraform envs/dev") has validate, plan and apply; apply reads "terraform apply · asks first".
4. **Given** a task marked "asks first", **When** Run is pressed, **Then** a confirmation dialog (`013-dialogs`) names the command and the directory, and nothing runs until the user confirms.
5. **Given** `build.gradle(.kts)`, `pom.xml`, `Rakefile` or `mix.exs`, **When** the folder is listed, **Then** the source row appears with "Press Refresh to list" and no tasks, until Refresh.
6. **Given** Refresh in a trusted folder, **When** pressed, **Then** the tool lists its tasks (Gradle through the folder's wrapper when present), the result is cached in Coris's state database (never in the folder) and shown on later starts without running the tool; a source whose build file changed since shows "May be out of date".
7. **Given** Refresh in a restricted folder, **When** a tool-listed source would run, **Then** the warning dialog of `004-git-panel` asks first, saying that listing these tasks runs the project's build scripts, with "Trust and continue" and Cancel; Cancel lists only the parsed sources.

---

### User Story 5 - Header, More menu and Terminal menu (Priority: P3)

**Why this priority**: Conveniences around Stories 1–2.

**Independent Test**: Filter for "test" leaves only matching tasks; Copy command copies `cargo test`; Pin keeps the task on top; Terminal › Run Last Task runs it again.

**Acceptance Scenarios**:

1. **Given** Filter, **When** the user types, **Then** only tasks whose name or command contains the text stay, with their folders and sources expanded; Escape clears it.
2. **Given** Refresh, **When** pressed, **Then** every source file is read again (and tool-listed sources run, User Story 4); without Refresh, a change to a source file at a folder's root updates its source within 2 seconds.
3. **Given** Collapse All, **When** pressed, **Then** every folder row collapses; expansion is saved with the workspace layout.
4. **Given** More on a task, **When** opened, **Then** it offers Run in… (New Terminal, Active Terminal), Copy command, Open definition (opens the defining file at the task's line in the editor) and Pin / Unpin.
5. **Given** a pinned task, **When** the view renders, **Then** it is listed under RUNNING AND RECENT even when it has not run, until unpinned; pins are saved per workspace.
6. **Given** Terminal › Run Task…, **When** chosen, **Then** a quick pick lists every task as "<folder> › <source> › <task>" and runs the chosen one in a terminal; Run Last Task runs the last run again; Show Running Tasks… lists running tasks and shows the chosen one's terminal; Stop Task… stops the chosen running task. Each is disabled when there is nothing to act on.

### Edge Cases

- A source file that does not parse (bad TOML, JSON, YAML): the source row shows "Could not read <file>" with the reason in its tooltip; other sources of the folder still list.
- A Makefile or justfile using includes, imports or generated targets: only what is written in the file itself is listed; nothing is evaluated.
- A `Cargo.toml` that is only a workspace (no package): build, test and clippy are listed; binaries of members are not (members are out of scope).
- A task whose terminal is closed while it runs: the process is stopped as `020` FR-009 asks before closing, and the row shows "stopped".
- Quitting Coris with running tasks: the confirmation of `020` FR-009 covers them; runs are not restored on the next start (`020` FR-016).
- A command needing input (a prompt from `terraform apply`): the terminal takes the user's input like any terminal.
- The tool for a tool-listed source is missing (no `mvn` on the login `PATH`): the source row says "<tool> not found"; the cache is kept.
- A folder removed from the workspace while one of its tasks runs: the task keeps running in its terminal; its row stays under RUNNING AND RECENT until it ends.
- The same task run twice: two rows and two terminals; nothing is deduplicated.
- "Run and send failures" when the source's directory does not exist in the session's worktree (the source was added after the worktree was made): nothing runs, and a message says "<directory> is not in the session's worktree".
- The target session ends, or is marked as done, while a "Run and send failures" task runs: nothing is sent; the failed row keeps "Send to agent", disabled as in scenario 5 when no other session is bound to the folder.
- "Send to agent" for a session whose composer already holds a draft: the message is added after it; the draft is not replaced.
- "Run and send failures" for a session whose queue is paused (`028`): the message waits in the queue like any other row.

## Requirements *(mandatory)*

### Functional Requirements

**Listing**

- **FR-001**: Tasks MUST be listed per workspace folder, by source, from the folder's own files, by parsing them only. Listing MUST NOT start any program, except the tool-listed sources of FR-004 on Refresh (constitution III).
- **FR-002**: P1 sources MUST be Cargo (`Cargo.toml` targets and `.cargo/config.toml` aliases), npm scripts (`package.json`, package manager from the lockfile), `justfile` and `Makefile`. P3 sources MUST be `Taskfile.yml`, Compose services, Composer scripts, Deno tasks, pyproject scripts, Terraform root directories, Gradle, Maven, Rake and Mix.
- **FR-003**: A task the tool always offers rather than one the project declares (npm, pnpm, yarn, bun and Composer `install`) MUST be drawn dimmed. A task that changes infrastructure (Terraform `apply` and `destroy`) MUST read "asks first" and MUST be confirmed in a dialog before it runs.
- **FR-004**: Gradle, Maven, Rake and Mix MUST be listed only when the user presses Refresh, by running their tool in the folder, only in a trusted folder or after the user accepts the "Trust and continue" dialog; the result MUST be cached in the state database per folder and shown on later starts without running anything.
- **FR-005**: Source files at a folder's root MUST be re-read when they change on disk; Refresh MUST re-read all.

**Running**

- **FR-006**: Nothing MUST run until the user presses Run (row action, Enter, More › Run in…, or a Terminal menu item).
- **FR-007**: Running a task in a restricted folder MUST first show the warning dialog of `004-git-panel` ("Trust and continue", Cancel), as for any first execution of the folder's code; trusting stays the user's explicit decision.
- **FR-008**: A task MUST run in a terminal of `020-terminal`, started in the source's directory through the user's shell, with the shell and environment rules of `020`; its exit code and duration MUST be reported, and its terminal MUST stay open after it ends.
- **FR-009**: Stop MUST interrupt the task's process group and kill it if it has not ended 5 seconds later.
- **FR-010**: RUNNING AND RECENT MUST show running tasks with elapsed time and Stop, failed ones with their exit code and "Send to agent", passed ones with a check and duration; it MUST keep the 10 newest finished runs for the window's life and MUST NOT be restored after a restart.

**Agents**

- **FR-011**: The target session of a task MUST be the session selected in the sessions sidebar when it is bound to the task's folder, else the most recently active session of that folder; with none, the send actions MUST be disabled.
- **FR-012**: A failure MUST reach a session only on the user's action, as one user message with the command, exit code, folder and at most the last 200 lines / 16 KB of output: "Run and send failures" MUST send it when the run fails, and "Send to agent" MUST only put it in the target session's composer, sending nothing. Coris MUST NOT add any other context (`027` FR-018), and to a session in a turn the message MUST go through the queue of `028`, never as a second prompt.
- **FR-013**: Task output MUST NOT be logged or sent anywhere else (constitution IV).
- **FR-016**: "Run and send failures" for a target session on its own worktree MUST run the task in that worktree, at the source's directory relative to its root; every other way of running a folder's task MUST run it in the folder itself. A folder's task tree MUST always be read from the folder; a linked worktree's tree (User Story 1, scenario 11) MUST be read from the worktree, its tasks MUST run there, and its target session MUST be a session working in that worktree.

**Boundaries**

- **FR-014**: Parsing sources, the tool-listed cache and run state (running, exit code, duration) MUST live in core crates without GPUI (constitution I), with tests per source format (constitution II); the view only renders and forwards actions.
- **FR-015**: Sizes, colours and labels MUST come from `Tasks.dc.html` @ `adafc19`; where it has no value (error rows, "Press Refresh to list", the pin), existing styles of the right sidebar views MUST be reused.

### Key Entities

- **Task source**: folder, kind (Cargo, npm, just, Make, …), defining file, directory, how it is listed (parsed or tool-listed), state (listed, could not read, needs Refresh, tool not found, may be out of date).
- **Task**: source, name, command shown, command run, defined at (file and line), dimmed (tool default), asks first, pinned.
- **Task run**: task, terminal, directory it ran in (the folder or a session's worktree), start time, state (running, passed, failed with exit code, stopped), duration, target session.
- **Tool-listed cache**: folder, source kind, tasks, build file's modification time when listed.

## Out of scope

- Tasks of nested packages: Cargo workspace members, npm/pnpm workspaces, monorepo subfolders (Terraform directories excepted).
- Test results per test: they came with `077-test-explorer`. (Problems from the output of a task came with `076-task-problems`.)
- A tasks file of Coris's own. (The tasks of `.vscode/tasks.json`, and tasks that need others, came with `076`.)
- Running tasks in the background without a terminal.
- Agents running tasks themselves: they run commands through their own tools (`027`).

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| Pin | More › Pin; where a pinned task shows is not drawn | Pinned tasks stay under RUNNING AND RECENT | Smallest place that keeps them in reach |
| Run in… | Submenu not drawn | New Terminal, Active Terminal | The two places a command can run in this milestone |
| Restricted folders | Not drawn | Run and tool listing ask first with the `004` dialog | Constitution III; same dialog as git's first write |
| Compose status | "1 of 2 up" shown at once | Shown after Refresh | Asking Docker is running a program; nothing runs on open |
| Worktrees | Not drawn | A folder's linked worktrees follow it, each with its own tree (decided 2026-12-17) | Same list as Source Control; a task an agent added in its worktree can be seen and run there |
| Send to agent | One label for the row's button; what it does is not drawn | Fills the session's composer; only "Run and send failures" sends by itself | Output may hold secrets; the user reads it before it goes (Clarifications) |

## Deviations in the build

| Area | This spec / plan | Built | Why |
|---|---|---|---|
| Keyboard | Up, Down, Left, Right and Enter in the tree | Up, Down and Enter | Left and Right (collapse, expand) were left out; rows collapse by click |
| Run in… | A submenu with New Terminal and Active Terminal | Two items of the More menu, "Run in New Terminal" and "Run in Active Terminal" | The popup menu of the other panels has no submenus |
| Task pickers | A quick pick of tasks (`Palette::show_tasks` in tasks.md) | Run Task…, Show Running Tasks… and Stop Task… open the command quick pick filtered on "Run Task: ", "Show Running Task: ", "Stop Task: " rows | No new palette mode; the rows are also reachable by typing in `>` |
| Cargo aliases | Open definition opens the task's line | An alias opens `Cargo.toml` at line 1 | The alias lives in `.cargo/config.toml`, not the source's file |
| pyproject runners | research R4: `uv.lock` → `uv run` for every table | `uv run` only for the entry points of `[project.scripts]` and `[tool.poetry.scripts]`; PDM and Hatch scripts always run through their tool | `uv run` cannot run a PDM or Hatch script |
| Taskfile | Every `tasks.*` entry | Entries with `internal: true` are left out | `task` refuses to run them by name |
| A tool that fails | "<tool> not found" and "Timed out" only | A tool that exits with an error shows "Could not read <file>" with the reason in the tooltip; cached tasks stay | The same row as a file that does not parse |
| Trust for tool listing | The dialog per folder | One dialog naming every folder that is not trusted and has a tool-listed source | One question per Refresh |
| View state | A `TasksPanel` entity emitting events (research R13) | A plain struct on the shell, as the terminals are | No second user of the events |
| Fixtures | Files under `tests/fixtures/tasks/` | Written into a temporary directory by each test | The samples stay next to their assertions |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; each source format has parser tests with sample files, including malformed ones.
- **SC-002**: Opening a workspace and the Tasks view starts no process (checked by a test that lists fixtures of every source with a `PATH` holding only failing stubs).
- **SC-003**: The tree of a workspace with 5 folders and every P1 source appears within 300 ms of opening the view on the reference machine.
- **SC-004**: A user runs a Cargo test in two actions (select the view, press Run) and sees a failure's exit code without opening the terminal.
- **SC-005**: A failed run reaches the target session in one click: as a sent message with "Run and send failures", or in its composer with "Send to agent"; either way one message with no more than 16 KB of output.
- **SC-006**: Window tests cover the tree, row actions, Filter, Collapse All, a run passing and failing, Stop, the restricted-folder dialog, a failure sent to a fake agent's session (idle and in a turn), and "Send to agent" filling the composer.

## Assumptions

- The main language shown on a folder row comes from its sources (Cargo → Rust, `package.json` with `tsconfig.json` → TypeScript, …); it is a hint, not a requirement.
- "pyproject scripts" means `[project.scripts]` and the script tables of PDM, Poetry and Hatch, run through the runner the file names.
- Tasks run through the user's shell with `-c` so pipes and `&&` in scripts work; the shell is the one `020` chooses.
- Sample folders, tasks and times in the design are illustrative.
- A session's worktree is Coris's own copy of a workspace folder (`027`): whether it is trusted is the folder's answer, so FR-007 asks about the folder, not the worktree. The same holds for every linked worktree listed after a folder: its tasks, and its tool-listed sources on Refresh, go by the folder's trust and the folder's shell setting.
