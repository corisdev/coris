# Contract: core crates (083)

## `coris_lsp`

```rust
/// How much a server's state needs attention, least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency { Stopped, Running, Waiting, Failed }

impl ServerState {
    pub fn urgency(&self) -> Urgency;
}
```

## `coris_workspace`

```rust
impl Workspace {
    /// The roots `value` (`lsp.collapsed_folders`) names; empty without a file.
    pub fn collapsed_from(&self, value: Option<&serde_json::Value>) -> HashSet<PathBuf>;

    /// The setting's value for `collapsed`: only folders of this workspace,
    /// in their order, written as in `folders`. `None` without a file.
    pub fn collapsed_value(&self, collapsed: &HashSet<PathBuf>) -> Option<serde_json::Value>;
}
```

`Workspace::save_as` rewrites `settings.lsp.collapsed_folders` for the new file's folder. Every
other key is copied as before.

Tests: a folder under the file and one outside; `./infra`; a missing folder; a wrong type; two
folders of the same name; round trip; Save As into another folder and from an Untitled file.

## `coris_settings`

No change. The key is written with `write(Scope::Workspace, "lsp.collapsed_folders", …)` and read
with `layer_value(Scope::Workspace, "lsp.collapsed_folders")`. A test pins that the key leaves
`resolve()` unchanged, whatever its type.
