# Data model: Tasks view

Types are plain Rust in core crates; none carries a GPUI, parser or `coris_terminal` type. See [contracts/core-api.md](./contracts/core-api.md) for the functions.

## `coris_project::tasks`

### `SourceKind`

`Cargo`, `Npm`, `Just`, `Make`, `Taskfile`, `Compose`, `Composer`, `Deno`, `Pyproject`, `Terraform`, `Gradle`, `Maven`, `Rake`, `Mix`.

- `label()`: the name on the source row ("Cargo", "npm scripts", "justfile", "Makefile", "Taskfile", "Compose", "Composer", "Deno", "pyproject", "Terraform", "Gradle", "Maven", "Rake", "Mix").
- `tool_listed()`: true for Gradle, Maven, Rake, Mix.
- `tool()`: the program's name, for "<tool> not found".

### `TaskSource`

| Field | Type | Notes |
|---|---|---|
| `kind` | `SourceKind` | |
| `file` | `PathBuf` | the defining file, absolute; for Terraform the directory |
| `dir` | `PathBuf` | where its tasks run; the file's directory |
| `label` | `String` | `kind.label()`, or "Terraform envs/dev" |
| `detail` | `String` | muted text after the label: the file name; later "1 of 2 up" for Compose |
| `state` | `SourceState` | |
| `tasks` | `Vec<TaskDef>` | empty unless `Listed` or `Stale` |

### `SourceState`

- `Listed`
- `Unreadable { reason }` → row "Could not read <file>", reason in the tooltip
- `NeedsRefresh` → "Press Refresh to list" (tool-listed, no cache)
- `Stale` → tasks from the cache, "May be out of date" (build file's mtime differs)
- `ToolMissing` → "<tool> not found"; cached tasks, if any, stay
- `TimedOut` → "Timed out"; cached tasks stay

Transitions of a tool-listed source: `NeedsRefresh` → (Refresh, trusted) → `Listed` | `ToolMissing` | `TimedOut`; `Listed` → (build file changes) → `Stale` → (Refresh) → `Listed`. After a restart: `Listed` or `Stale` from the cache, by mtime.

### `TaskDef`

| Field | Type | Notes |
|---|---|---|
| `name` | `String` | "test", "run api-server" |
| `shown` | `String` | the muted command text: "cargo test", "alias · xtask ci", the script's text, "install dependencies", "terraform apply · asks first" |
| `command` | `String` | what `sh -c` runs: "cargo test", "pnpm run dev", "terraform apply" |
| `line` | `u32` | 1-based line in `file` (R3) |
| `dimmed` | `bool` | a tool default (install) |
| `asks_first` | `bool` | Terraform apply |

### `FolderTasks`

`root: PathBuf`, `language: Option<&'static str>`, `sources: Vec<TaskSource>` in the order of R4's table (Terraform directories sorted by path). No sources → the folder row says "No tasks found".

### `CachedSource`

`kind: SourceKind`, `mtime: i64`, `tasks: Vec<TaskDef>`: what `list_folder` is given for the tool-listed sources. `coris_ui` builds it from `coris_workspace`'s `CachedTasks`, since neither core crate depends on the other.

### `TaskKey`

`folder: PathBuf`, `file: PathBuf` (relative to the folder), `name: String`. Identifies a task across re-listing: pins, Run Last Task, a run's link back to its task.

### `RunId`

`u64`, counted per window.

### `TaskRun`

| Field | Type | Notes |
|---|---|---|
| `id` | `RunId` | |
| `task` | `TaskKey` | |
| `name`, `command` | `String` | copied, so the row survives a re-list or a removed folder |
| `place` | `String` | folder name, or the worktree's branch (User Story 3, scenario 6) |
| `dir` | `PathBuf` | where it ran |
| `terminal` | `Option<u64>` | the terminal's id; `None` once that terminal is closed |
| `started` | `Instant` | |
| `state` | `RunState` | |
| `send_to` | `Option<String>` | the target session's id, for "Run and send failures" |
| `output` | `Option<String>` | the last lines, kept for a failed run only (R9) |

### `RunState`

`Running` → `Passed { secs }` | `Failed { code, secs }` | `Stopped { secs }`.

- Exit 0 → `Passed`; another code or a signal → `Failed` (a signal shows as code 128 + n when known, else −1); Stop pressed before the end, or the terminal closed while running → `Stopped`.
- Texts: running "1m 12s" (the session sidebar's `duration_text` format), "✓ 8s", "exit 101", "stopped".

### `RunList`

`runs: Vec<TaskRun>`, newest first; `last: Option<TaskKey>` for Run Last Task.

- `start` puts a run on top.
- `finish` sets the end state, then drops the oldest finished runs beyond 10; running runs are never dropped (FR-010).
- `terminal_closed(terminal)` clears the link, and stops a running run.
- Not serialized.

### Rows of the view

`recent_rows(runs, pins, folders)`: runs newest first, then pinned tasks that have no run in the list (User Story 5, scenario 5).

`tree_rows(folders, collapsed, filter)`: `Folder { root, name, language, empty }`, `Source { .. }`, `Task { key, def }` with their depth; a filter keeps tasks whose name or `shown` contains the text (case-insensitive) and expands their parents.

## `coris_workspace`

### `Layout` (additions, all `#[serde(default)]`)

- `collapsed_tasks: Vec<String>`: folder roots and `root` + U+001F + source file keys that are collapsed.
- `pinned_tasks: Vec<PinnedTask>` with `folder`, `file`, `name` (the fields of `TaskKey`; `coris_workspace` does not depend on `coris_project`).
- `LayoutTab::Tasks`.

### `task_cache` table (schema 7)

`folder TEXT`, `kind TEXT`, `mtime INTEGER`, `json TEXT` (the tasks as `[{name, shown, command}]`), primary key `(folder, kind)`.

`CachedTasks { kind: String, mtime: i64, tasks: Vec<CachedTask> }`.

## `coris_agent`

- `task_failure_message(command, code, place, lines) -> String`: "`<command>` failed with exit code <code> in <place>:" then the fenced output, at most the last 200 lines and 16 KB.
- `task_target(sessions, selected, folder) -> Option<&SessionInfo>` over `(info, last_activity)` pairs (R10).

## `coris_terminal`

- `Terminal::interrupt()`, `Terminal::kill()` (R8). No new type.

## `coris_ui`

- `TerminalTab.task: Option<RunId>`: the tab stays open after its program ends and shows the task's end line.
- `TasksPanel` (entity): `folders: Vec<FolderTasks>`, `runs: RunList`, `collapsed`, `pins`, `filter: Option<Entity<InputState>>`, `selected: Option<RowId>`, plus the per-folder listing job and trust flags. Everything it decides goes through the functions above.
