# Data model: Checkpoints, restore and fork (064)

## Checkpoint (`coris_git::checkpoint`)

Stored in the session's repository, never in Coris's database (research R3).

| Item | Form |
|---|---|
| Ref | `refs/coris/checkpoints/<Coris session id>`, at the newest checkpoint of the session |
| Commit | tree: the working copy (tracked and untracked, not ignored); parents: the previous checkpoint, then HEAD (each when it exists); author and committer `Coris <checkpoint@coris.invalid>` |
| Message | `coris checkpoint`, a blank line, `Session: <id>`, `Head: <oid>` or `Head: none` |

```rust
pub struct Checkpoint { pub id: String /* commit oid */, pub head: Option<String> }

pub fn available(workdir: &Path) -> bool;                 // a repository with a work tree
pub fn work_root(workdir: &Path) -> Option<PathBuf>;     // paths in FileChange are relative to it
pub fn current_branch(workdir: &Path) -> Option<String>;
pub fn save(workdir: &Path, session: &str) -> Result<Checkpoint, GitError>; // previous = the ref's tip
pub fn find(workdir: &Path, id: &str) -> Option<Checkpoint>;
pub fn changes(workdir: &Path, from: &str, to: &str) -> Result<Vec<FileChange>, GitError>;
pub fn restore(workdir: &Path, from: &str, to: &str, only: Option<&[PathBuf]>) -> Result<(), GitError>;
pub fn restore_onto_head(workdir: &Path, to: &str) -> Result<(), GitError>; // fork: HEAD tree → checkpoint
pub fn remove(workdir: &Path, session: &str) -> Result<(), GitError>;
```

`FileChange { path, kind: Added | Modified | Deleted, added: usize, removed: usize }`: what the
restore dialog lists, from `from` (now) to `to` (the checkpoint).

Rules: `save` with the same tree and HEAD as the ref's tip returns the tip (US1.7). Nothing
writes HEAD, the index, a branch or the stash (FR-002). No hook, filter or config command runs.

## `Entry::User` (`coris_agent::conversation`), new fields

| Field | Type | Saved | Meaning |
|---|---|---|---|
| `checkpoint` | `Option<CheckpointRef>` | yes | `{ id, at }`: the checkpoint saved before this message, and when (Unix ms) |
| `rewind_cursor` | `Option<String>` | no | the cursor just before this message that the agent can rewind to (R1); set like `fork_cursor` |

`fork_cursor` is unchanged. `Update::Cursor` gains `rewind: Option<bool>` beside `fork`.

## `Entry::Restore(Box<Restore>)` (new)

A restore: the divider "Restored to <time> · Undo", and the Earlier attempt when it cut the
conversation. A restore of the code alone has no dropped entries.

| Field | Type | Meaning |
|---|---|---|
| `dropped` | `Vec<Entry>` | the dropped entries, read-only (empty: code only) |
| `at` | `u64` | when the restore happened |
| `to` | `Option<CheckpointRef>` | the checkpoint restored to (the divider's time) |
| `code` | `Option<String>` | the checkpoint of the code as it was just before the cut, for Undo and Fork it |
| `agent_session` | `Option<String>` | the agent session forked at the end just before the cut (R6); `None` when the agent cannot fork |
| `code_restored` | `bool` | the code was restored with the cut (Undo restores it back) |
| `undo` | `bool` | Undo still offered: cleared by the next `UserPrompt` |

Unfolded rows use `SessionView.expanded`, as other entries do.

Derived: messages = user and agent message entries in `entries`; lines = the added lines of the
`TurnSummary` entries' turns in the review store.

## `SessionInfo` (`coris_agent`), new fields

| Field | Type | Meaning |
|---|---|---|
| `parent` | `Option<SessionId>` | the session it was forked from; Sessions lists it under it (US4.6) |

Whether a session saves checkpoints (R10) is not kept in `SessionInfo`: the UI decides it with
each policy it sends (`AgentProcess::set_checkpoints`). Edit is offered per message, by its
`rewind_cursor`, so `AgentCaps` gains nothing.

## `OutgoingMessage` (`coris_agent::compose`), new field

| Field | Type | Meaning |
|---|---|---|
| `context` | `Option<SessionContext>` | `{ title, text }`: Coris's summary sent before the text (R8) |

## Driver commands and events (`coris_agent::driver`)

| Command | Effect |
|---|---|
| `SetCheckpoints { session, on }` | begin_turn saves a checkpoint first (R2) |
| `Cut { session, ix, restore }` | fork aside when the agent can (its id goes to `restore.agent_session`), then `session/rewind` at entry `ix`'s rewind cursor; on success replace entries `ix..` by an `Entry::Restore`; emit `Cut(Result)` |
| `MarkRestored { session, restore }` | a restore of the code alone: append its divider |
| `Uncut { session, ix }` | put the restore's entries back and re-attach the session to its `agent_session` (load, replay unseen) |
| `Fork { .., source_acp }` | `fork_agent_session`: fork a kept agent session (Fork it) |

| Event | Meaning |
|---|---|
| `SessionEvent::CheckpointFailed(String)` | no checkpoint for this message (notice, US1.6); a saved one arrives as `Update::Checkpoint` in the conversation |
| `SessionEvent::Cut(Result<(), String>)` | the cut is done or refused |

## UI state (`coris_ui`)

| Where | Field | Meaning |
|---|---|---|
| `SessionView` | `editing: Option<InlineEdit>` | the message being edited in place: index, its textarea, "Also restore the code" tick |
| `SessionView` | `after_cut`, `cut_waiting` | what follows a cut (restore the code, then send or draft), and a cut waiting for a stopped turn to end |
| `SessionView` | `fork_context: Option<SessionContext>` | a fork's summary, sent with its first message |
| Restore dialog | ticks: conversation, code, hand-edited files | main button label follows the ticks (US3.3) |
| Fork dialog | name, agent, branch, bring-the-conversation tick | Fork session disabled while the branch is taken or empty |
