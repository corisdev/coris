# Contract: core API

Names and behavior are the contract. No protocol, `alacritty_terminal` or GPUI type appears.

## `coris_agent`

```rust
impl AgentProcess {
    /// Asks the agent to stop this task only. The answer comes as `SessionEvent::Task`.
    pub fn stop_task(&self, session: &SessionId, task: &TaskId);
    /// Zero while a turn, Remote Control or background work of any session runs.
    pub fn idle_for(&self) -> Duration;
}

pub enum TaskChange {
    Started(BackgroundTask),
    /// Name, whether it can be stopped.
    Updated { id: TaskId, name: Option<String>, can_stop: Option<bool> },
    Stopping(TaskId),
    StopFailed(TaskId),
    Output { id: TaskId, bytes: Vec<u8>, replace: bool },
    Ended { id: TaskId, state: TaskState, reason: Option<String>, at: u64 },
}

/// What a question says about the tasks that will stop: up to three names, and how many more.
pub struct EndingTasks { pub names: Vec<String>, pub more: usize }
pub fn ending(names: &[String]) -> Option<EndingTasks>;   // None: nothing to ask about
```

- `Started` for a known id changes nothing but the name and `can_stop`.
- `Output` for an ended task is taken: the last lines may come after the end.
- `Debug` of `TaskChange` and `TaskOutput` prints lengths, never bytes or names.

## `coris_terminal`

```rust
impl Terminal {
    /// A screen without a program: output only. `write`, `key`, `paste`, `mouse`, `run` and `kill`
    /// do nothing; `at_prompt` is false; `exit` is None; `take_clipboard` is None.
    /// Relative paths in links start at `folder`.
    pub fn output(folder: Option<PathBuf>, size: TerminalSize, palette: Palette) -> Terminal;
    pub fn is_output(&self) -> bool;
    pub fn feed(&self, bytes: &[u8]);
    pub fn reset(&self);            // before a replaced output
    pub fn history_is_full(&self) -> bool;
    pub fn all_text(&self) -> String;   // Copy all
}
/// The last `n` lines that are not blank, as plain text.
pub fn plain_tail(bytes: &[u8], n: usize) -> Vec<String>;
```

`feed` after `scroll` up keeps the rows in view where they are, as `hold_view` does for find.

## `coris_workspace`

`SessionRows` reads and writes `session_task` with the other parts of a session, in the same
transaction.
