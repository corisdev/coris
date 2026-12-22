# Data model: Supervise the agent's work (030)

All types below are in `coris_agent` (constitution I) unless marked `coris_ui`. Saved means part
of the session's JSON in the state database (`SavedSession`, `027`). Every new saved field is
`#[serde(default)]`, so `SavedSession::VERSION` stays 2.

## ToolCall (changed, `conversation.rs`)

| Field | Type | Notes |
|---|---|---|
| `line` | `Option<u32>` | New. 1-based line of the first ACP location; `None` when absent. Saved with the transcript. |

`ToolCallFields` gains the same field. `acp.rs` fills it (R1).

## SessionInfo (changed, `lib.rs`)

| Field | Type | Notes |
|---|---|---|
| `follow` | `bool` | New. Following on or off. `false` for a new session, saved (FR-001). |

## FollowTarget (new, `follow.rs`)

| Field | Type | Notes |
|---|---|---|
| `path` | `PathBuf` | Absolute, inside the session's working directory. |
| `line` | `u32` | 1-based. `ToolCall::line`, else the first changed line of the diff, else 1. |
| `verb` | `&'static str` | `ToolKind::verb_ing()`, e.g. "Editing". |

`follow::target(call: &ToolCall, workdir: &Path) -> Option<FollowTarget>`:
- `Some` for kinds Read, Edit, Create and Delete with a location under `workdir`, when the call
  starts.
- `None` otherwise: Run, Search and the like; no location; or a location outside the directory.

## Follow (new, `follow.rs`; in memory, one per session)

| Field | Type | Notes |
|---|---|---|
| `paused` | `bool` | Set by the user's scroll, click or typing in the followed editor. |
| `latest` | `Option<FollowTarget>` | The agent's last reported place. |
| `shown` | `Option<FollowTarget>` | What the editor shows now. |
| `last_move` | `Option<Instant>` | When the editor last moved. |

Operations:

| Call | Effect |
|---|---|
| `report(target)` | Sets `latest`. |
| `due(now) -> Option<FollowTarget>` | Returns `latest` when it differs from `shown`, the state is not paused, and `now - last_move ≥ 250 ms`; then sets `shown` and `last_move`. Otherwise `None`. |
| `pause()` | Sets `paused`. |
| `resume() -> Option<FollowTarget>` | Clears `paused` and returns `latest` at once. |
| `end_turn()` | Clears `paused`, `latest` and `shown`; the bar and the mark go. The saved on/off flag is untouched (US1.8). |

The UI calls `due` on each tool call and from a 250 ms timer while a target is pending, so the
editor ends on the latest place (edge case).

| State | Bar shows |
|---|---|
| on, turn running, not paused, `shown` set | "Following <agent> · <verb> · <file>:<line> · Stop" |
| on, paused | "Paused, click to resume" |
| off, or no turn | nothing |

## HunkState and ReviewStore (changed, `review.rs`)

`HunkState` is unchanged: `Pending` | `Kept` | `Rejected`. "Undecided" in the spec is `Pending`.

| State | Event | Next state | Disk |
|---|---|---|---|
| Pending | keep | Kept | untouched |
| Pending | reject | Rejected | hunk reversed, or `NoLongerApplies` and state unchanged |
| Kept | undo | Pending | untouched |
| Rejected | undo | Pending | hunk re-applied, or `NoLongerApplies` and state unchanged |

New operations:

| Call | Returns |
|---|---|
| `changes() -> Vec<ReviewChange>` | Every hunk of the session, sorted by path, then new-side line, then turn. |
| `undo(turn, path, hunk, current) -> Result<Option<Option<String>>, NoLongerApplies>` | `Ok(None)`: nothing to write (undo of a keep). `Ok(Some(text))`: write `text` (`None` deletes the file). See R8. |
| `undecided() -> ChangeTally` | Files and +/− lines of `Pending` hunks only (FR-013). |
| `next_undecided(from: Option<ChangeRef>, forward: bool) -> Option<ChangeRef>` | The next or previous `Pending` change in `changes()` order (R11). |

`close_turn` is no longer called when a turn starts (R9); Clear Conversation still calls it.

`record` (changed): on a second write of a file in the same turn, a hunk with the same removed
and added lines as an old hunk keeps the old hunk's state, matched in order; other hunks start
`Pending` (R18).

## ReviewChange (new, `review.rs`)

| Field | Type | Notes |
|---|---|---|
| `at` | `ChangeRef { turn: u32, path: PathBuf, hunk: usize }` | Identifies the change for keep, reject and undo. |
| `hunk` | `coris_git::Hunk` | Its lines; the header reads `@@ <new_start>,<new_count>`. |
| `state` | `HunkState` | |
| `source` | `ChangeSource` | |

## Comment (new, `comments.rs`; saved)

| Field | Type | Notes |
|---|---|---|
| `id` | `u32` | Unique within the session. |
| `path` | `PathBuf` | Relative to the session's working directory. |
| `side` | `CommentSide` | `New` (added or context line) or `Old` (removed line). |
| `lines` | `RangeInclusive<u32>` | 1-based, on `side`. `a == b` for a single line. |
| `quote` | `String` | The text of those lines when written; never refreshed (edge case). |
| `text` | `String` | Non-empty, trimmed. |
| `state` | `CommentState` | `Draft` → `Sent`. |

Rules:
- Comment with empty text is refused.
- Edit and delete apply to drafts only.
- A sent comment is shown only while the current text of `lines` on `side` equals `quote` (FR-008).

## Comments (new, `comments.rs`; one per session, saved in `SavedSession.comments`)

| Call | Effect |
|---|---|
| `add(path, side, lines, quote, text) -> u32` | Adds a draft. |
| `edit(id, text)` / `delete(id)` | Change or remove a draft. |
| `discard()` | Removes every draft; sent comments stay. |
| `drafts() -> (count, files)` | For "<n> comments in <m> files". |
| `message() -> String` | The text to send (contract `comment-message.md`). |
| `mark_sent()` | Every draft becomes `Sent`. |
| `shown(path, side_text) -> Vec<&Comment>` | Drafts and still-matching sent comments of one file. `side_text` gives the current text of each side. |

## Owner of a diff (new free function, `lib.rs`)

`owner_of(root: &Path, sessions: &[&SessionInfo]) -> Option<SessionId>`: the single chat session
whose `workdir.dir()` equals `root` after canonicalizing both. Returns `None` for zero matches,
several matches, or a terminal session (R13).

## coris_ui state

| Where | Field | Notes |
|---|---|---|
| `editor.rs` document | `preview: bool` | At most one per window; cleared on the user's first edit (R4). |
| `diff_view.rs` | `DiffKey::Review { root, session }` | One tab per session (R7). |
| `diff_view.rs` `DiffTab` | `comment: Option<CommentField>`, `drag: Option<(side, line, line)>` | The open comment field and a range drag in progress; not saved. |
| `agent_sessions.rs` `SessionView` | `follow: Follow`, `comments: Comments` | `review_outcome` is removed (R10). |
