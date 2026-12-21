# Data model: Timeline view

Plain Rust types in core crates; none carries a GPUI, `git2` or ACP type. Functions are in [contracts/core-api.md](./contracts/core-api.md); decisions in [research.md](./research.md).

## `coris_git`

### `FileCommit`

| Field | Type | Notes |
|---|---|---|
| `id` | `CommitId` | full id |
| `short_id` | `String` | 7 characters |
| `summary` | `String` | first line of the message |
| `author` | `String` | author name |
| `you` | `bool` | author email equals the repository's `user.email` (case-insensitive) |
| `time` | `i64` | author time, Unix seconds |
| `path` | `PathBuf` | the file's path relative to the repository root **at this commit** (differs before a rename, R2) |

### `FileLog`

Resumable walker over one path (R2). Holds the repository root, the collected commit ids, the position, the path being followed and the user's email. `next_page(limit)` returns up to `limit` `FileCommit`s, newest first; `done()` is true once the walk ended (no more ids, or the path's first commit was reached).

### `FileText`

`Text(String)` · `Binary` · `TooLarge` · `Missing` (the path does not exist at that commit).

## `coris_agent`

### `FileEdit`

One turn's change of one file in one session (R6).

| Field | Type | Notes |
|---|---|---|
| `turn` | `u32` | |
| `before` | `Option<String>` | `None`: the turn created the file |
| `after` | `Option<String>` | `None`: the turn deleted it |
| `added`, `removed` | `usize` | lines, counted from the diff |
| `rejected` | `bool` | every hunk `Rejected` |

## `coris_workspace::local_history`

### `LocalHistory`

Owns the connection to `<user data dir>/local-history.sqlite3` (R7). Used from the background executor only; `coris_ui` keeps it in an `Arc<Mutex<_>>` shared by the windows (like `StateStore`).

Table `save`:

| Column | Type | Notes |
|---|---|---|
| `id` | `INTEGER PRIMARY KEY` | |
| `path` | `TEXT NOT NULL` | absolute, canonical |
| `at` | `INTEGER NOT NULL` | Unix milliseconds |
| `content` | `TEXT NOT NULL` | the saved text |

Index `(path, at)`. `PRAGMA user_version = 1`, `auto_vacuum = INCREMENTAL`.

### `Limits`

| Field | Default |
|---|---|
| `per_file` | 50 |
| `max_age` | 30 days |
| `max_file_bytes` | 1 MiB |
| `max_total_bytes` | 256 MiB |

Validation: a text larger than `max_file_bytes` is not recorded; a text equal to the file's newest recorded one is not recorded. After an insert, the file keeps its `per_file` newest saves and none older than `max_age`; when the store opens and after an insert, saves are dropped oldest first (any file) until the total is under `max_total_bytes`.

### `SavedVersion`

`id: i64`, `at: i64` (ms). Content is read on demand by `content(id)`, so listing a file's saves reads no text.

## `coris_workspace::timeline`

### `EntryKind`

| Variant | Fields |
|---|---|
| `Commit` | `id: String`, `short_id: String`, `summary: String`, `author: String`, `you: bool`, `path: PathBuf` (repo-relative, at that commit) |
| `AgentEdit` | `session: String` (session id), `session_title: String`, `agent: String`, `turn: u32`, `added: usize`, `removed: usize`, `rejected: bool` |
| `Save` | `id: i64` (local history id) |

### `TimelineEntry`

`kind: EntryKind`, `at: i64` (Unix ms). Derived, all in core and tested:

- `title()`: the commit's summary; "Edited by <agent>"; "File Saved".
- `detail(folder)`: "<folder> · <author>" with "You" when `you`; "<session title> · +<added> −<removed>" with a zero count left out and " · rejected" when rejected (exact separator checked against the design in the polish phase); "local history".
- `commit_id()`: `Some` for commits only (Copy Commit ID enabled).
- `session()`: `Some((session, turn))` for agent edits only (Open Session enabled).
- `side_label(now)`: the label of this entry in a diff title (R4).
- Order key: `(at desc, kind rank)` with Commit < AgentEdit < Save (R9).

### `Filter`

`git: bool`, `agent: bool`, `local: bool`, all `true` by default. Serialized in `Layout::timeline_filter` (`#[serde(default)]`), so older layouts read as all on.

### `Timeline`

The state of one view for one file.

| Field | Type | Notes |
|---|---|---|
| `file` | `Option<PathBuf>` | followed file, absolute |
| `pinned` | `bool` | |
| `filter` | `Filter` | |
| `commits` | `Vec<TimelineEntry>` | loaded so far |
| `commits_done` | `bool` | the log has no more |
| `edits`, `saves` | `Vec<TimelineEntry>` | all of the file's |
| `limit` | `usize` | 50, + 50 per Load more |

- `follow(path)`: ignored while pinned; a different file clears the entries and `limit`.
- `shown() -> Vec<&TimelineEntry>`: merged, filtered, ordered, cut at `limit`, never past the oldest loaded commit while `!commits_done` (R9).
- `has_more()`: entries cut or `!commits_done`.
- `needs_commits()`: `shown()` is cut by the commit boundary rather than by `limit`; the shell then reads the next page.
- `before(index) -> Option<&TimelineEntry>`: the next older shown entry (FR-005, R5).

State transitions: no file → (file tab active) → following *F*, loading → loaded; following → (pin) → pinned *F* → (unpin) → following the active tab; loaded → (Load more) → loading next commit page if needed → loaded; any → (Refresh, save, agent revision, repository event) → re-read keeping `limit`.

## `coris_workspace::Layout`

Gains `timeline_filter: Filter`. `LayoutTab` gains `Timeline` (serde `"timeline"`).

## `coris_ui`

- `RightTab::Timeline`; `Shell.timeline: timeline_panel::TimelineView` holding the core `Timeline`, the selection, the open context menu `(index, Point)`, the filter popup flag, the scroll handle, the reading `Task`s and a generation counter.
- `EditorsEvent::UserSaved { path, text }` (R8).
- `DiffKey::Texts { path, title, old: Option<String>, new: Option<String> }` (R4).
