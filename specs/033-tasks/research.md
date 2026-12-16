# Research: Tasks view

Decisions taken while planning `033-tasks`, against the code at `4721fd4` and the design at `adafc19`.

## R1. Where the core logic lives

- **Decision**: a `tasks` module in `coris_project` (sources, parsers, tool-listed output parsers and the tool run, run list, filter); the failure message and the choice of the target session in `coris_agent`; the tool-listed cache in `coris_workspace::state`; process-group signals in `coris_terminal`. No new crate.
- **Rationale**: `coris_project` is "one folder: its files", and a task source is a file of the folder. Constitution VI wants a second use before a new crate. `coris_agent` already builds prompts from other panels' data (`commit_message_prompt`), and `StateStore` already holds everything that must not be in the folder.
- **Alternatives**: a `coris_tasks` crate (no second user); parsing in `coris_ui` (breaks I); the run list in `coris_terminal` (it knows nothing of tasks; the list only needs an opaque terminal id).

## R2. Parsers and dependencies

- **Decision**:
  - TOML (`Cargo.toml`, `.cargo/config.toml`, `pyproject.toml`): `toml = "1"`, into `toml::Table`. Version 1.2.3 is already in `Cargo.lock` through GPUI, so nothing new is built.
  - JSON (`package.json`, `composer.json`, `deno.json`, `deno.jsonc`): `jsonc-parser` (already a workspace dependency) into `serde_json::Value`, one path for strict JSON and JSON with comments. `serde_json` keeps `preserve_order`, so scripts list in file order.
  - YAML (`Taskfile.yml`, Compose files): `saphyr = "0.4"`, pure Rust, no serde derive needed for two shallow lookups (`tasks.*`, `services.*`). First P3 task checks its API and pins the exact version; `serde_yaml` is unmaintained and was not considered.
  - `justfile`, `Makefile`: line scanners of our own with `regex` (already in `coris_project`). Nothing is evaluated; includes and imports are not followed (spec, Edge Cases).
- **Rationale**: every crate is either already compiled or small and pure Rust; each is used in the change that adds it (VI). `docs/ARCHITECTURE.md` says `jsonc-parser` is "only inside `coris_settings`": that line is widened to `coris_project::tasks` in the same change.
- **Alternatives**: `toml_edit` (spans we do not need, R3); `serde_yaml_ng` (a fork with serde we do not need); running `just --dump --dump-format json` or `make -pn` (runs a program on open, constitution III).

## R3. The line of a task ("Open definition")

- **Decision**: each parser reports the 1-based line where the task is declared, found by scanning the file's text for the declaration (`"name":` in the scripts object, the recipe or target head, `name = "…"` after `[[bin]]`, `name:` under `tasks:` / `services:`), falling back to line 1. Built-in tasks (cargo build, npm install, terraform validate) point at line 1 of the defining file.
- **Rationale**: one small helper per format, no span-carrying parser types in the model.
- **Alternatives**: span APIs of three different parsers.

## R4. What each source lists

| Source | File | Tasks | Run as |
|---|---|---|---|
| Cargo | `Cargo.toml` (+ `.cargo/config.toml`) | build, test, clippy; `run <bin>` per `[[bin]]`, per `src/bin/*.rs` and `src/bin/*/main.rs`, and `src/main.rs` (named by the package) when a `[package]` exists; one per `[alias]` entry, shown "alias · <expansion>" | `cargo <…>` |
| npm scripts | `package.json` | one per `scripts` entry, command text is the script; dimmed `install` | `<pm> run <name>`, `<pm> install`; pm from `pnpm-lock.yaml`, `yarn.lock`, `bun.lock`/`bun.lockb`, else npm |
| justfile | `justfile`, `Justfile`, `.justfile` | public recipes (no `_` prefix, no `[private]`), command is the first body line | `just <name>` |
| Makefile | `Makefile`, `makefile`, `GNUmakefile` | explicit targets; no pattern rules (`%`), no special targets (leading `.`), no variable assignments | `make <name>` |
| Taskfile | `Taskfile.yml`, `Taskfile.yaml` (+ `.dist`) | `tasks.*`, command is the first `cmds` entry or `desc` | `task <name>` |
| Compose | `compose.yaml`, `compose.yml`, `docker-compose.yml`, `docker-compose.yaml` | `services.*` | `docker compose up <service>` |
| Composer | `composer.json` | `scripts.*` (not the `pre-`/`post-` event hooks); dimmed `install` | `composer run-script <name>`, `composer install` |
| Deno | `deno.json`, `deno.jsonc` | `tasks.*` | `deno task <name>` |
| pyproject | `pyproject.toml` | `[project.scripts]`, `[tool.pdm.scripts]`, `[tool.poetry.scripts]`, `[tool.hatch.envs.default.scripts]` | `uv run`/`pdm run`/`poetry run`/`hatch run <name>` by the table: entry points (`[project.scripts]`, `[tool.poetry.scripts]`) through `uv run` when `uv.lock` exists, else the bare name or `poetry run`; PDM and Hatch scripts always through their tool, since `uv run` cannot run them |
| Terraform | a directory with `*.tf`, depth ≤ 3, ignored paths skipped (`ignore`'s walker, already a dependency) | validate, plan, apply (asks first) | `terraform <…>` in that directory |
| Gradle | `build.gradle`, `build.gradle.kts` | tool-listed: `./gradlew tasks --all --console=plain -q` (`gradle` without a wrapper) | `./gradlew <name>` |
| Maven | `pom.xml` | tool-listed, see R5 | `./mvnw <phase>` or `mvn <phase>` |
| Rake | `Rakefile` | tool-listed: `rake --all --tasks` | `rake <name>` |
| Mix | `mix.exs` | tool-listed: `mix help --names` | `mix <name>` |

Terraform `destroy` is not listed (FR-003 only says how it must behave if it were); the spec's scenario lists validate, plan, apply.

The main language on a folder row (spec, Assumptions): Cargo → Rust; `package.json` with `tsconfig.json` → TypeScript, else JavaScript; `deno.json` → TypeScript; `pyproject.toml` → Python; `composer.json` → PHP; Gradle/Maven → Java (Kotlin for `.kts`); `Rakefile` → Ruby; `mix.exs` → Elixir; `*.tf` → Terraform; the first that matches in that order, else nothing.

## R5. Tool-listed sources

- **Decision**: `tasks::list_with_tool(kind, dir, env)` runs the tool directly (no shell) with fixed arguments, stdin closed, the login environment the UI passes in (`coris_terminal::login_environment`), and a 60 s limit after which the process is killed and the source says "Timed out". Output parsers are pure functions tested on recorded output. A wrapper script (`gradlew`, `mvnw`) is used only when it is a file of the source's directory. A missing program gives "<tool> not found" and keeps the cache. It is called only from Refresh, after the trust check (FR-004), off the UI thread.
- **Maven**: the tool has no command that lists "tasks"; what a user runs are the lifecycle phases, which are fixed (clean, validate, compile, test, package, verify, install). The plan keeps the spec as written: the Maven row says "Press Refresh to list", and Refresh runs `mvn -q --version` (wrapper first) to learn that the tool answers, then lists the phases. **Proposed spec fix** (not applied): make Maven a parsed source that lists the phases at once, since running the tool tells nothing the file does not; that removes one program run and one cache row.
- **Compose "N of M up"**: on Refresh only, `docker compose ps --services --status running` in the source's directory, counted against the parsed services. It runs Docker, not the folder's code, so it does not need the trust dialog; a missing `docker` leaves the count out.
- **Alternatives**: running through the user's shell (quoting, rc files printing into the output we parse); Gradle's tooling API (a JVM dependency).

## R6. The cache of tool-listed tasks

- **Decision**: a table in the state database, schema 7: `task_cache(folder TEXT, kind TEXT, mtime INTEGER, json TEXT, PRIMARY KEY (folder, kind))`; `StateStore::task_cache(folder)`, `save_task_cache(folder, kind, mtime, tasks)`. `mtime` is the build file's modification time (seconds) when listed; a different current value shows "May be out of date". Rows of a folder are not removed when it leaves a workspace (it may be in another one); they are small.
- **Rationale**: FR-004 (per folder, never in the folder). Per folder rather than per workspace because a folder lists the same in every workspace.

## R7. How a task runs and reports its end

- **Decision**: a task is an ordinary terminal tab whose `SpawnCommand` is the shell `020` resolves, its arguments, then `-c <command>`, with `cwd` the source's directory. `TerminalTab` gains `task: Option<RunId>`. The exit comes from the existing `Terminal::exit()` (the waiter thread already notifies the pane). For a task's tab the rule "a shell that ended with 0 closes its terminal" is skipped, and `exit_line` also speaks for code 0: "Task finished in 8s", "Task failed with exit code 101 after 8s", "Task stopped".
- **Rationale**: no shell integration and no parsing of the output for a marker; `sh -c` gives the task's own exit status; pipes and `&&` work (spec, Assumptions).
- **Run in… › Active Terminal**: the command is typed into the active terminal's shell followed by Enter (`Terminal::paste` + newline). Coris cannot know when or how it ends without shell integration, so that run is **not** listed under RUNNING AND RECENT and cannot be stopped or sent from the view; with no terminal open the item is disabled. **Proposed spec note** for Edge Cases.
- **Alternatives**: an OSC marker appended to the command (shell-specific, pollutes history); a persistent shell per task.

## R8. Stop

- **Decision**: `Terminal::interrupt()` sends SIGINT to the PTY's foreground process group (`process_group_leader`, else the started pid) with `nix::sys::signal::killpg`, as `coris_agent::process` already does; `Terminal::kill()` sends SIGKILL to it and calls the existing `ChildKiller`. Both are `#[cfg(unix)]` with the `ChildKiller` as the fallback elsewhere. The view calls `interrupt`, then `kill` 5 s later if `exit()` is still `None`. A run ended by Stop has state Stopped whatever its code.
- **Rationale**: FR-009; `nix` with `signal` is already a dependency of the workspace and of `coris_terminal`.

## R9. Output of a failed run

- **Decision**: `Terminal::last_lines(200)` (exists, used by `040`), read when the run ends; `coris_agent::task_failure_message(command, code, place, &lines)` builds the message and cuts the block to 16 KB from the end, on a line boundary, with a fence longer than any run of backticks in the output. The text is kept on the run only while it is in the recent list (memory, never disk or log: FR-013).
- **Rationale**: the terminal may be closed before "Send to agent" is pressed; the lines are taken once, at the end.

## R10. The target session and sending

- **Decision**: `coris_agent::task_target(sessions, selected, folder)`: the selected session when its `folder` is the task's folder and it is neither closed nor done; else the one of that folder with the latest activity (the time of its last entry, else `created_at`); else none. "Run and send failures" remembers the target's id on the run; at the end, when that session still exists and is not done, `AgentSessions::send` is called: it already queues during a turn (`QueueKind::AfterTurn`) and respects a paused queue. "Send to agent" selects the session, shows the Chat tab and appends the message to its composer (`TextareaState`), after a blank line when a draft is there.
- **Worktree**: for `SessionWorkdir::Worktree { worktree, .. }` the run's directory is `worktree.join(dir.strip_prefix(folder))`; when it is not a directory nothing runs and a notification says "<directory> is not in the session's worktree". The row names the worktree's branch.
- **Rationale**: FR-011, FR-012, FR-016; no new path into the agent, so `027` FR-018 holds by construction.

## R11. Trust

- **Decision**: before a run or a tool listing in a folder that `StateStore::is_trusted` does not know, the shell opens the `004` warning dialog with its own sentence ("Running a task runs this folder's code…", "Listing these tasks runs the project's build scripts…"). `dialog::trust_git` takes the body text as a parameter and becomes `dialog::trust`; "Trust and continue" goes through the shell's existing handling of `git_panel::TrustFolder` (saves the folder, tells the git panel) and then continues. A worktree asks about its folder (spec, Assumptions).
- **Alternatives**: a second dialog function (a copy of the frame for one sentence).

## R12. Re-reading on change, and performance

- **Decision**: listing runs on the background executor, one job per folder, results delivered to the `TasksPanel` entity. The files panel's watcher already watches every root; the shell forwards `FsEvent::DirChanged(root)` to the panel, which re-lists that folder after a 300 ms debounce; it also asks the watcher for `<root>/.cargo`. Refresh re-lists every folder. Terraform directories below the root are found on open and on Refresh only (FR-005 speaks of files at the root).
- **Rationale**: FR-005 (within 2 s), SC-003 (5 folders × 4 small files is well under 300 ms off the UI thread).

## R13. What is saved

- **Decision**: `Layout` gains `collapsed_tasks: Vec<String>` (folder roots and `root\u{1f}source` keys the user collapsed; everything is expanded by default) and `pinned_tasks: Vec<PinnedTask { folder, source_file, name }>`; `LayoutTab` gains `Tasks`. Old layouts read with the defaults (`#[serde(default)]`). Runs are not saved (FR-010).

## R14. View, menu and palette

- **Decision**: `RightTab::Tasks`; `tasks_panel.rs` holds the `TasksPanel` entity (tree rows, recent rows, filter field, keyboard selection) in the pattern of `search.rs`, and emits events (`RunTask`, `StopRun`, `SendRun`, …) the shell handles in `tasking.rs` (as `searching.rs` does for Search). The icon bar's `unbuilt_button` for Tasks becomes a `view_button`; the icon is a codicon "play in a square" added to `icons` if the set lacks it. The four `menu::*Task*` actions and `menu::ShowTasks` already exist in `menus.rs` and `coris_workspace::menu` under owner `033-tasks`; they get handlers and an enabled state. The pickers are a palette mode like Clone's (`Palette::show_tasks(items, on_pick)`), rows "<folder> › <source> › <task>".
- **Sizes and colours** (`Tasks.dc.html` @ `adafc19`): title row as the other views (35 px, three 22 px icon buttons); section label 24 px, 11 px semibold, letter-spacing 0.06em, muted; rows 22 px, 13 px; indents 4 / 20 / 52 px for folder, source, task, 12 px for recent rows; command 11.5 px mono muted; times 12 px; spinner 10 px with the warning colour on top; "exit N" in the error colour; "✓ 8s" in the success colour; "Send to agent" 20 px high, 11.5 px, 1 px border `#7d6347`, text `#d19a66`; hover `#2c313a`, selected `#323842`; a 1 px divider with 6 px margins between the recent list and the tree; Stop in the error colour.

## R15. Tests

- Core: one test module per source with sample files, including malformed ones (SC-001); the SC-002 test lists a fixture folder holding every source with `PATH` pointing at stubs that write a marker file, and asserts no marker; output parsers for Gradle, Rake and Mix on recorded output; `list_with_tool` with a stub script (found, missing, slow); run list (order, the cap of 10, running never dropped, stop); filter; failure message (200 lines, 16 KB, fences); target session; cache round trip and the schema 6 → 7 migration; layout round trip.
- Terminal: `interrupt` ends `sleep 30` under `/bin/sh`; `kill` ends a process that traps SIGINT.
- Window (`#[gpui_kit::test]`, `program_factory` with `/bin/sh`): the tree and the icon; row actions and Enter; a passing and a failing run; Stop; Filter and Escape; Collapse All; the trust dialog and Cancel; a failure sent to the fake agent's session, idle and in a turn (queued); "Send to agent" filling the composer after a draft; no session → disabled with the tooltip; worktree directory; the menu items' enabled state and Run Last Task.
