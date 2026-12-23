# Contract: core API (072)

Types are in [data-model.md](../data-model.md).

## `coris_project::search`

```rust
impl Matcher {
    /// What the `i`th shown match of `line` becomes; `None` when it is too long to preview.
    pub fn preview(&self, line: &LineMatch, i: usize, with: &str, preserve_case: bool) -> Option<String>;
}
```

`Matcher::replacement` keeps its signature. `search_file` drops a byte order mark before matching.

## `coris_project::results`

```rust
impl ResultList {
    /// An empty list over these folders: name and root.
    pub fn new(folders: Vec<(String, PathBuf)>, view: View) -> Self;
    /// Takes in found files; the selection stays on its row.
    pub fn add(&mut self, found: Vec<(usize, FileResult)>);
    pub fn rows(&self) -> &[(Row, usize)];
    pub fn select(&mut self, row: Row);
    pub fn select_beside(&mut self, down: bool);
    /// The next match for F4, its rows opened.
    pub fn step(&mut self, forward: bool) -> Option<Row>;
    /// Drops a row and what is under it, and selects the row that takes its place.
    pub fn dismiss(&mut self, row: Row);
    /// The lines to replace under `row`, or in the whole list, by file.
    pub fn listed(&self, row: Option<Row>) -> Vec<FileLines>;
    /// After a replacement in these files: replaced rows leave, the others move by the lines added.
    pub fn settle(&mut self, files: &[Settled]);
}
```

Folding, the view and the counts move over with the names they have in the panel.

## `coris_project::replace`

```rust
/// Replaces the listed lines of `text`. `eol` is what `\n` in the new text becomes.
/// `listed` is in line order. Pure: reads and writes nothing.
pub fn apply(text: &str, listed: &[Listed], with: &Replacement, eol: &str) -> Applied;

/// The same in the file `root/rel`, written by rename and synced when `sync` (a file open in a tab).
/// Not written when nothing changed.
pub fn replace_file(root: &Path, rel: &Path, listed: &[Listed], with: &Replacement, sync: bool)
    -> Result<FileDone, FileError>;

impl Applied {
    /// What changed, in ranges of the old text.
    pub fn edits(&self) -> Vec<(Range<usize>, String)>;
}

impl UndoText {
    pub fn new(applied: &Applied) -> Self;
    /// The text before, or `None` when `text` is not as it was left.
    pub fn undo(&self, text: &str) -> Option<String>;
}

/// Puts a file back. `Ok(None)`: it changed since and was left alone.
pub fn undo_file(root: &Path, rel: &Path, undo: &UndoText, sync: bool)
    -> Result<Option<(String, DiskVersion)>, FileError>;

/// Where `offset` of the old text is after `edits` (moved here from the find bar).
pub fn moved(offset: usize, edits: &[(Range<usize>, String)]) -> usize;
```

Guarantees:

1. Bytes outside the replaced matches are never changed (SC-002).
2. A line whose mark differs is never changed (SC-003).
3. `undo(apply(t).text) == t` for every `t`.
4. No partial file is ever at the path; the temporary file is removed on failure.

## `coris_project::doc`

`write_text` is unchanged for its callers. Its second half becomes
`pub(crate) fn write_raw(path: &Path, data: &[u8], sync: bool) -> Result<DiskVersion, WriteError>`.

## `coris_workspace::local_history`

```rust
/// Records many saves at once, by the rules of `record`, and prunes once.
pub fn record_all(&mut self, saves: &[(PathBuf, String)], at: i64) -> Result<(), StateError>;
```
