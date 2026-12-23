# Contract: saving sessions between the crates (070)

`coris_agent` and `coris_workspace` do not depend on each other. `coris_ui` carries rows from one
to the other and decides nothing. Names may change while implementing; the guarantees may not.

## `coris_agent::saved`

```rust
pub enum Collected { Busy, More, Ready(Box<SessionSave>) }

impl SaveState {                  // the default: a session never saved
    pub fn old() -> Self;         // loaded with `from_json`
    pub fn collect(&mut self, info: &SessionInfo, conversation: &mut Conversation,
                   review: &mut ReviewStore, comments: &Comments, budget: Duration) -> Collected;
    pub fn saved(&mut self);
    /// `missing`: the store has no such session, so the next save is whole.
    /// The marks go back to where they came from.
    pub fn failed(&mut self, missing: bool, conversation: &mut Conversation,
                  review: &mut ReviewStore);
}

impl SessionSave {
    /// JSON; called off the interface's thread.
    pub fn into_rows(self) -> Result<SavedRows, AgentError>;
}

impl SavedSession {
    pub fn from_rows(rows: SavedRows) -> Result<(Self, SaveState), AgentError>; // new form
    pub fn from_json(json: &str) -> Result<Self, AgentError>; // old form, unchanged
}
```

- `collect` takes at least one part per call, whatever the budget. It is `Busy` while a save of the
  session is under way.
- A `Ready` save holds every part as it is at that call.
- For any series of changes and saves, `from_rows` of what is stored equals `from_rows` of the
  same session saved whole.

## `coris_workspace::session_writer`

```rust
pub struct SessionRows {
    pub whole: bool,
    pub head: String,
    pub len: usize,                               // entry rows at or past it are deleted
    pub entries: Vec<(usize, String)>,
    pub files: Vec<(u32, String, Option<String>)>, // turn, path; None deletes
}

pub enum Job {
    Save { key: WorkspaceKey, id: String, position: i64,
           rows: Box<dyn FnOnce() -> Result<SessionRows, String> + Send> },
    Delete { key: WorkspaceKey, id: String },
}

impl SessionWriter {              // Send + Sync, shared through an Arc
    pub fn push(&self, job: Job); // never waits for a write
    pub fn run(&self);            // writes every queued job, in order
    pub fn take_done(&self) -> Vec<Done>; // id, whether it was a deletion, the result
}
```

- `StateStore::session_writer(&self)` makes one for the same database. The connection opens at the
  first job; an error opening it is that job's error.
- `push` locks only the queue, never the connection.
- When `run` returns, every job pushed before the call has been written or has failed, also when
  another thread was in `run`.
- A partial save is one transaction. It is refused with `SessionMissing` when there is no head.
- A whole save writes loose rows in batches, then the head in the last transaction (research R7).
- A partial save with no parts and an unchanged head and position writes nothing.
- One job's failure does not stop the next.

`StateStore::load_sessions` returns both forms in sidebar order:

```rust
pub enum StoredSession { Old { id: String, json: String }, Parts { id: String, rows: SessionRows } }
```

## `coris_ui`

| Moment | What runs on the interface's thread |
|---|---|
| Normal save | `collect` steps of at most 1 ms, `push`; later `take_done` |
| Quit, close window, other workspace, restart to update, workspace under a new name, Add Folder that changes the key | `collect` without a limit, `push`, `run`, `take_done` |

The message stays "Could not save a session: <reason>".
