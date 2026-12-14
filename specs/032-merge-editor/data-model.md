# Data model: Merge editor

## Core: `coris_git`

**`MergeFile`** (read by `Repository::merge_file`, R2):

| Field | Type | Notes |
|---|---|---|
| `path` | `PathBuf` | relative to the repository root |
| `base`, `current`, `incoming` | `String` | stages 1, 2, 3; `base` empty for add/add |
| `working` | `String` | the working file as on disk |
| `current_name`, `incoming_name` | `String` | branch, or "Stash", or the commit's short id |
| `current_id`, `incoming_id` | `Option<CommitId>` | shown short in the pane headers |
| `operation` | `MergeOperation` | `Merge`, `Rebase { onto }`, `CherryPick`, `Revert`, `StashApply` |

`MergeOperation::describe(current, incoming)` gives the path bar's right side: "Merging main into
agent/refund", "Rebasing a1f3c9e onto main", "Applying stash".

`GitError::Unmergeable(ConflictKind)`: `DeletedOnOneSide`, `Binary`, `NotUtf8`, each with a sentence
for the notice (Edge Cases).

**`Chunk`** (from `merge::chunks(base, current, incoming)`, R1): line ranges in each version.

| Variant | Meaning |
|---|---|
| `Same { base }` | unchanged on both sides |
| `Clean { base, current, incoming, from: Side }` | changed on one side, or alike on both (`from` names which text is taken; `Both` when alike) |
| `Conflict { base, current, incoming }` | both sides changed it differently |

**`Decision`**: `None`, `Incoming`, `Current`, `IncomingThenCurrent`, `CurrentThenIncoming`,
`Ignored`, `ManuallyEdited`. `Decision::label()` gives the Result label ("No Changes Accepted",
"Incoming Accepted", "Current Accepted", "Incoming and Current Accepted", "Current and Incoming
Accepted", "Ignored · base kept", "Manually Edited"); `handled()` is `!= None`.

**`Conflict`** (one per `Chunk::Conflict`):

| Field | Type | Notes |
|---|---|---|
| `base`, `current`, `incoming` | `Range<usize>` | lines in each version |
| `adds_only` | `bool` | the base range is empty: Accept Combination is possible (FR-004) |
| `decision` | `Decision` | |
| `result` | `Range<usize>` | byte range of its text in the Result |

**`MergeDoc`** (R3–R5): the three texts, the chunks, the conflicts, the Result text, the undo and
redo stacks, the Current line ending.

| Method | Effect |
|---|---|
| `open(&MergeFile)` | Result from the working file (R5) |
| `accept(ix, Side)` | US1 scenarios 6 and 7 |
| `remove(ix, Side)` | US1 scenario 8 |
| `ignore(ix)`, `reset(ix)`, `reset_all()` | scenarios 9, 10, 11 |
| `accept_all(Side)` | US4 scenario 1 |
| `edit(range, text)` | a typed edit (R3) |
| `set_text(ix, text)` | an agent's proposal: `ManuallyEdited` |
| `undo()`, `redo()` | R4 |
| `remaining()` | conflicts with no decision |
| `file_text()` | Save: markers for unhandled conflicts, Current's line endings (R7) |
| `complete_text()` | Complete Merge: base text for unhandled conflicts |
| `agent_prompt()`, `apply_agent_reply(&str) -> usize` | R10; returns how many were left unanswered |

## UI: `coris_ui::merge_view`

**`MergeTab`**: `id: MergeId`, `root`, `file: MergeFile`, `doc: MergeDoc`, one `EditorState` per pane,
`focused: usize` (the focused conflict), `saved: bool` (dot), `stale: bool` (no longer in conflict),
`layout: Layout` (`Mixed`, `Column`), `base: BasePane` (`Hidden`, `Top`, `Center`), `collapse: bool`,
`non_conflicting: bool`, `blame: bool`, `sizes: [f32; 2]` (pane borders), `agent: AgentAsk`
(`Idle`, `Asking`). View state is not saved across restarts.

**`Merges`**: the open tabs, `open(root, path) -> MergeId` (one per file), `close(id)`.

## State transitions of a conflict

```text
None ──Accept X──▶ X ──Accept Y (adds only)──▶ X then Y ──Remove Y──▶ X ──Remove X──▶ None
None ──Accept X──▶ X ──Accept Y (not adds only)──▶ Y
any ──Ignore──▶ Ignored ──Reset to base──▶ None
any ──typing inside, agent proposal──▶ ManuallyEdited ──Reset to base──▶ None
```
