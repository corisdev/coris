# Contract: core API of peek and callers

What `coris_ui` calls. Types are in [../data-model.md](../data-model.md). Each function has tests in its crate.
Signatures are a guide; `impl Future` stands for the boxed or `use<>` forms the registry has now.

## `coris_lsp::Registry`

```rust
/// Opens `path` for the servers that run. Starts none, now or later. Ended by `give_back`.
pub fn lend(&mut self, path: &Path, text: &str);
pub fn give_back(&mut self, path: &Path);

/// The function at `offset`, or the one around it. `None`: no ready server lists calls. `Ok(None)`: no function.
pub fn call_hierarchy(&self, path: &Path, offset: usize)
    -> Option<impl Future<Output = Result<Option<Call>, String>> + Send + 'static>;
/// Who calls `call`, or what it calls. `None`: its server does not run. Dropping the future cancels the request.
pub fn calls(&self, call: &Call, direction: Direction)
    -> Option<impl Future<Output = Result<Calls, String>> + Send + 'static>;
/// Whether servers can answer for `path`. Asks nobody.
pub fn standing(&self, path: &Path) -> Standing;

impl Standing {
    /// Why no server answers (`contracts/commands.md`, Texts); `None` when one is ready.
    pub fn reason(&self, folder: &str) -> Option<String>;
}
```

- An answer to `call_hierarchy` for a text that has changed is `Ok(None)`, as elsewhere in the registry.
- `Location::read_only` is set as for definitions.

## `coris_lsp::calls::CallTree`

```rust
pub fn new(root: Call, direction: Direction) -> Self;        // its first level is `Asking`
pub fn root(&self) -> &Call;
pub fn direction(&self) -> Direction;
/// Opens or closes a row. Returns the function to ask about when that is needed.
pub fn toggle(&mut self, row: RowId) -> Option<&Call>;
pub fn answer(&mut self, row: RowId, answer: Result<Calls, String>);
pub fn rows(&self) -> Vec<Row>;
pub fn call(&self, row: RowId) -> Option<&Call>;
pub fn select(&mut self, row: RowId);
pub fn select_beside(&mut self, down: bool);
/// F4: the next row with a call, wrapping, among those shown.
pub fn step(&mut self, forward: bool) -> Option<RowId>;
pub fn open(&mut self, row: RowId) -> Option<&Location>;     // the first place it calls from
/// Functions on the first level, and how many are in files that `changed` does not name; `None` before the answer.
pub fn summary(&self, changed: impl Fn(&Path) -> bool) -> Option<(usize, usize)>;
```

## `coris_git`

```rust
/// Where line `line` (from 0) of `then` is in `now`; `None` if it was changed or removed. A `\r` at the end of a line
/// makes no difference.
pub fn line_now(then: &str, now: &str, line: usize) -> Option<usize>;
```

## `coris_project::references::Peek`

```rust
pub fn new(asked: Asked, places: Vec<Place>) -> Option<Self>;   // `None` without a place
pub fn go_into(&mut self, asked: Asked, places: Vec<Place>);    // nothing without a place
pub fn back(&mut self) -> bool;
pub fn can_go_back(&self) -> bool;
pub fn place(&self) -> &Place;                                  // the one shown
pub fn list(&self) -> &ReferenceList;
pub fn step(&mut self, down: bool);                             // ends at the first and the last
pub fn open(&mut self, file: usize, reference: usize);          // a click in the list
pub fn into_list(self) -> (Asked, Vec<Place>);                  // "Open in References"
```

## `coris_workspace::editor_menu`

```rust
pub fn groups(place: &Place) -> Vec<Vec<Entry>>;        // Peek › after Go to Implementations; calls last in Find
pub fn diff_entries(place: &DiffPlace) -> Vec<Entry>;   // the three commands, each on, or off with its reason
```
