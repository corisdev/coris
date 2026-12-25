# Tasks: Tasks view

**Input**: `specs/033-tasks/` (plan.md, research.md R1–R15, data-model.md, contracts/core-api.md, quickstart.md)

**Tests**: required by the constitution (II) and SC-001, SC-002, SC-006; listed with each story (research R15). Window tests run tasks with `/bin/sh` through `terminal_view::program_factory` and reach sessions through the fake agent of `crates/coris_agent/src/testing.rs`.

**Order**: stories in the plan's phase order: US1, US2 (P1), US3 (P2), then US5 before US4 (both P3; US4's sources reuse everything US5 adds to the header). The two open points of plan.md ("Open points for the spec") are built as the spec says until decided: Maven is tool-listed (T041), Run in… › Active Terminal is not tracked (T034).

## Phase 1: Setup

- [X] T001 Create branch `feat/033-tasks` from `main`. In the root `Cargo.toml` add `toml = "1"` to `[workspace.dependencies]` (research R2); in `crates/coris_project/Cargo.toml` add `toml`, `jsonc-parser` and `serde_json` (workspace = true). Check `cargo build -p coris_project` adds no new package to `Cargo.lock` beyond what R2 expects

## Phase 2: Foundational (blocks every story)

- [X] T002 Create `crates/coris_project/src/tasks.rs` (declared `pub mod tasks` in `crates/coris_project/src/lib.rs`) with the types of data-model.md: `SourceKind` (`label()`, `tool_listed()`, `tool()`), `TaskSource` (`TaskSource.kind`, `.file`, `.dir`, `.label`, `.detail`, `.state`, `.tasks`), `SourceState`, `TaskDef` (`TaskDef.name`, `.shown`, `.command`, `.line`, `.dimmed`, `.asks_first`), `FolderTasks`, `CachedSource`, `TaskKey`; and the line helper of research R3 (first line of a declaration found by a text scan, else 1), with unit tests for the helper and the labels
- [X] T003 [P] In `crates/coris_workspace/src/lib.rs` add `LayoutTab::Tasks` and, to `Layout`, `collapsed_tasks: Vec<String>` and `pinned_tasks: Vec<PinnedTask>` (data-model.md "`Layout` (additions)"), all `#[serde(default)]`; unit tests: a layout saved before this change loads with the defaults, and the new fields round-trip
- [X] T004 In `crates/coris_ui/src/lib.rs` add `RightTab::Tasks`; map it in `tab_to_layout` / `tab_from_layout` of `crates/coris_ui/src/workspace_actions.rs`; accept `tasks` in `crates/coris_ui/src/visual.rs`. Create `crates/coris_ui/src/tasks_panel.rs` with an empty `TasksPanel` entity that renders only the title row "Tasks" (35 px, as the other views) and is held by `Shell`; `crates/coris_ui/src/right_sidebar.rs` draws it for `RightTab::Tasks` and replaces the Tasks `unbuilt_button` by a `view_button` (label "Tasks", the play-in-a-square codicon, added to `crates/coris_ui/src/icons` if the set lacks it; research R14); `menu::ShowTasks` in `crates/coris_ui/src/menus.rs` calls `show_right(RightTab::Tasks)`. Update the tests that expect the dimmed Tasks icon

**Checkpoint**: the Tasks icon selects an empty view; View › Tasks shows it; the tab is restored after a restart.

## Phase 3: User Story 1 - See and run a Cargo, npm, just or Make task (P1) 🎯 MVP

**Goal**: the tree of folder › source › task read from files, and Run in terminal. **Independent test**: a Rust folder (`Cargo.toml` with two binaries and an alias, a `justfile`) and a TypeScript folder (`package.json`, `Makefile`): every task listed with its command, no process started; Run on `test` opens a terminal in the folder running `cargo test`.

- [X] T005 [P] [US1] `crates/coris_project/src/tasks/cargo.rs`: `cargo_tasks(manifest, config, bin_files)` per research R4 (build, test, clippy; "run <bin>" from `[[bin]]`, `src/bin/*` and `src/main.rs` when `[package]` exists; aliases shown "alias · <expansion>", string and array forms); a workspace-only manifest lists build, test, clippy and no binaries (spec Edge Cases). Tests with sample manifests, a workspace-only one and bad TOML (`Err` with the reason)
- [X] T006 [P] [US1] `crates/coris_project/src/tasks/npm.rs`: `PackageManager` from the lockfile (research R4), `npm_tasks(package_json, manager)`: one task per `scripts` entry in file order, `TaskDef.shown` the script's text, `TaskDef.command` "<pm> run <name>", plus the dimmed `install` ("install dependencies"). Tests: each lockfile, no `scripts`, bad JSON
- [X] T007 [P] [US1] `crates/coris_project/src/tasks/just.rs`: `just_tasks(text)`: public recipes (no `_` prefix, no `[private]` attribute), parameters ignored in the name, first body line as `shown`, `just <name>` as the command; nothing evaluated, imports not followed. Tests: private recipes, attributes, comments, variables and settings lines that are not recipes
- [X] T008 [P] [US1] `crates/coris_project/src/tasks/make.rs`: `make_tasks(text)`: explicit targets only (no `%` rules, no targets starting with `.`, no variable assignments, one task per name of a multi-target rule), first recipe line as `shown`, `make <name>` as the command. Tests: `.PHONY`, pattern rules, `:=` and `?=` assignments, includes ignored
- [X] T009 [US1] In `crates/coris_project/src/tasks.rs` `list_folder(root, cached)` (contracts/core-api.md): finds the P1 files at the root (names of research R4), reads them, builds `TaskSource`s in R4's order with `SourceState::Unreadable { reason }` for a file that does not parse (the other sources still list), and `FolderTasks.language` per R4. Tests with fixture folders under `crates/coris_project/tests/fixtures/tasks/` (rust, web, empty, broken)
- [X] T010 [US1] In `crates/coris_project/src/tasks.rs` `tree_rows(folders, collapsed, filter)` and `find_task` (data-model.md "Rows of the view"): folder, source and task rows with depth, "No tasks found" for a folder without sources, collapsed keys per `Layout.collapsed_tasks`, the case-insensitive filter on name and `shown` that expands parents. Unit tests for each
- [X] T011 [US1] `crates/coris_project/tests/tasks_no_process.rs` (SC-002): lists the fixtures with `PATH` set to a temporary directory of stub `cargo`, `npm`, `pnpm`, `just`, `make` scripts that create a marker file; asserts every source listed and no marker
- [X] T012 [US1] `crates/coris_ui/src/tasks_panel.rs`: the tree (research R14 sizes: rows 22 px, indents 4 / 20 / 52 px, folder name with the muted language, source label with the muted file, task wrench, name and muted mono command; dimmed tasks; "No tasks found"; "Could not read <file>" with the reason as tooltip), the footer line of US1 scenario 10, expand and collapse of folder and source rows saved through `Layout.collapsed_tasks`, hover `#2c313a` and selection `#323842`, Up/Down/Left/Right and Enter. Rows come from `tree_rows`; the header's three buttons are drawn and do nothing yet
- [X] T013 [US1] Create `crates/coris_ui/src/tasking.rs` (`impl Shell`): list every available folder with `list_folder` on the background executor when the workspace opens or changes, deliver the results to `TasksPanel` (research R12); the panel shows nothing for a folder until its result arrives
- [X] T014 [US1] Row actions in `crates/coris_ui/src/tasks_panel.rs`: on hover or selection, Run in terminal, Run and send failures (drawn, disabled until US3) and More (drawn, opens nothing until US5), with the design's labels and tooltips; Run and Enter emit `RunTask(TaskKey)`
- [X] T015 [US1] `crates/coris_project/src/tasks/runs.rs`: `RunId`, `TaskRun` (data-model.md `TaskRun.id`, `.task`, `.name`, `.command`, `.place`, `.dir`, `.terminal`, `.started`, `.state`), `RunState::Running`, `RunList::start` (newest first, remembers `last`). Unit tests
- [X] T016 [US1] In `crates/coris_ui/src/dialog.rs` `trust_git` becomes `trust(folder, body, on_confirm, ..)` (research R11) with `crates/coris_ui/src/git_panel.rs` passing git's sentence. In `crates/coris_ui/src/tasking.rs` `run_task(key)`: when the task's folder is not trusted, open `dialog::trust` with the tasks sentence; "Trust and continue" goes through the shell's existing `TrustFolder` handling, then runs; Cancel runs nothing (FR-007)
- [X] T017 [US1] In `crates/coris_ui/src/terminals.rs` add `TerminalTab.task: Option<RunId>` and `Shell::open_task_terminal(command, dir)`: a `SpawnCommand` of the shell `020` resolves for the folder, its arguments, then `-c <command>`, `cwd` the source's directory (research R7); `run_task` in `crates/coris_ui/src/tasking.rs` calls it, records the run with `RunList::start` and shows the Terminal tab. `crates/coris_ui/src/tasks_panel.rs` draws the "RUNNING AND RECENT" label (24 px, 11 px semibold, 0.06em) and one row per run, "<task> <folder> · <command>", above a 1 px divider
- [X] T018 [US1] Window tests in `crates/coris_ui/src/tasks_panel.rs`: the icon follows Source Control and selects the view with its three header buttons; the tree of a two-folder fixture (rows, commands, dimmed install, "No tasks found", the footer); a broken `package.json` shows "Could not read package.json" beside a listed Makefile; hovering shows the three actions; Enter on a selected task in an untrusted folder opens the dialog, Cancel starts no terminal, "Trust and continue" starts one whose `SpawnCommand` ends with `-c`, the task's command and the source's directory, and a row appears under RUNNING AND RECENT

**Checkpoint**: US1 complete: tasks are listed without running anything and one click runs a task in a terminal.

## Phase 4: User Story 2 - Follow running and recent tasks (P1)

**Goal**: running, failed and passed runs stay visible on top. **Independent test**: a task that sleeps 3 s and exits 0 shows a spinner and elapsed time, then "✓ 3s"; one that exits 101 shows "exit 101" and "Send to agent".

- [X] T019 [P] [US2] In `crates/coris_terminal/src/lib.rs` `Terminal::interrupt()` and `Terminal::kill()` (research R8; `#[cfg(unix)]` `killpg` on the foreground process group, else the started pid; the `ChildKiller` elsewhere). Tests in `crates/coris_terminal/tests/pty.rs`: `interrupt` ends `sleep 30` under `/bin/sh -c`; `kill` ends a script that traps INT
- [X] T020 [P] [US2] In `crates/coris_project/src/tasks/runs.rs` complete `RunState` (`Passed`, `Failed`, `Stopped`; data-model.md "`RunState`") and `RunList`: `finish(id, code, output)` (0 → Passed, other or signal → Failed, a requested stop → Stopped; keeps the 10 newest finished runs and every running one), `stop_requested`, `terminal_closed` (clears `TaskRun.terminal`; a running run becomes Stopped), `running()`, `RunState::text` ("1m 12s", "✓ 8s", "exit 101", "stopped"). Unit tests for each rule, including 12 finished runs with one still running
- [X] T021 [US2] In `crates/coris_ui/src/terminals.rs` a tab with `TerminalTab.task` is not removed when its program ends with 0, and `remove_terminal` tells the run list (`terminal_closed`); in `crates/coris_ui/src/terminal_view.rs` the end line of a task's pane reads "Task finished in 8s", "Task failed with exit code 101 after 8s" or "Task stopped" (research R7). In `crates/coris_ui/src/tasking.rs` observe the task's pane: when `Terminal::exit()` is set, call `RunList::finish` with the code and, for a failure, `Terminal::last_lines(200)` as `TaskRun.output` (research R9)
- [X] T022 [US2] `crates/coris_ui/src/tasks_panel.rs` recent rows per research R14: spinner (10 px), elapsed time repainted every second while a run is running, Stop in the error colour; "exit <code>" in the error colour with the "Send to agent" button (drawn, disabled until US3); "✓ <duration>" in the success colour; "stopped". A click on a row emits `ShowRun(RunId)`: the shell selects its terminal and the Terminal tab, and a row whose terminal is closed offers Run again only (US2 scenario 6)
- [X] T023 [US2] Stop in `crates/coris_ui/src/tasking.rs`: `RunList::stop_requested`, `Terminal::interrupt()`, and a 5 s timer that calls `Terminal::kill()` when the run is still running (FR-009)
- [X] T024 [US2] Window tests in `crates/coris_ui/src/tasks_panel.rs` with `/bin/sh`: `exit 0` → the row shows a check and the terminal tab is still open with its end line; `exit 101` → "exit 101" and the Send to agent button; `sleep 30` → a running row, Stop → "stopped"; clicking a finished row activates its terminal; after closing that terminal the row offers Run again; 11 finished runs leave 10 rows; the same task run twice gives two rows and two terminals

**Checkpoint**: US1 and US2 complete: the MVP of the view.

## Phase 5: User Story 3 - Send a failure to the session's agent (P2)

**Goal**: a failed run's output reaches the folder's session without copy and paste. **Independent test**: with a session on `api`, "Run and send failures" on a failing task sends one message with the command, code and output; a passing run sends nothing; "Send to agent" puts the same message in the composer and sends nothing.

- [X] T025 [P] [US3] In `crates/coris_agent/src/compose.rs` `task_failure_message(command, code, place, lines)` (contracts/core-api.md; spec US3 scenario 3): the head line, then the fenced output of at most the last 200 lines and 16 KB cut on a line boundary, with a fence longer than any backtick run. Re-export in `crates/coris_agent/src/lib.rs`. Tests: short output, 500 lines, one 40 KB line, output containing ``` fences
- [X] T026 [P] [US3] In `crates/coris_agent/src/lib.rs` `task_target(sessions, selected, folder)` (research R10; FR-011): the selected session when bound to the folder and neither closed nor done, else the folder's session with the latest activity, else `None`. Tests for each branch
- [X] T027 [P] [US3] In `crates/coris_project/src/tasks/runs.rs` `dir_in_worktree(folder, source_dir, worktree)` (FR-016) and `TaskRun.send_to`. Tests: the folder itself, a nested source directory, a directory missing in the worktree (`None`), a source outside the folder (`None`)
- [X] T028 [US3] "Run and send failures" in `crates/coris_ui/src/tasking.rs`: resolve the target with `task_target` (last activity = the time of the session's last entry, else `created_at`); for a `SessionWorkdir::Worktree` run in `dir_in_worktree` with `TaskRun.place` the worktree's branch, and when that directory is missing run nothing and notify "<directory> is not in the session's worktree"; set `TaskRun.send_to`; trust is asked about the folder (spec Assumptions). When the run ends Failed and the session still exists and is not done, call `AgentSessions::send(id, task_failure_message(..))` (it queues during a turn); a passing or stopped run sends nothing
- [X] T029 [US3] "Send to agent" in `crates/coris_ui/src/tasking.rs`: select the target session, show the Chat tab, append the message to its composer after a blank line when a draft is there, focus the composer, send nothing (US3 scenario 2). In `crates/coris_ui/src/tasks_panel.rs` enable both send actions when a target exists, else keep them disabled with the tooltip "No session for <folder>"; the tooltip of "Run and send failures" says the output of a failed run is sent without review (US3 scenario 7)
- [X] T030 [US3] Window tests in `crates/coris_ui/src/tasks_panel.rs` with the fake agent (SC-006): a failing run with "Run and send failures" on an idle session → one user entry with the message; a passing one → none; the session in a turn → a row in its queue and no second prompt; "Send to agent" with a draft → the composer holds the draft then the message, no entry added; no session for the folder → both actions disabled with the tooltip; a worktree session → the terminal's `cwd` is inside the worktree and the row names the branch; the session ended while the task ran → nothing sent

**Checkpoint**: US3 complete.

## Phase 6: User Story 5 - Header, More menu and Terminal menu (P3)

**Goal**: the conveniences around running. **Independent test**: Filter "test" leaves only matching tasks; Copy command copies `cargo test`; Pin keeps the task on top; Terminal › Run Last Task runs it again.

- [X] T031 [US5] Filter in `crates/coris_ui/src/tasks_panel.rs`: the header button shows a field under the title row; typing passes the text to `tree_rows`; Escape clears and hides it (US5 scenario 1)
- [X] T032 [US5] Refresh and the watcher in `crates/coris_ui/src/tasking.rs` and `crates/coris_ui/src/lib.rs` (research R12): Refresh re-lists every folder; `on_fs_event` forwards `FsEvent::DirChanged` of a folder root (and of `<root>/.cargo`, watched through the files panel's `Watcher`) to a 300 ms debounced re-list of that folder (FR-005)
- [X] T033 [US5] Collapse All in `crates/coris_ui/src/tasks_panel.rs`: every folder row collapsed, saved in `Layout.collapsed_tasks` through `crates/coris_ui/src/workspace_actions.rs` (US5 scenario 3)
- [X] T034 [US5] The More menu in `crates/coris_ui/src/tasks_panel.rs` (the popup menu style of the other panels): Run in… › New Terminal (as Run) and Active Terminal (pastes the command and Enter into the active terminal; disabled without one; not recorded as a run, research R7), Copy command (`TaskDef.command`), Open definition (opens `TaskSource.file` at `TaskDef.line` in the editor), Pin / Unpin
- [X] T035 [US5] Pins: `recent_rows(runs, pins, folders)` in `crates/coris_project/src/tasks.rs` (runs, then pinned tasks without a run; data-model.md "Rows of the view") with unit tests; `crates/coris_ui/src/tasks_panel.rs` draws a pinned row with the task row's actions; pins load from and save to `Layout.pinned_tasks`
- [X] T036 [US5] Terminal menu in `crates/coris_ui/src/menus.rs`, `crates/coris_ui/src/palette.rs` and `crates/coris_ui/src/tasking.rs` (research R14): `Palette::show_tasks(items, on_pick)` in the manner of `show_clone`; Run Task… lists "<folder> › <source> › <task>" and runs the pick; Run Last Task runs `RunList::last`; Show Running Tasks… shows the picked run's terminal; Stop Task… stops it; each item disabled when there is nothing to act on; the owner checks in `crates/coris_workspace/src/menu.rs` tests updated if they expect these items unbuilt
- [X] T037 [US5] Window tests in `crates/coris_ui/src/tasks_panel.rs`: Filter and Escape; a `justfile` edited on disk re-lists after the delivered `FsEvent`; Collapse All survives a layout save and load; Copy command writes the clipboard; Open definition opens the file at the line; Pin shows the task on top and survives a reload, Unpin removes it; the four menu items' enabled state with no task, a task, a running task; Run Last Task starts a second run

**Checkpoint**: US5 complete.

## Phase 7: User Story 4 - Other sources (P3)

**Goal**: the rest of the sources the design names, and tool-listed ones on Refresh. **Independent test**: a folder with `Taskfile.yml`, `compose.yaml`, `deno.json`, `composer.json`, `pyproject.toml`, `envs/dev/main.tf` and `build.gradle`: all but Gradle list at once; Gradle shows "Press Refresh to list"; Refresh in a trusted folder lists it, and after a restart the list comes from the cache without running Gradle.

- [X] T038 [US4] Add `saphyr` to `[workspace.dependencies]` in the root `Cargo.toml` (the 0.4 line of research R2, exact version checked against its documentation) and to `crates/coris_project/Cargo.toml`. In `crates/coris_project/src/tasks/more.rs`: `taskfile_tasks`, `compose_tasks`, `composer_tasks`, `deno_tasks`, `pyproject_tasks`, `terraform_dirs` per research R4 (Terraform `apply` with `TaskDef.asks_first` and "terraform apply · asks first"; Composer `install` dimmed). Tests per format with a sample and a malformed file; `terraform_dirs` skips ignored paths and stops at depth 3
- [X] T039 [US4] `list_folder` in `crates/coris_project/src/tasks.rs` lists the P3 sources (file names of research R4, "Terraform <dir>" labels sorted by path) and, for Gradle, Maven, Rake and Mix, a source in `SourceState::NeedsRefresh`, or `Listed` / `Stale` from `cached` by the build file's mtime (data-model.md "`SourceState`"). Fixtures and tests; extend `crates/coris_project/tests/tasks_no_process.rs` with every P3 source and stubs for `task`, `docker`, `composer`, `deno`, `terraform`, `gradle`, `mvn`, `rake`, `mix`
- [X] T040 [P] [US4] In `crates/coris_workspace/src/state.rs` schema 7: the `task_cache` table, `CachedTasks`, `StateStore::task_cache(folder)` and `save_task_cache(folder, cache)` (data-model.md "`task_cache` table"; research R6). Tests: round trip, replacing a row, a schema 6 database migrated, a read-only store
- [X] T041 [US4] `crates/coris_project/src/tasks/tool.rs` (research R5): `gradle_output`, `rake_output`, `mix_output` with tests on recorded output; `list_with_tool(kind, dir, env)` (wrapper only when it is a file of `dir`; no shell; stdin closed; 60 s limit; Maven: `--version` answered, then the fixed phases) and `ToolError`; `compose_running(dir, env)`. Tests with stub scripts in a temporary directory: found, missing (`ToolError::Missing`), failing, and a slow one against a short limit passed by the test
- [X] T042 [US4] Refresh for tool-listed sources in `crates/coris_ui/src/tasking.rs`: in a folder that is not trusted open `dialog::trust` with the listing sentence (Cancel lists the parsed sources only, US4 scenario 7); then run `list_with_tool` per source and `compose_running` per Compose source on the background executor with `coris_terminal::login_environment`, save results with `save_task_cache`, and re-list with the cache. `crates/coris_ui/src/tasks_panel.rs` draws "Press Refresh to list", "May be out of date", "<tool> not found", "Timed out" and "N of M up" in the source row's muted text (FR-015: existing styles)
- [X] T043 [US4] "asks first" in `crates/coris_ui/src/tasking.rs` and `crates/coris_ui/src/dialog.rs`: a confirmation in the `013` style naming the command and the directory before any run of a task with `TaskDef.asks_first`, from every way of running (US4 scenario 4)
- [X] T044 [US4] Window tests in `crates/coris_ui/src/tasks_panel.rs`: the P3 fixture lists every parsed source and a Gradle row with "Press Refresh to list"; Refresh in an untrusted folder asks and Cancel leaves Gradle unlisted; with a stub `gradle` on the test's `PATH`, Refresh lists its tasks and a reload with the same `StateStore` lists them without the stub being run again; a changed `build.gradle` shows "May be out of date"; Terraform apply opens the confirmation and runs only after Confirm

**Checkpoint**: every user story complete.

## Phase 8: Polish

- [X] T045 [P] `docs/ARCHITECTURE.md`: `coris_project` and `coris_workspace` rows of the crates table; dependencies table (`toml`, `saphyr`, `jsonc-parser` also inside `coris_project::tasks`); a "Tasks" section under Design (listing reads files only, tool listing on Refresh with trust, runs as terminals, failures as user messages); schema 7 and `task_cache`
- [X] T046 [P] `specs/033-tasks/spec.md`: Status, and Deviations for anything that ended different from the spec (the two open points of plan.md as decided by then)
- [X] T047 Visual check: `cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> tasks` against `../shoal-design/coris/screens/Tasks.dc.html` @ `adafc19`; fix sizes, colours and labels that differ (FR-015)
- [X] T048 Walk `specs/033-tasks/quickstart.md`, including SC-003 (5 folders within 300 ms) and SC-004
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T049 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`

## Dependencies

- Phase 1 → Phase 2 → US1 → US2 → US3; US5 and US4 each need US2 (US5's menu items and US4's confirmation act on runs). US4 needs T032 (Refresh) and T016 (`dialog::trust`).
- Within US1: T005–T008 in parallel after T002; T009 after them; T010 after T009; T012–T014 after T004 and T010; T015–T017 in that order; T018 last.
- Within US2: T019 and T020 in parallel; T021 → T022 → T023 → T024.
- Within US3: T025, T026, T027 in parallel; T028 → T029 → T030.
- Within US4: T040 in parallel with T038; T039 after T038; T041 after T039; T042 after T040 and T041.

## Parallel examples

- US1: T005 (`cargo.rs`), T006 (`npm.rs`), T007 (`just.rs`), T008 (`make.rs`).
- US2: T019 (`coris_terminal`) with T020 (`runs.rs`).
- US3: T025 (`compose.rs`), T026 (`coris_agent/src/lib.rs`), T027 (`runs.rs`).
- Foundational: T003 (`coris_workspace`) with T002 (`coris_project`).

## Implementation strategy

MVP is Phases 1–4 (US1 and US2): the view lists the four common sources and runs, follows and stops tasks. US3 adds the link to agents and is the next increment. US5 and US4 are independent increments after it. Each phase ends with the scoped tests and clippy of the crates it touched; the full gates run in T049.
