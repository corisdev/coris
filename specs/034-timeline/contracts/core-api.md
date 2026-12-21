# Contract: core API of the Timeline view

The functions `coris_ui` calls. Each has at least one test in its crate (constitution II). Types are in [../data-model.md](../data-model.md).

## `coris_git`

```rust
// On the `Repository` trait, implemented by `GitRepository` (and the test fake).

/// The commits that changed `path` (relative to the root), newest first,
/// following renames. Reads with git2 only; runs no process, hook or filter.
fn file_log(&self, path: &Path) -> Result<FileLog>;

/// The text of `path` at commit `id`. `Binary` when it has a NUL byte or is
/// not UTF-8; `TooLarge` above `max_bytes` (the editor's limit, 5 MiB).
fn file_at(&self, id: &CommitId, path: &Path, max_bytes: u64) -> Result<FileText>;
```

```rust
impl FileLog {
    /// Up to `limit` more commits; empty when `done()`.
    pub fn next_page(&mut self, limit: usize) -> Result<Vec<FileCommit>>;
    pub fn done(&self) -> bool;
}
```

`FileLog` is `Send` (holds ids as strings or `Oid`s and the root, reopens the repository per page), so a page is read on the background executor.

## `coris_agent`

```rust
impl ReviewStore {
    /// The turns that changed `path` (canonical), oldest first.
    pub fn file_edits(&self, path: &Path) -> Vec<FileEdit>;
}

impl Conversation {
    /// When `turn` ended: the `TurnEnd` after its `TurnSummary`, Unix ms.
    pub fn turn_ended_at(&self, turn: u32) -> Option<i64>;
}
```

## `coris_workspace::local_history`

```rust
impl LocalHistory {
    pub fn open(dir: &Path, limits: Limits) -> Result<Self, StateError>;
    pub fn in_memory(limits: Limits) -> Self;

    /// Records a save of `path` at `at` (ms). Returns false when skipped:
    /// too large, or the same text as the newest record. Applies the limits.
    pub fn record(&mut self, path: &Path, at: i64, text: &str) -> Result<bool, StateError>;

    /// The file's saves, newest first, without their text.
    pub fn versions(&self, path: &Path) -> Result<Vec<SavedVersion>, StateError>;

    /// The text of one save; `None` once pruned.
    pub fn content(&self, id: i64) -> Result<Option<String>, StateError>;
}
```

## `coris_workspace::timeline`

```rust
pub fn relative_time(at_ms: i64, now_ms: i64) -> String; // "now", "5 mins", "1 hr", "3 wks", …

impl TimelineEntry {
    pub fn commit(c: CommitFields, at_ms: i64) -> Self;   // plain fields, no coris_git type
    pub fn agent_edit(e: EditFields, at_ms: i64) -> Self;
    pub fn save(id: i64, at_ms: i64) -> Self;
    pub fn title(&self) -> String;
    pub fn detail(&self, folder: &str) -> String;
    pub fn commit_id(&self) -> Option<&str>;
    pub fn session(&self) -> Option<(&str, u32)>;
    pub fn side_label(&self, now_ms: i64) -> String;
}

impl Timeline {
    pub fn follow(&mut self, file: Option<&Path>) -> bool;      // true when the file changed
    pub fn set_pinned(&mut self, pinned: bool, active: Option<&Path>);
    pub fn set_filter(&mut self, filter: Filter);
    pub fn set_commits(&mut self, page: Vec<TimelineEntry>, done: bool, append: bool);
    pub fn set_edits(&mut self, edits: Vec<TimelineEntry>);
    pub fn set_saves(&mut self, saves: Vec<TimelineEntry>);
    pub fn load_more(&mut self);
    pub fn shown(&self) -> Vec<&TimelineEntry>;
    pub fn has_more(&self) -> bool;
    pub fn needs_commits(&self) -> bool;
    pub fn before(&self, index: usize) -> Option<&TimelineEntry>;
}
```

`CommitFields` and `EditFields` are plain structs with the fields of `EntryKind::Commit` and `EntryKind::AgentEdit`; `coris_ui` fills them from `FileCommit` and `FileEdit` plus the session's title and agent name.

## `coris_ui` (internal, for the window tests)

| Action / element | Behaviour |
|---|---|
| `right-tab-Timeline` | `view_button(RightTab::Timeline, …, Codicon::History)` after Tasks; replaces the `unbuilt_button` |
| `menu::ShowTimeline` | `show_right(RightTab::Timeline)` (View › Timeline, already in the menu table) |
| title row | Pin the Current Timeline (toggled look when on), Refresh, Filter Timeline (popup with three checkable items) |
| `timeline-file` | file name, then muted "<folder> · <directory>" |
| `timeline-entry-<n>` | click: compare (R5); right-click: menu Compare with File, Restore Contents, Copy Commit ID, Open Session, disabled when not applicable |
| `timeline-more` | "Load more" |
| `timeline-footer` | the footer text of US2.5 |
| empty | "Open a file to see its history" / "No history for this file" |
