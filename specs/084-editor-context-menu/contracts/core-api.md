# Contract: core API

## `coris_workspace::editor_menu`

```rust
/// What the menu depends on, read when it opens.
pub struct Place {
    pub definition: bool,
    pub type_definition: bool,
    pub implementation: bool,
    pub references: bool,
    pub selection: bool,
    pub read_only: bool,
    pub repository: bool,
}

pub struct Entry {
    pub label: &'static str,
    /// The action's registered name.
    pub action: &'static str,
    pub enabled: bool,
}

/// The menu's groups, in order; none is empty.
pub fn groups(place: &Place) -> Vec<Vec<Entry>>;
```

## `coris_workspace::menu`

`palette_entries()` keeps its signature; its `aliases` also hold the other names of
[commands.md](./commands.md).

## `coris_lsp`

```rust
pub struct Offers {
    pub definition: bool,
    pub type_definition: bool,
    pub implementation: bool,
    pub references: bool,
}

impl Registry {
    /// What the ready servers of `path` answer. Reads memory only.
    pub fn offers(&self, path: &Path) -> Offers;

    // As `definition`: `None` when no ready server offers it.
    pub fn type_definition(&self, path: &Path, offset: usize) -> Option<impl Future<…>>;
    pub fn implementation(&self, path: &Path, offset: usize) -> Option<impl Future<…>>;
}
```

## `coris_project::references`

```rust
pub enum AskedKind { References, Definitions, TypeDefinitions, Implementations }

impl AskedKind {
    /// "References to", "Implementations of".
    pub fn heading(self) -> &'static str;
    /// "Reference", "Implementation".
    pub fn one(self) -> &'static str;
}
```
