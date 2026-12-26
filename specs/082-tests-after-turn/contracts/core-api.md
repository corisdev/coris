# Contract: core API

## `coris_project::testing` (`after_turn.rs`)

```rust
pub enum Choice { Off, ChangedPackages, AllTests }
impl Choice { pub const ALL; pub fn label(self) -> &'static str; pub fn key(self) -> Option<&'static str>; pub fn from_key(&str) -> Self; }

impl Base { pub fn changed(&self, now: &FolderTests) -> Vec<PathBuf>; }

/// What to run after files changed; empty: nothing.
pub fn picks_after(folder: &FolderTests, changed: &[PathBuf], choice: Choice) -> Vec<Pick>;
/// The names of the packages in picks.
pub fn package_names(folder: &FolderTests, picks: &[Pick]) -> Vec<String>;
/// "cargo test -p <changed packages>", for the dialog.
pub fn commands_after(folder: &FolderTests, choice: Choice, reporters: &Path) -> Vec<String>;

impl Turns {
    pub fn start_turn(&mut self, root: &Path, session: &str, turn: u32, at: SystemTime) -> Started;
    pub fn base_read(&mut self, root: &Path, folder: Arc<FolderTests>);
    pub fn base(&self, root: &Path) -> Option<Base>;
    pub fn is_last(&self, root: &Path, session: &str, turn: u32) -> bool;
    pub fn end_turn(&mut self, root: &Path, of: Due, turn: u32, normal: bool, picks: Vec<Pick>) -> bool;   // the line waits
    pub fn end_session(&mut self, session: &str) -> Vec<PathBuf>;                         // runs to stop
    pub fn sessions(&self) -> BTreeSet<String>;                                           // with a turn, a wait or a run
    pub fn next(&mut self, taken: impl Fn(&Path) -> bool) -> Option<Next>;
    pub fn run_now(&mut self, line: u64) -> Option<Next>;
    pub fn cancel(&mut self, line: u64);
    pub fn forget(&mut self, root: &Path) -> Vec<Due>;                                    // turned on or off
    pub fn run_over(&mut self, root: &Path) -> Vec<Due>;
    pub fn order(&self) -> &[PathBuf];
    pub fn waiting(&self) -> Vec<(Due, WaitsFor)>;
}
```

## `coris_workspace::StateStore`

```rust
pub fn tests_after_turn(&self, folder: &Path) -> Option<String>;
pub fn save_tests_after_turn(&self, folder: &Path, choice: Option<&str>) -> Result<(), StateError>;
```

## `coris_agent`

```rust
Entry::Tests(TestsLine)
AgentProcess::show_tests(&self, session: &SessionId, line: TestsLine)   // new, or in place of the one with its id
Conversation::tests_line(&self) -> Option<&TestsLine>                   // the last one, unless a turn began after it
TestsLine::{text(now), parts(now), names(), row_note()}
```

The line is never part of a prompt. The export has its words. `attempts::last_agent_test` reads a line that is done, or whose tests did not build or start.
