# Contract: core API (075)

Types are in [data-model.md](../data-model.md). No public signature names a type of `lsp-types` or
`serde_json`; `tests/boundary.rs` lists the new modules.

## `coris_lsp::Registry`

Requests follow the ones there are: `None` when no ready server can, else a future that cancels when dropped.
Offsets are bytes of the document as last synced.

```rust
/// One request for each serving server, in serving order; empty when none can.
/// `only_fixes` is for the light bulb and for problems beside the cursor.
/// `actions::merge` joins the answers in the order of `Action`.
pub fn code_actions(&self, path: &Path, range: Range<usize>, only_fixes: bool)
    -> Vec<(ServerKey, impl Future<Output = Result<Vec<Action>, String>>)>;
/// Resolves the entry if it has no edit yet.
pub fn pick_action(&self, action: &Action)
    -> Option<impl Future<Output = Result<Picked, ChangeError>>>;
/// Runs the command of an entry. Only until this future ends does the server's `applyEdit` get through.
pub fn run_command(&self, server: &ServerKey, command: &Raw)
    -> Option<impl Future<Output = Result<(), String>>>;

/// The range and name to edit; `Ok(None)`: this cannot be renamed.
pub fn prepare_rename(&self, path: &Path, at: usize)
    -> Option<impl Future<Output = Result<Option<(Range<usize>, String)>, String>>>;
pub fn rename(&self, path: &Path, at: usize, name: &str)
    -> Option<impl Future<Output = Result<Change, ChangeError>>>;

/// The whole file, or `range` of it. Edits are reduced to what differs.
/// `timeout` is shorter for a save; `None`: the usual 10 s.
pub fn format(&self, path: &Path, range: Option<Range<usize>>, indent: (usize, bool), timeout: Option<Duration>)
    -> Option<impl Future<Output = Result<Vec<Edit>, ChangeError>>>;

pub fn resolve_completion(&self, path: &Path, item: &CompletionItem)
    -> Option<impl Future<Output = Result<Resolved, String>>>;
pub fn signatures(&self, path: &Path, at: usize)
    -> Option<impl Future<Output = Result<Option<Signatures>, String>>>;
pub fn signature_triggers(&self, path: &Path) -> Vec<String>;
```

`ChangeError` is `Refused(Refused)` or `Server(String)`. `completion::filter` now gives the places of the
matching items in the list, not copies of them.

Guarantees:

1. A `Change` never holds an edit for a text other than the one its `seen` names.
2. `applyEdit` outside `run_command`, or from another server, is answered `applied: false` and makes no
   event (SC-004).
3. None of these starts a server (FR-007).
4. Server messages and file contents are not logged.

## `coris_lsp::snippet`

```rust
/// `None`: not valid; insert the text as it is. `indent` is put on every line after the first.
pub fn parse(source: &str, indent: &str) -> Option<Snippet>;

impl Placeholders {
    /// `None` when there is nothing to visit but the end; a set that is active then stays as it is.
    pub fn new(snippet: &Snippet, at: usize) -> Option<Self>;
    /// `inner` becomes active, and this set goes on after it.
    pub fn nest(self, inner: Placeholders) -> Self;
    pub fn edited(&mut self, edits: &[Edit]) -> bool;      // false: ended
    pub fn moved(&mut self, cursors: &[Range<usize>]) -> bool;
    /// Where to go; the flag says whether placeholders are still active.
    pub fn step(&mut self, forward: bool) -> (Vec<Range<usize>>, bool);
    pub fn active(&self) -> &[Range<usize>];
    pub fn waiting(&self) -> impl Iterator<Item = &Range<usize>>;
}
```

## `coris_project::change`

```rust
/// The workspace folder of `path` and its path in it, or why it may not be changed: outside, under
/// `.git`, through a link. Asked for every file of a change, tabs with unsaved edits too.
pub fn check_place(roots: &[PathBuf], path: &Path) -> Result<(PathBuf, PathBuf), FileError>;

/// Files under `root` modified at or after `since`, by the ignore rules of the search.
pub fn changed_since(root: &Path, since: SystemTime) -> Vec<PathBuf>;

/// Checks a file, its place too, and makes its new text; writes nothing. `roots` are the workspace's folders.
pub fn prepare(roots: &[PathBuf], file: &FileChange) -> Result<Prepared, FileError>;

/// Writes all or none: at the first failure the others are put back.
pub fn write_all(files: Vec<Prepared>, sync: bool) -> Result<Vec<Written>, Failed>;

/// Puts back what was written; returns the files that could not be.
pub fn put_back(files: Vec<Written>) -> Vec<FileError>;

/// Moves edits of an editor's text (`\n` only) to the raw text of its file.
pub fn to_raw(raw: &str, edits: &[(Range<usize>, String)]) -> Vec<(Range<usize>, String)>;
```

Guarantees:

1. `write_all` that fails with an empty `left` leaves every file byte for byte as it was (SC-003).
2. A file that something else changed after our write is not overwritten by `put_back`; it is in `left`.
3. Bytes outside the edits are never changed; no partial file is ever at a path.
4. `UndoText::new(&written.applied)` undoes the file with `072`'s `undo_file`.

## `coris_project::indent`

```rust
/// Read from the leading space of the first lines; 2 spaces when nothing tells.
pub fn detect(text: &str) -> Indent;
```

## `coris_lsp::testing::Script`

Gains replies picked by call number, and server requests sent before, during or after a command, whose
answers `Recorder` keeps.
