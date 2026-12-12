# Contract: core API

Names and behaviour are the contract; no GPUI, `notify` or editor type appears (constitution I, V).

## `coris_project::doc`

```rust
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

pub fn read_text(path: &Path) -> Result<Loaded, OpenError>;
/// Writes atomically; returns the version of what is now on disk.
pub fn write_text(path: &Path, text: &str, format: &TextFormat) -> Result<DiskVersion, WriteError>;
pub fn disk_version(path: &Path) -> Option<DiskVersion>;
pub fn check_disk(path: &Path, known: &DiskVersion) -> DiskState;
pub fn language_for(path: &Path) -> &'static str;   // "rust", "toml", ... or "text"

impl SavedMark { pub fn new(text: &str) -> Self; pub fn is_modified(&self, text: &str) -> bool; }
```

Rules: `read_text` checks the size before reading, then rejects a NUL byte in the first 8 KiB, then invalid UTF-8; it reads only `path`. `write_text` follows a symlink to its target, keeps the target's permissions and leaves no temp file behind on error.

## `coris_settings`

`Settings.editor: EditorSettings` with the keys of data-model.md; resolved through the existing layers.

## `coris_workspace`

`Layout.open_tabs` and `Layout.active_tab`, saved with `StateStore::save_layout` and read with `load_layout`; unknown keys are still kept (`extra`).

## UI events (coris_ui, internal)

`FilesEvent::Open(PathBuf)` from the Files tab; `EditorsEvent::{Changed, Notice(String)}` to the shell for layout saving and messages.
