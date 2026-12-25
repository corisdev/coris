# Contract: core API (080)

Types are in [../data-model.md](../data-model.md). Signatures are a guide. Each function has tests in its crate.

## `coris_project::search`

```rust
impl Request {
    /// What to search. `open`: the files open in tabs, for `open_only`.
    /// `Ok(None)` for an empty query; `Err`: the text of the summary line.
    pub fn plan(&self, folders: &[Folder], open: &[PathBuf]) -> Result<Option<Plan>, String>;
}

impl Plan {
    pub fn matcher(&self) -> &Matcher;
    /// The folders searched: name and root. `found` counts by their index.
    pub fn folders(&self) -> Vec<(String, PathBuf)>;
    pub fn skips_ignored(&self) -> bool;
    /// Walks the folders one after the other under one limit. Blocks: call it off the UI thread.
    pub fn run(&self, cancel: &AtomicBool, found: &(dyn Fn(usize, FileResult) + Sync)) -> Outcome;
}
```

## `coris_project::listing`

```rust
/// Bytes of a message to an agent, at most.
pub const MESSAGE_BYTES: usize = 16 * 1024;

impl Listing {
    pub fn add(&mut self, found: Vec<(usize, FileResult)>);
    pub fn count(&self) -> usize;
    /// "Results for “refund” (match case): 11 in 4 files", without a line break.
    pub fn heading(&self) -> String;
    /// The options in use, for the counts of the tab: "in api".
    pub fn scope(&self) -> Option<String>;
    /// The text for a message box.
    pub fn message(&self, to: &Reader) -> String;
    /// The text for the clipboard: the whole list. With several folders, paths start with the folder's name.
    pub fn text(&self) -> String;
    /// "src/a.rs:11: text", for Copy on one match.
    pub fn first_line(&self) -> Option<String>;
    pub fn rows(&self, context: Option<&[Vec<Around>]>) -> Vec<SheetRow>;
}

/// `text` as a code span nothing in it can end.
pub fn quoted(text: &str) -> String;

/// The lines around `matches` of the file, two on each side; none for a line that changed, and none at
/// all for a file the search would skip.
pub fn around(path: &Path, matches: &[LineMatch]) -> Vec<Around>;
```

Guarantees:

1. `message` is never longer than `MESSAGE_BYTES`, for any query, path or line.
2. Outside its fence, `message` holds only the heading, the worktree line and the line of what is left out.
3. Every quoted line is a line or a path of the listing, in its order.
4. A message ends with a line break.
5. Nothing here writes or logs.

## The three lists

```rust
impl ResultList {
    /// What is under `row`, or the whole list, in the order of the view, folded or not.
    pub fn listing(&self, row: Option<Row>, asked: &Request, first: bool) -> Listing;
}
impl ReferenceList {
    pub fn listing(&self, asked: &Asked, first: bool) -> Listing;
}
// coris_lsp
impl CallTree {
    /// The calls of the first level, and whether there were more; `None` before the answer.
    pub fn direct(&self) -> Option<(Vec<&Call>, bool)>;
}
```

`first` is false for the listing of one row: the count is then of that row alone.

## `coris_workspace::nav`

`Place::Results(usize)` behaves as `Place::Diff`: visited again it is not a new place, and `is_live`
decides whether Back stops there.
