# Data Model: Session saving that never gets in the way (070)

## Tables (`state.sqlite3`, schema version 12 → 13)

If another feature takes version 13 first, this one takes the next number.

```sql
-- Version 13: agent sessions in parts (070). `agent_session` keeps those
-- not changed since an earlier Coris saved them.
CREATE TABLE IF NOT EXISTS session_head (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  position      INTEGER NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id)
);
CREATE TABLE IF NOT EXISTS session_entry (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  ix            INTEGER NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, ix)
);
CREATE TABLE IF NOT EXISTS session_file (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  turn          INTEGER NOT NULL,
  path          TEXT NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, turn, path)
);
```

Rules:

- A session is in one form: a row in `agent_session` (old) or in `session_head` (new). The
  transaction that writes its first head deletes its old row.
- Entry and file rows without a head mean nothing: no reader looks at them.
- `delete_session`, `copy_workspace` and `forget_workspace` cover all four tables.

## Head (`session_head.json`, `coris_agent::saved`)

| Field | Type | Meaning |
|---|---|---|
| `version` | `u32` | 3. A higher one is refused as `AgentError::SavedVersion`. |
| `info` | `SessionInfo` | As `from_live` saves it: Idle or Done, queue paused. |
| `comments` | `Comments` | Line comments (`030`). |
| `entries` | `usize` | The rows in `session_entry`: exactly `0..entries`. |
| `turns` | `Vec<u32>` | The review's turns in order, including one with no file left. |

`session_entry.json` is one `Entry` and `session_file.json` one `FileChange`, both in today's JSON.
Nothing is saved that the old form did not hold (FR-010).

**Loading** checks that rows `0..entries` are all there and that every file's turn is in `turns`.
If not, the session is reported as unreadable, as today, and its rows are left alone.

## SaveState (`coris_agent::saved`, one per `SessionView`, in memory)

| Field | Meaning |
|---|---|
| `form` | `New` (never saved), `Old` (loaded from `agent_session`), `Parts { entries }` (with rows for this many entries). The next save is whole unless `Parts`. |
| `taking` | Parts copied so far for the save being built. |
| `writing` | Marks of the save under way, put back when it fails. |

```text
            collect: More ⟲
 idle ───────────────────────► taking ──Ready──► writing ──ok──► idle (form = Parts)
  ▲                                                 │
  └──────────── failed: marks back ─────────────────┘
                SessionMissing: marks back, form = New
```

While `writing` is set, `collect` returns `Busy`: one save per session at a time. Otherwise a
later save could succeed after an earlier one failed, and its head would count rows that are not
there.

## Marks (private, never saved, ignored by `==`)

| Where | What | Set by |
|---|---|---|
| `Conversation.unsaved` | `BTreeSet<usize>` | `mirror`: `Appended`, `Changed` add the index; `Truncated(i)` drops those from `i` on. `clear` empties it. |
| `ReviewStore.unsaved` | `BTreeSet<(u32, PathBuf)>` | `record`, `keep`, `reject`, `undo` |

A cut needs no mark of its own: every save deletes entry rows at or past the head's `entries`. A
marked file no longer in the review is written as a deletion. The driver's copy of a conversation
uses `apply`, never `mirror`, and so collects no marks.
