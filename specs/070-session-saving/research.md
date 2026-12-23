# Research: Session saving that never gets in the way (070)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

## R0. What happens today

- `Shell::schedule_save` waits 800 ms, then `flush_sessions` runs on the interface's thread:
  `AgentSessions::take_dirty` clones each marked session, turns all of it into one JSON text, and
  `StateStore::save_session` replaces its row in `agent_session`.
- A session is marked at about 40 places in `agent_sessions.rs`. `SessionEvent::Conversation`,
  `FileChanged`, `Usage`, `Modes` and `Config` do not mark it, so nothing is saved during a turn.
- A failed save loses its mark: it is tried again only after another change or at quit.
- `stop_agents` (quit, close, another workspace) marks every session, changed or not.
- `restore_sessions` parses every session twice, once only for the agent's name.
- `state.sqlite3` uses SQLite's default rollback journal: while one connection commits, another
  can neither read nor write.

**Checked with SQLite 3.54.1 through Python, on the development Mac, file on disk.** These numbers
choose the design. They do not replace measuring the app, which is the first task.

| What | Time |
|---|---|
| Today's write: one 9.7 MB row, rollback journal | 21 ms median |
| 9.7 MB as 2,425 rows in one transaction, WAL | 19 ms median, 23 ms at most |
| The same in batches of 240 KB, one transaction each | 0.2 ms median, 9.8 ms at most (a checkpoint) |
| Two rows, 8 KB | 0.03 ms median, 1.1 ms at most |
| Deleting the old 9.7 MB row | 1.5 ms |
| `kill -9` in the middle of writes | `integrity_check` ok, no partial transaction |
| Opening a WAL database read-only with no `-shm` file, then writing | reads work, the write is refused |

## R1. The stored form: a head, one row per entry, one row per reviewed file

**Decision.** Three new tables, schema version 13 ([data-model.md](./data-model.md)):
`session_head` (the fields, comments, the number of entries and the order of turns),
`session_entry` (one row per transcript entry) and `session_file` (one row per file of a turn in
the review). `agent_session` stays for sessions in the old form.

**Why.** The transcript and the review texts are what grows. Both are already lists whose items
change one at a time. The head is small, so every save writes it whole; a rename costs the head
only (SC-002). A separate head table lets the store know a session's form without reading its
JSON, which stays opaque to `coris_workspace`.

**Alternatives.** An append-only log of changes: cheap to write, but needs replay and compaction,
and Clear and rewind are awkward. JSON patches inside one row: SQLite still rewrites the row. A
`parts` column on `agent_session`: needs the first `ALTER TABLE` of this schema and a check that
it was done. One file per session: `027` FR-008a and FR-010 want the state database.

**Limit.** An entry is the smallest unit. A message that is still growing is written again whole
at each save; an Earlier attempt (`064`) is one entry holding all it dropped, written when the
restore happens and once more when its Undo goes away. Splitting entries is not worth it before
the measurement says so.

## R2. What changed: marks set where the data changes, in the core

**Decision.** `Conversation::mirror` marks the entry it appends or replaces and forgets marks past
a cut. `ReviewStore` marks the (turn, file) in `record`, `keep`, `reject` and `undo`, the four
methods the others go through. Both sets are private and never saved. A `SaveState` per session
(`coris_agent::saved`) takes them and builds the save. `AgentSessions.dirty` remains, only as the
list of sessions worth asking.

**Why.** FR-011: the core decides. The window's copy of a conversation is changed only through
`mirror` and by Clear, so marks there cannot be forgotten by a caller. Clear gets
`Conversation::clear`, replacing the assignment of a new value, which would lose the marks.

**Alternatives.** Comparing hashes of all entries: reads the whole session on the interface's
thread at each save. Marks at each call site, as today: the reason mid-turn changes are missed.

## R3. The saved form of an entry depends on that entry alone

**Decision.** What `SavedSession::from_live` does to the whole conversation (pending requests and
running tools become cancelled, a `Sending` message becomes "Coris was closed") moves to one
function on one entry, used by both the whole and the partial save.

**Why.** Mid-turn saves then need no extra state: a running tool is stored as cancelled, and when
it ends its entry changes and is stored again. A crash therefore reads as `027` decided, with
nothing to repair at start.

## R4. The interface's thread only copies, for at most 1 ms at a time

**Decision.** `SaveState::collect(…, budget)` copies marked parts until 1 ms has passed and
returns `More`, `Ready` or `Nothing`. After `More` the window gives the thread back and calls
again. Parts changed in between are marked again and taken again, so the last step holds every
part as it is at that moment. Turning the copy into JSON and writing it happen on the background
executor. One session is collected per step.

**Why.** Copying a whole 10 MB session (the first save after the update, a "(before clear)" copy)
may take longer than SC-001 allows. Taking changed parts again keeps FR-005: everything belongs
to the moment of the last step. It ends, because each step takes at least one part and a running
turn changes only the last few.

**Alternatives.** `Arc<Entry>` everywhere: cheap copies, but changes every reader of `entries()`.
A second full copy on a background thread: doubles memory for every session.

## R5. A second connection per window, used off the interface's thread

**Decision.** `coris_workspace::session_writer::SessionWriter`: a queue of jobs and a lazily opened
connection behind a mutex. `run()` writes the queued jobs in order. The background executor calls
it for normal saves; `flush` calls the same `run()` on the interface's thread, which waits for a
write under way and then does the rest itself. A window has one save under way at most.

**Why.** The queue gives FR-006 its order without depending on the scheduler. `flush` cannot
deadlock on a task that has not started, also under GPUI's test executor. `LocalHistory` already
sets the pattern of a mutex and the background executor (`034`). A connection per window means a
window never waits for another's queue; SQLite serialises them, with the 5 s busy timeout
`rusqlite` sets.

**In-memory store** (tests, and a database that cannot be opened): two connections must see one
database, so `StateStore::in_memory` opens `file:/coris-<n>?vfs=memdb`, SQLite's shared in-memory
file system. Checked: a second connection sees the first one's rows, another name does not.

**Alternatives.** A thread per window: one more thing to stop. The whole `StateStore` behind a
mutex: layout saves and reads would wait for session writes, which FR-001 forbids.

## R6. WAL, so nothing else waits for a session's save

**Decision.** `StateStore::open` sets `journal_mode=WAL`. Its own connection keeps
`synchronous=FULL` and sets `wal_autocheckpoint=0`, and it empties the log at start with
`wal_checkpoint(TRUNCATE)`. The writer uses `synchronous=NORMAL`, automatic checkpoints and
`BEGIN IMMEDIATE`.

**Why.** Readers no longer wait. Writers wait only for each other's transaction, short because of
R7. Checkpoints run off the interface's thread. Keeping `FULL` on the first connection means a
removed trust is not back after a power cut. `NORMAL` keeps the database sound and may lose the
newest session saves in a power cut, as the spec's Assumptions accept; a killed process loses
nothing committed.

**Where WAL is not available** (some network file systems) SQLite keeps the old journal: saves are
still correct, but another write or read may wait. An older Coris opens the newer database
read-only, which works with WAL (R0).

**To keep in mind.** In WAL a transaction that reads first and writes later can fail at once if
another connection wrote in between. The three existing explicit transactions in `state.rs` start
with a write; new ones must too.

## R7. Old sessions: converted when they next change, in batches

**Decision.** Nothing is converted at start. An old session loads through today's `from_json`. Its
first save is a *whole* save: entries and files are written in transactions of about 1 MB, and a
last transaction writes the head and deletes the old row.

**Why.** The window opens as fast as before (US4.2). While a session has no head, its loose rows
are read by nobody, so a crash part-way leaves the old session intact (FR-009) and the next whole
save starts by deleting them. Short transactions keep other writes from waiting. The same path
serves new sessions, forks and "(before clear)" copies.

**Quit** marks every session except those still in the old form with no change; otherwise the first
quit after an update would convert everything while the user waits (SC-006). The head is compared
with the stored one before writing, so an unchanged session writes nothing (US2.5).

**Alternatives.** Converting all at first start: slow, and a risk for data nobody touched.

## R8. When

**Decision.** One second after the first change, then again at least one second after the previous
save finished, during a turn and outside it. Conversation, file, usage, mode and option events now
mark their session.

**Why.** It meets FR-003 (at most 5 s late, at most once a second) and FR-004 (2 s) with one
constant. A silent agent changes nothing, so nothing is written.

## R9. Failures

**Decision.** `SaveState` keeps the marks of the save under way and puts them back when it fails.
The session is not put on the `dirty` list again, so the next try comes with its next change or at
quit. The window remembers that a failure was shown; a save that works clears that. A failed
deletion stays in `removed` and is tried again with the next save.

If the store finds no head for a partial save, it refuses with `SessionMissing` and the next save
is whole. This also repairs a copy to a new workspace name that failed.

A path that is not UTF-8 now fails that save with a message; today it panics.

## R10. A turn cut by a crash can be reviewed

**Decision.** Loading the new form adds the missing `TurnSummary` when the newest turn in the
review has none.

**Why.** The card with Review, Keep all and Reject all is drawn at that entry, which the driver
adds only when a turn ends (US2.3). It also fixes the next turn's number: `SessionView::new` takes
the highest `TurnSummary`, so without it the next turn would reuse the number and its changes
would merge into those of the interrupted one. This can happen today after quitting mid-turn.
Sessions in the old form are left as they are (US4.1).
