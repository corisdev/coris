# Contract: core API of the Tasks view

The functions `coris_ui` calls. Each has at least one test in its crate (constitution II). Types are in [../data-model.md](../data-model.md).

## `coris_project::tasks`

```rust
/// Reads the folder's task sources. Only reads files and directories: never
/// starts a program. `cached` are the tool-listed tasks saved for the folder.
pub fn list_folder(root: &Path, cached: &[CachedSource]) -> FolderTasks;

/// One parser per format; each takes the file's text and returns its tasks or
/// the reason it cannot be read. Public for tests and for `list_folder`.
pub fn cargo_tasks(manifest: &str, config: Option<&str>, bin_files: &[String]) -> Result<Vec<TaskDef>, String>;
pub fn npm_tasks(package_json: &str, manager: PackageManager) -> Result<Vec<TaskDef>, String>;
pub fn just_tasks(justfile: &str) -> Vec<TaskDef>;
pub fn make_tasks(makefile: &str) -> Vec<TaskDef>;
// P3
pub fn taskfile_tasks(yaml: &str) -> Result<Vec<TaskDef>, String>;
pub fn compose_tasks(yaml: &str) -> Result<Vec<TaskDef>, String>;
pub fn composer_tasks(json: &str) -> Result<Vec<TaskDef>, String>;
pub fn deno_tasks(jsonc: &str) -> Result<Vec<TaskDef>, String>;
pub fn pyproject_tasks(toml: &str, has_uv_lock: bool) -> Result<Vec<TaskDef>, String>;
pub fn terraform_dirs(root: &Path) -> Vec<PathBuf>;

/// Runs the tool of a tool-listed source in `dir` and parses what it prints.
/// Called only from Refresh, after the trust check, off the UI thread.
pub fn list_with_tool(kind: SourceKind, dir: &Path, env: &[(OsString, OsString)]) -> Result<Vec<TaskDef>, ToolError>;
pub enum ToolError { Missing, TimedOut, Failed(String) }
pub fn gradle_output(text: &str) -> Vec<TaskDef>;
pub fn rake_output(text: &str) -> Vec<TaskDef>;
pub fn mix_output(text: &str) -> Vec<TaskDef>;

/// "1 of 2 up" for a Compose source, asked of Docker (Refresh only).
pub fn compose_running(dir: &Path, env: &[(OsString, OsString)]) -> Option<usize>;

/// Rows.
pub fn tree_rows(folders: &[FolderTasks], collapsed: &BTreeSet<String>, filter: &str) -> Vec<TreeRow>;
pub fn recent_rows(runs: &RunList, pins: &[TaskKey], folders: &[FolderTasks]) -> Vec<RecentRow>;
pub fn find_task<'a>(folders: &'a [FolderTasks], key: &TaskKey) -> Option<(&'a TaskSource, &'a TaskDef)>;

/// Where "Run and send failures" runs for a session on a worktree.
pub fn dir_in_worktree(folder: &Path, source_dir: &Path, worktree: &Path) -> Option<PathBuf>;

impl RunList {
    pub fn start(&mut self, run: NewRun) -> RunId;
    pub fn finish(&mut self, id: RunId, code: Option<i32>, output: Option<String>);
    pub fn stop_requested(&mut self, id: RunId);
    pub fn terminal_closed(&mut self, terminal: u64);
    pub fn running(&self) -> impl Iterator<Item = &TaskRun>;
    pub fn last(&self) -> Option<&TaskKey>;
}
impl RunState { pub fn text(&self, now: Instant, started: Instant) -> String; }
```

Guarantees:

- `list_folder` and every parser are free of process spawns (SC-002's test runs them with a `PATH` of stubs that would leave a marker).
- A file that does not parse gives `SourceState::Unreadable` for that source and leaves the folder's other sources listed.
- `finish` keeps at most 10 finished runs and every running one.
- `list_with_tool` ends within 60 s, never reads stdin, and never goes through a shell.

## `coris_workspace::state`

```rust
impl StateStore {
    pub fn task_cache(&self, folder: &Path) -> Result<Vec<CachedTasks>, StateError>;
    pub fn save_task_cache(&self, folder: &Path, cache: &CachedTasks) -> Result<(), StateError>;
}
```

Schema 7 adds `task_cache`; a database at schema 6 is migrated in place; a read-only store ignores the save, as for the other tables.

## `coris_agent`

```rust
pub fn task_failure_message(command: &str, code: i32, place: &str, lines: &[String]) -> String;
pub fn task_target<'a>(sessions: impl IntoIterator<Item = (&'a SessionInfo, u64)>, selected: Option<&SessionId>, folder: &Path) -> Option<&'a SessionInfo>;
```

Guarantees: the message holds at most 200 lines and 16 KB of output, cut from the start on a line boundary; the fence is longer than any backtick run in the output; closed and done sessions are never a target.

## `coris_terminal`

```rust
impl Terminal {
    /// SIGINT to the foreground process group.
    pub fn interrupt(&self);
    /// SIGKILL to it, and to the started program.
    pub fn kill(&self);
}
```

## What `coris_ui` does itself

Draws rows, owns the 1 s tick of running rows and the 5 s Stop timer, opens the dialogs (`trust`, the "asks first" confirmation), builds the `SpawnCommand` (`<shell> <args> -c <command>` in the run's directory), observes the terminal's exit, and calls `AgentSessions::send` or fills the composer. It holds no parsing, no state rules and no message text.
