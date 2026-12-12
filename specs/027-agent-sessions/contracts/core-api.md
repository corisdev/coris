# Contract: core crate additions

Types are in [data-model.md](../data-model.md); decisions in [research.md](../research.md). Nothing here depends on GPUI (Principle I); no ACP, `git2` or `rusqlite` type appears in a public signature (Principle V).

## `coris_agent`

### Registry, detection, install

```rust
pub fn builtin_agents() -> Vec<AgentDefinition>;                 // exists; gains pinned InstallRecipe
impl Registry {
    pub fn new(builtin: Vec<AgentDefinition>, user: Vec<AgentDefinition>,
               lookup: &CommandLookup) -> (Registry, Vec<RegistryError>);
    pub fn entries(&self) -> &[AgentEntry];
    pub fn get(&self, id: &str) -> Option<&AgentEntry>;
}
pub struct CommandLookup { /* login PATH + <data>/agents */ }
impl CommandLookup {
    pub fn new(env: &[(OsString, OsString)], agents_dir: PathBuf) -> Self;
    pub fn resolve_acp(&self, def: &AgentDefinition) -> Option<ResolvedCommand>;  // managed → PATH → npx (R12)
    pub fn find(&self, program: &str) -> Option<PathBuf>;                         // file checks only (FR-002)
}
pub fn install_command(recipe: &InstallRecipe, agents_dir: &Path, id: &str) -> Command;  // `npm install --prefix …` (run by the UI on click)
```

### Agent processes and sessions

```rust
pub struct Spawn {
    pub agent: AgentDefinition,
    pub command: ResolvedCommand,
    pub env: Vec<(OsString, OsString)>,   // login env (R13); NO_BROWSER, the Claude override, then the entry's env laid over it
    pub cwd: PathBuf,                     // first session's directory
}

pub struct AgentProcess { /* command sender, driver thread, traffic log */ }
impl AgentProcess {
    pub fn start(spawn: Spawn) -> (AgentProcess, UnboundedReceiver<AgentEvent>);
    #[cfg(feature = "test-support")]
    pub fn in_process(agent: AgentDefinition, script: testing::Script)
        -> (AgentProcess, UnboundedReceiver<AgentEvent>);

    pub fn open(&self, session: SessionId, workdir: PathBuf, resume: Option<String>);
    pub fn prompt(&self, session: &SessionId, text: String);
    pub fn cancel(&self, session: &SessionId);
    pub fn decide(&self, session: &SessionId, request: RequestId, option: PermissionOptionId);
    pub fn answer_read(&self, request: RequestId, text: Option<String>);
    pub fn answer_write(&self, request: RequestId, written: bool);
    pub fn set_mode(&self, session: &SessionId, mode: String);
    pub fn set_config(&self, session: &SessionId, id: String, value: String);
    pub fn close(&self, session: &SessionId);
    pub fn idle_for(&self) -> Duration;          // since the last live turn (R9 idle stop)
    pub fn traffic(&self) -> Vec<String>;        // redacted ring (R16)
    pub fn shutdown(self);                       // stdin closed, SIGTERM to the group, 2 s, SIGKILL
}
```

| Call | Behaviour |
|---|---|
| `start` | Spawns the process (R1) and emits `Process(Starting)`. Runs `initialize` (fs read/write, terminal auth, no terminal, R4), racing the process exit (R9). Refuses any protocol other than v1. Then `Process(Ready)`. After 20 s still starting: `Process(StillStarting)`. On failure: `Process(Crashed{stderr_hint})`. |
| `open` | `session/new` with `workdir`. With `resume`, it is `session/load` (replay dropped) or `session/resume`, and if neither is possible, a new session with `Notice::CannotResume` (R7). Emits `AgentSessionId`, `Modes`, `Config` and `State(Idle)`. Updates that arrive before the session id is known are buffered (R2). |
| `prompt` | Only when the session is Idle. Appends `Entry::User`, emits `State(Running)` and sends `session/prompt`. Updates stream as `Conversation`. On the response: `State(Idle)` and `close_turn` of the session's review. A stop reason other than end_turn or cancelled adds a notice. |
| `cancel` | Sends `session/cancel`. Pending permissions become `Cancelled`, and running tool calls become Cancelled. An "aborted" error counts as cancelled. With no answer after 10 s, the turn is ended locally (R9). |
| `decide` | `Selected(option)` when the request is pending and the option is one of its own; otherwise ignored. |
| `answer_read` | Answers with `text`; with `None`, the disk text (also used after 2 s without an answer). `line`/`limit` applied. |
| `answer_write` | `written: false`: the core writes the disk. Either way the agent gets success and `FileChanged{before, after, FsWrite}` is emitted. |
| `close` | Removes the session from the process. The process stays for the agent's other sessions. |
| Crash | Every session with a live turn gets `Notice::Disconnected` and `State(Idle)` with `connected = false`. The next `open` or `prompt` restarts the process (the UI calls `start` again) and resumes (R9). |

Agent requests the driver serves:

| From the agent | Handling |
|---|---|
| `session/update` | routed by session id; converted to `Update`; `Conversation::apply`; emitted. Edit, delete or move tool calls also emit snapshot start and end (R5). |
| `session/request_permission` | `Entry::Permission`, `State(NeedsApproval)`, responder stored; replaces a pending request on the same tool call |
| `$/cancel_request` for a pending permission | the entry becomes `Cancelled` |
| `fs/read_text_file` | path rule (R4): outside the directory → error; inside → `FileReadRequested`, answered by `answer_read` or after 2 s |
| `fs/write_text_file` | path rule: outside → error; inside → `FileWriteRequested`; once written → success and `FileChanged` |
| other methods | `-32601`; bad params `-32602` |

### Conversation and review (pure)

```rust
impl Conversation {
    pub fn apply(&mut self, update: Update) -> Vec<Change>;   // R8 merge rules
    pub fn entries(&self) -> &[Entry];
    pub fn pending_permissions(&self) -> usize;
}
impl ReviewStore {
    pub fn record(&mut self, turn: u32, path: &Path, before: Option<&str>, after: Option<&str>, source: ChangeSource);
    pub fn files(&self, turn: u32) -> Vec<FileReview>;         // hunks via coris_git::diff_texts in coris_ui
    pub fn keep(&mut self, turn: u32, path: &Path, hunk: Option<usize>);
    pub fn reject(&mut self, turn: u32, path: &Path, hunk: Option<usize>, current: Option<&str>)
        -> Result<Option<String>, NoLongerApplies>;            // text to write; None = delete
    pub fn close_turn(&mut self, turn: u32);
    pub fn tally(&self) -> ChangeTally;
}
```

`ReviewStore` holds texts and hunk states, and takes its hunks from `coris_git::diff_texts`: `coris_agent` gains a dependency on `coris_git` (core on core, Principle I holds), so there is one diff implementation (Principle VI). It uses only that pure function; worktree writes stay with the UI's trust check.

### Saving, naming, testing

```rust
impl SavedSession { pub fn from_live(..) -> Self; pub fn to_json(&self) -> String; pub fn from_json(&str) -> Result<Self, AgentError>; }
pub fn suggest_branch(prefix: &str, task: &str, taken: &dyn Fn(&str) -> bool) -> String;
pub fn worktree_dir(location: &Path, folder_name: &str, branch: &str) -> PathBuf;
pub fn expand_home(path: &str, home: &Path) -> PathBuf;
```

`testing::Script` (feature `test-support`): `on_prompt(text)` with steps `say(id, chunks)`, `think`, `plan`, `plan_update`, `tool`, `tool_upsert`, `update`, `ask_permission` with `then_on(kind, steps)`, `read`, `write`, `edit_behind_back(path, text)`, `wait_cancel`, `abort_error`, `stderr`, `garbage`, `exit(code)`; `supports_load(bool)` with replay; `to_file`/`from_file` for `coris-fake-agent`.

### Errors

`AgentError` gains `Protocol(String)`, `UnsupportedProtocol(u16)`, `LoginNeeded(String)`, `OutsideWorkdir(PathBuf)`, `SavedVersion(u32)`. `RegistryError::InvalidEntry { id, reason }`.

## `coris_git`

```rust
pub fn diff_texts(path: &Path, old: Option<&str>, new: Option<&str>) -> FileDiff;   // side = Proposed
trait GitRepository {
    fn default_branch(&self) -> Result<Option<String>, GitError>;
    fn worktrees(&self) -> Result<Vec<WorktreeInfo>, GitError>;
    fn add_worktree(&self, path: &Path, branch: &str, base: &str) -> Result<(), GitError>;
    fn remove_worktree(&self, path: &Path) -> Result<(), GitError>;
}
```

| Call | Checked first | git | Result |
|---|---|---|---|
| `add_worktree` | `is_valid_branch_name`; the branch does not exist; `path` is absent or empty; `base` resolves | `git worktree add -b <branch> <path> <base>` | `Ok`; on failure, the branch is deleted if git created it, then `Err(Command(output))` (FR-013) |
| `remove_worktree` | the worktree is clean | `git worktree remove <path>` | `Ok`; the branch is kept (FR-014) |

The UI applies the trust check of `004` FR-019 before calling either write.

## `coris_settings`

`Settings.sessions: SessionSettings { default_agent, run_in: RunIn::{Worktree, Folder}, worktree_location, branch_prefix }`.

`SettingsStore::agents() -> BTreeMap<String, AgentSettings { name, acp, cli, env }>` reads the user layer only. `[agents]` in another layer produces a `LayerError` and is ignored (R12).

## `coris_workspace`

`StateStore::save_session(&WorkspaceKey, id, position, json)`, `delete_session(&WorkspaceKey, id)` and `load_sessions(&WorkspaceKey) -> Vec<(String, String)>`. Schema version 2.

## `coris_terminal`

`login_environment() -> &'static [(OsString, OsString)]` (R13).
