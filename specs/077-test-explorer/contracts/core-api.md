# Contract: core API of the tests

What `coris_ui` calls. Types are in [../data-model.md](../data-model.md). Each function has tests in its crate.

## `coris_project::testing`

```rust
/// Reads the folder's tests. Only reads files: never starts a program. What did not change since `before` is not
/// parsed again.
pub fn list_tests(root: &Path, before: Option<&FolderTests>, cancel: &AtomicBool) -> FolderTests;
/// The innermost test or group around a line.
pub fn at_line(items: &[(TestId, Item)], line: u32) -> Option<&TestId>;

impl FolderTests {
    /// The directories whose changes matter, for `Watcher::watch_tree`.
    pub fn dirs(&self) -> Vec<PathBuf>;
    /// Takes over what only runs told of, except what went with its file.
    pub fn keep_found(&mut self, before: &Self);
    /// The files written or deleted since, for `Results::files_changed`.
    pub fn changed_since(&self, before: &Self) -> Vec<(PathBuf, Option<SystemTime>)>;
    pub fn knows(&self, file: &Path) -> bool;
    /// The items of one file's text as it is in the editor.
    pub fn items_of(&self, file: &Path, text: &str) -> Vec<(TestId, Item)>;
    pub fn find(&self, id: &TestId) -> Option<&Item>;     // and `target`, `package`, `is_empty`
    pub fn tests_in(&self, pick: &Pick) -> Vec<TestId>;
}

/// The commands that run exactly `picks`, and why some of them do not run.
pub fn commands(folder: &FolderTests, picks: &[Pick], reporters: &Path) -> (Vec<TestCommand>, Option<CannotRun>);
pub enum CannotRun {
    NotInstalled { tool: Tool, dir: PathBuf },
    TooOld { tool: Tool, version: String, needed: u32 },
    SkippedInCode,
}
/// Writes the reporters of Vitest and Jest into `dir`, those that are not there as they should.
pub fn write_reporters(dir: &Path) -> std::io::Result<()>;

impl Reader {
    pub fn new(folder: &FolderTests, command: &TestCommand) -> Self;
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event>;   // `gap` and `finish` too
}

impl Results {
    pub fn begin(&mut self, root: &Path, picks: Vec<Pick>, commands: Vec<TestCommand>, since: SystemTime) -> TestRunId;
    pub fn apply(&mut self, id: TestRunId, folder: &mut FolderTests, event: Event);
    /// The command ended, `ok` as a program says it; gives the next one, or `None` when the run is over.
    pub fn command_ended(&mut self, id: TestRunId, stopped: bool, ok: bool) -> Option<&TestCommand>;
    pub fn files_changed(&mut self, folder: &FolderTests, changed: &[(PathBuf, Option<SystemTime>)]);
    /// Drops the results of tests that a new listing no longer has.
    pub fn listed(&mut self, folder: &FolderTests);
    pub fn forget(&mut self, root: &Path);
    pub fn of(&self, id: &TestId) -> Option<&TestResult>;
    /// The state of a test or a group.
    pub fn look(&self, id: &TestId, item: &Item) -> Look;
    pub fn failed(&self, folder: &FolderTests) -> Vec<TestId>;   // `any_failed` for all folders
    pub fn run(&self, id: TestRunId) -> Option<&TestRun>;        // `runs`, `run_of(root)`, `is_running(root)`
}
/// The rows of one folder, whose own row has `label`, with the numbers for the filter's chips.
pub fn rows(folder: &FolderTests, label: &str, results: &Results, collapsed: &HashSet<Pick>, filter: &Filter) -> Rows;
```

Guarantees:

- `list_tests` and `items_of` start no process and read nothing outside `root` except the manifest of a Cargo
  workspace above it.
- `commands` never selects a known test that was not asked for, except the two of one Vitest or Jest file that
  FR-006 excepts.
- No text from the folder is in `script` unless it is made of plain characters.
- `Reader` accepts bytes cut anywhere, and output of any size with bounded memory.
- After the last command no test of the run is `Running`.

## `coris_project`, changed

```rust
impl Watcher {
    /// Reports changes in `dirs`, all inside `root`: one recursive watch on macOS, one per directory elsewhere.
    pub fn watch_tree(&mut self, root: &Path, dirs: &[PathBuf]) -> Result<(), ProjectError>;
    pub fn unwatch_tree(&mut self, root: &Path);
}
```

## `coris_lsp`

```rust
/// The errors a run of a task or of tests reported, for "Did not build".
impl Registry { pub fn run_errors(&self, id: RunId) -> Vec<(&Path, &Diagnostic)>; }
```

## `coris_agent`

```rust
pub struct FailedTest { pub name: String, pub place: Option<String>, pub message: String }
/// At most `TASK_OUTPUT_BYTES`; says how many tests are left out. The command goes when it takes over half of that.
pub fn test_failures_message(place: &str, tests: &[FailedTest], command: &str) -> String;
```
