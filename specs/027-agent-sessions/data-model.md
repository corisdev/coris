# Data model: Agent sessions over ACP

All types below are Coris's own (Principle V). Protocol types are converted at the boundary inside `coris_agent::acp` and never leave it. Fields are listed with the requirement or research note they serve.

## `coris_agent`

### Registry

| Type | Fields | Notes |
|---|---|---|
| `AgentDefinition` (exists) | `id`, `name`, `acp: Option<Command>`, `cli: Option<Command>`, `env`; add `install: Option<InstallRecipe>` | built-ins carry a recipe (R12). A built-in's prompt cache window is not a field: `cache_window_minutes(id) -> Option<u64>` gives it by agent id (Claude Code: 60), so it holds when the settings replace the built-in's commands (User Story 10, FR-031) |
| `InstallRecipe` | `npm_package`, `version` (pinned), `bin` | `npm install --prefix <data>/agents/<id>` on click |
| `ResolvedCommand` | `program`, `args`, `via: Managed \| Path \| Npx` | the first hit of R12's order |
| `AgentEntry` | `definition`, `installed: Installed`, `source: Builtin \| User` | what the dialog lists (US1.2) |
| `Installed` | `Found { acp: Option<ResolvedCommand>, cli: Option<PathBuf> }` \| `Missing { program, installable: bool }` | decided by file checks only (FR-002, R12) |
| `Registry` | ordered `Vec<AgentEntry>`; `get(id)`, `default(id)` | built-ins first, then user entries; same id overrides (FR-001) |

Validation: an entry needs a non-empty `name` and at least one of `acp`, `cli`; otherwise `RegistryError::InvalidEntry { id, reason }`, the rest still load (US6.5).

### Session

| Type | Fields | Notes |
|---|---|---|
| `SessionId` (exists) | `String`, `s-<unix millis>-<counter>`, no new dependency | Coris's id, stable across restarts |
| `SessionWorkdir` (exists) | `Project(path)` \| `Worktree { project, worktree }`; add `branch`, `base` to `Worktree` | FR-003 |
| `RunMode` | `Chat` \| `Terminal` | US6.3 |
| `SessionInfo` | `id`, `agent_id`, `agent_name`, `folder` (workspace folder root), `workdir`, `run_mode`, `title`, `created_at`, `state`, `agent_session_id: Option<String>`, `changes: ChangeTally`, `commands: Vec<SlashCommand { name, description, hint }>` (from `available_commands_update`), `last_turn_ended_at: Option<u64>` (Unix ms, set when a turn ends however it ended; FR-030) | sidebar row, saved |
| `SessionState` | `Starting`, `Idle`, `Running`, `NeedsApproval`, `Done`, `Failed { reason }` | FR-005; `connected: bool` alongside, false when the agent's process is stopped (idle, crash) and the session reconnects on demand |
| `ChangeTally` | `files: BTreeSet<PathBuf>`, `added`, `removed` | US2.6 |
| `SessionModes` | `current: Option<String>`, `available: Vec<ModeChoice { id, name, description, skips_permissions }>` | R6 |
| `ConfigChoice` | `id`, `name`, `current`, `values: Vec<(value, name)>` | model control (R6) |

State transitions:

```
Starting ──ready──► Idle ──prompt──► Running ──end_turn / cancelled──► Idle
   │                 │                 │  ▲
   │                 │                 ▼  │ decided / cancelled
   │                 │           NeedsApproval
   ├─error──► Failed ◄──── start failed (cannot resume gives a notice and a new conversation, R7)
   │      Running/NeedsApproval ──agent process crash──► Idle (connected = false, notice)
   │                 │
   └──── end ───────►Done ◄──── end (any live state)   ; Done/Failed ──resume / restart──► Starting
```

`NeedsApproval` holds while at least one permission entry is pending; the count is kept for the title bar (FR-005).

### Conversation

`Conversation { entries: Vec<Entry> }`, with `apply(update: Update) -> Vec<Change>` where `Change = Appended(index) | Changed(index)` (R8).

| `Entry` variant | Fields |
|---|---|
| `User { text }` | the prompt as sent |
| `Agent { text }` | Markdown, grown by chunks |
| `Thought { text }` | collapsed in the UI (US1.8) |
| `Plan { items: Vec<PlanItem { text, priority, status: Pending \| InProgress \| Done }> }` | one per conversation, replaced in place |
| `Tool(ToolCall)` | see below |
| `Permission(PermissionRequest)` | see below |
| `Notice(Notice)` | `Stopped`, `Failed { reason, stderr_hint }`, `Disconnected { stderr_hint }`, `StillStarting`, `LoginNeeded { message, methods }`, `CannotResume`, `ContextLost`, `NewConversation` (divider), `Unsupported { kind, name }` |
| `TurnSummary { turn }` | end of a turn with changes; the UI draws Review / Keep all / Reject all from `ReviewStore` |
| `TurnEnd { at }` | end of every turn, however it ended (Unix ms); the UI shows the time under the turn |

`ToolCall { id, kind: ToolKind, title, status: Pending \| Running \| Completed \| Failed \| Cancelled, locations: Vec<PathBuf>, command: Option<String>, output: Vec<String> (text contents), diffs: Vec<ProposedDiff>, added, removed, started_at, ended_at }`. `Agent` and `Thought` entries carry `message_id: Option<String>`; `Thought` also its duration (R8, R15).

`ToolKind`: `Read, Edit, Create, Delete, Move, Search, Run, Fetch, Think, Other` (the spec's verbs; R8 mapping).

`ProposedDiff { path, old_text: Option<String>, new_text }`

`PermissionRequest { id: RequestId, tool_call: String, title, kind: Command \| Edit \| Other, command: Option<String>, diffs: Vec<ProposedDiff>, options: Vec<PermissionOption { id, kind, label }>, state: Pending \| Decided { option, kind } \| Cancelled }`

`PermissionOptionKind`: `AllowOnce`, `AllowAlways`, `RejectOnce`, `RejectAlways`. The existing `PermissionDecision` enum is replaced by this (it had no "reject always" and no option id).

Validation rules:
- A decision MUST name one of the request's own options (FR-009); a decision for a request that is no longer pending is ignored.
- A new request on the same tool call cancels the pending one (R5).

### Review (R5)

`ReviewStore { turns: Vec<TurnChanges> }` per session; `TurnChanges { turn, files: BTreeMap<PathBuf, FileChange> }`; `FileChange { before: Option<String> (None = created), after: Option<String> (None = deleted), hunks: Vec<HunkState: Pending | Kept | Rejected>, source: FsWrite | Snapshot }`.

Operations, pure, returning the text to write or `NoLongerApplies`: `record_write(turn, path, before, after)`, `snapshot_start(tool_call, path, text)`, `snapshot_end(tool_call, path, text)`, `keep(turn, path, hunk?)`, `reject(turn, path, hunk?, current_text) -> Result<Option<String>, NoLongerApplies>`, `reject_turn(turn, current_texts)`, `close_turn(turn)` (pending → kept).

### Messages across the agent's driver thread (R2)

One `AgentProcess` per agent; sessions are addressed by `SessionId`.

`AgentCommand`: `Open { session, workdir, resume: Option<String> }`, `Prompt { session, text }`, `Cancel { session }`, `Decide { session, request, option }`, `AnswerRead { request, text: Option<String> }`, `AnswerWrite { request, written: bool }`, `SetMode { session, id }`, `SetConfig { session, id, value }`, `Close { session }`, `Shutdown`.

`AgentEvent`: `Process(Starting | Ready | StillStarting | Stopped { idle: bool } | Crashed { stderr_hint })`, `Session { session, event: SessionEvent }`.

`SessionEvent`: `State(SessionState)`, `Conversation(Vec<Change>, snapshot of changed entries)`, `Modes(SessionModes)`, `Config(Vec<ConfigChoice>)`, `FileReadRequested { request, path }`, `FileWriteRequested { request, path, text }` (the UI writes through an open buffer and answers `written: true`, else `false` and the core writes the disk), `FileChanged { path, before, after, source }` (fed to `ReviewStore`), `AgentSessionId(String)`, `Ended { reason: Option<String> }`.

`TrafficLog`: ring of 2,000 redacted lines per process (R16).

### Saved session (R7)

`SavedSession { version: u32, info: SessionInfo (a live chat session's state stored as Idle with `connected: false`, a live terminal session's as Done, an ended one's as it ended: Done or Failed; FR-005a), entries: Vec<Entry> }`, serialised with `serde_json`. Pending permission entries are saved as `Cancelled`. No environment, no stderr.

### Worktree naming (R11)

`suggest_branch(prefix: &str, task: &str, taken: &dyn Fn(&str) -> bool) -> String`; `worktree_dir(location: &Path, folder_name: &str, branch: &str) -> PathBuf`.

## `coris_git`

| Addition | Shape |
|---|---|
| `DiffSide::Proposed` | an agent's edit, proposed or under review (R10) |
| `diff_texts(path, old: Option<&str>, new: Option<&str>) -> FileDiff` (None = absent file) | free function, `git2::Patch::from_buffers` |
| `WorktreeInfo { path, branch: Option<String>, head: CommitId, locked: bool }` | `worktrees()` |
| `GitRepository::add_worktree(path, branch, base)`, `remove_worktree(path)`, `worktrees()`, `default_branch()` | R11 |

## `coris_settings`

```toml
[sessions]                       # every layer
default_agent = "claude-code"
run_in = "worktree"              # or "folder"
worktree_location = "~/.coris/worktrees"
branch_prefix = "agent/"

[agents.gemini]                  # user layer only (R12)
name = "Gemini CLI"
acp = { program = "gemini", args = ["--experimental-acp"] }
cli = { program = "gemini" }
env = { }
```

`Settings.sessions: SessionSettings` (merged over every layer by `SettingsStore::resolve`). `SettingsStore::agents() -> BTreeMap<String, AgentSettings>` reads `[agents]` from the user layer only; `resolve` strips `[agents]` from the workspace and project layers before merging, and a `LayerError` ("agents can only be defined in the user settings") is reported for such a layer, which `errors()` already surfaces.

## `coris_workspace`

Table `agent_session (workspace_key TEXT, id TEXT, position INTEGER, json TEXT, PRIMARY KEY (workspace_key, id))`; schema version 2 (migration adds the table). `StateStore::{save_session(key, id, position, json), delete_session(key, id), load_sessions(key) -> Vec<(id, json)>}`. The JSON is opaque to this crate.

## `coris_terminal`

`login_environment() -> &'static [(OsString, OsString)]` (R13): PATH and locale from the login shell plus the user bin directories that exist, cached for the process.

## `coris_ui` (view state, not persisted except through the above)

| Type | Holds |
|---|---|
| `AgentSessions` (Entity) | the list of `SessionView`s in sidebar order, the selected id, the registry, counts for the title bar |
| `AgentProcesses` | one `AgentProcess` handle per agent id, started on first use, stopped when idle (R9) |
| `SessionView` (Entity per session) | `SessionInfo`, `Conversation`, `ReviewStore`, composer draft `InputState`, list scroll state, expanded thoughts/outputs, modes and config |
| `NewSessionDialog` | the dialog's choices, validation message, busy flag |

## Cache clock (User Story 10)

`CacheClock`: `Warm { left_ms }` \| `Expired`, with `is_ending()` (five minutes or less), `label()` and `tooltip()`.
`cache_clock(window_minutes, last_turn_ended_at, now) -> Option<CacheClock>`: none without a window or a finished turn.
`session_cache_clock(&SessionInfo, now) -> Option<CacheClock>`: also none during a turn, for a terminal session and for a read-only copy. Pure; the UI passes the time and redraws with the idle check, once a minute.
