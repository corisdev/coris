# Contract: `coris_settings` public API after the switch to JSON

Only what changes is listed; `Settings`, `SettingsScope`, `Scope`, `SettingsError`, `resolve`, `errors`, `agents`, `watched_files`, `add_project`, `remove_project` and `reload` keep their signatures.

## Re-exports

```rust
pub use layers::{Layer, LayerError, SettingsStore};   // json_to_table, table_to_json removed
pub use write::{Scope, SettingsError};
```

## Types

```rust
pub type Table = serde_json::Map<String, serde_json::Value>;   // replaces toml::Table in the API

pub struct Layer {
    pub scope: SettingsScope,
    pub path: PathBuf,
    pub table: Table,
    pub error: Option<LayerError>,
    pub notes: Vec<LayerError>,
}
```

## `SettingsStore`

| Method | Contract |
|---|---|
| `new(user_file: PathBuf)` | callers pass `<config>/coris/settings.json` |
| `set_workspace(file: Option<PathBuf>, table: Table)` | table is the workspace file's `settings` object |
| `add_project(root)` | reads `<root>/.coris/settings.json`; `settings.toml` is not read |
| `write(scope, key: &str, value: serde_json::Value) -> Result<PathBuf, SettingsError>` | dotted key; user and project files edited through the JSONC tree, only that key changes (comments, order, indentation kept); missing file and folder created; a file that does not parse is not written; a read-only file returns `SettingsError::Io` with nothing changed; the workspace file edited as today; on success the layer is re-read and `last_written` is set |
| `last_written(&self) -> Option<&Path>` | new: file of the last successful `write`, `None` before one |

## Errors

`LayerError { path, line, column, message }` for a JSONC syntax error carries the 1-based line and column of the parser (`line_display`, `column_display`). A top level that is not an object reports line 1, column 1.

## Not exposed

No `jsonc_parser` type appears in a public signature (constitution V).
