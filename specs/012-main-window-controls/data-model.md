# Data model: Main window controls (012)

No new SQLite table and no change to saved sessions' format beyond an optional settings key.
Runtime-only fields are marked *(runtime)*.

## Agent CLI command (`coris_agent`, extends `Command`)

| Field | Type | Rule |
|---|---|---|
| `program`, `args` | existing | unchanged |
| `resume` | `Option<Vec<String>>` | Arguments that open an existing conversation. Exactly one item must contain `{session}`; otherwise the entry has no resume, and a warning is logged once. |

- Built in: Claude Code `["--resume", "{session}"]`; Codex `["resume", "{session}"]`, subject to R1.
- `AgentDefinition::resume_command(&self, agent_session_id: &str) -> Option<Command>` returns
  `program`, then `args`, then `resume` with `{session}` replaced. It returns `None` when there is no
  CLI, no `resume`, or an empty id.
- Settings: `[agents.<id>.cli] resume = ["…", "{session}"]` (user layer only, like the rest of
  `[agents]`).

## CLI launch (`coris_agent`, pure)

`cli_launch(info: &SessionInfo, def: &AgentDefinition, dir_exists: bool) -> CliLaunch`. Views
render the result and never decide it (constitution I).

| `CliLaunch` | When | Bar message |
|---|---|---|
| `Unchanged` | RUN AS Terminal session (`027` US6) | none |
| `Gone` | `!dir_exists` | "The session's folder is gone" |
| `Wait` | a turn is running | "Waiting for the chat's turn to end" |
| `Resume(Command)` | CLI with `resume` and an `agent_session_id` | legend "Same session as Chat, shown as the raw CLI" |
| `Fresh(Command)` | CLI but no `agent_session_id` | "New conversation, not the chat's" |
| `Shell(reason)` | no CLI, or no `resume` | "<agent>'s CLI cannot open this session" |

Only `Resume` hands the session off (`in_terminal`).

## Session hand-off state

- **`SessionInfo.in_terminal: bool`** *(runtime, `#[serde(skip)]`)*. It is true from the moment
  the CLI is started until its process exits.
  - While it is true, `send_message`, the queue, steering, Clear, Edit and fork refuse with
    "Continuing in Terminal".
  - The composer shows the reason and a "Show Terminal" button.
- **Hand-off states**: Idle or Done (any state with no running turn) → *HandingOff* (the adapter
  session is closed) → *InTerminal* (the CLI is running) → *Reloading* (`session/load` with the
  replay shown) → Idle.
  - Running → the hand-off waits for the turn to end, then continues.
  - NeedsApproval → the same: the turn is still open.
- **Driver reload** (`AgentProcess::reload(session, workdir, agent_session_id, turn, users)`,
  named `OpenMode::ReloadFromAgent` in the plan). It runs `open` with `tail_after: Some(users)`:
  - The `session/load` replay is gathered unseen.
  - When the load ends, only the entries after the first `users` user messages are emitted.
  - With fewer user messages, nothing is emitted and `ContextLost` is shown.
  - A failed load takes the existing `ContextLost` path (R3).

## Terminal tab (`coris_ui::terminals`, extends `TerminalTab`)

| Field | Type | Rule |
|---|---|---|
| `session` | `Option<SessionId>` | existing |
| `bound` | `bool` | true for a chat session's CLI started by this feature; false for RUN AS Terminal sessions and shells |

- At most one bound tab per session.
- A bound tab is listed first among the tabs of its session.
- When its process exits, the session is released (`in_terminal = false`) and reloaded.

## Agent-added lines (`coris_agent::review`)

`ReviewStore::agent_lines(&self, path: &Path, current: &str) -> Vec<Range<usize>>` is a pure
function with no stored state. It returns zero-based row ranges in `current`, in order and not
overlapping.

- **Input**: the file's `FileChange`s across turns (`before`, `after`, the hunk states).
- **Rules**:
  - A row is marked when the agent's hunk that produced it is not `Rejected`, and the row is
    unchanged from the last `after` to `current`.
  - Deleted files (`after = None`) have no rows.
  - A turn that created the file (`before = None`) marks every row of its `after`.
- **Keys**: the path is matched like `Shell::agent_hunks` (as given, then canonical).

## File tab status (`coris_ui`, extends `TabInfo`)

| Field | Type | Rule |
|---|---|---|
| `change` | `Option<coris_git::ChangeKind>` | From `GitPanel::change_of(abs_path)`. `None` outside a repository or when the file is unchanged. |

- `coris_git::RepoStatus::kind_of(&self, rel: &Path) -> Option<ChangeKind>` gives the lookup, with
  tests for renamed, untracked and conflicted files.

## Composer agent menu

- **`ComposerMenu::Agent`**: a new variant. Its rows come from `new_session::agent_cards` (`id`,
  `name`, `found`, `chat`, `terminal`). The sub-label reads "chat + terminal", "chat" or "terminal".
- **Moving a draft**: the text, its skill tokens and the attachments move from the session's
  `SessionView` into the New session draft (`NewSession::take_draft`), after any text already
  typed there; the old composer is cleared. The draft has no mentions, so a mention moves as its
  "@label" text and `token_kinds` are dropped.
