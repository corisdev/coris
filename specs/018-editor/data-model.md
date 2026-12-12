# Data Model: Editor

## `TextFormat` (coris_project)

| Field | Meaning |
|---|---|
| `bom` | The file began with a UTF-8 BOM. |
| `eol` | `Lf` or `Crlf`: the dominant ending, a tie counts as `Lf`. |
| `final_newline` | The file ended with a line ending. |

## `Loaded` (coris_project)

`text` (LF only, no BOM), `format: TextFormat`, `disk: DiskVersion`.

## `DiskVersion`

`modified: Option<SystemTime>`, `len: u64`. Equal versions mean "unchanged".

## `DiskState`

`Same`, `Changed`, `Missing`.

## `SavedMark`

`len: usize`, `hash: u64` of the buffer text at load or save. `is_modified(&str) -> bool`.

## `OpenError` (coris_project)

| Variant | User message |
|---|---|
| `Binary` | "<name> is a binary file." |
| `TooLarge { size, limit }` | "<name> is <size>; the limit is 5 MiB." |
| `NotUtf8` | "The encoding of <name> is not supported." |
| `Io(kind, text)` | "<name> could not be read: <reason>." |

## `EditorSettings` (coris_settings)

`auto_save: AutoSave { Off, AfterDelay, OnFocusChange }` (default `Off`), `confirm_close_unsaved: bool` (default `true`).

## `OpenTab` (coris_workspace, in `Layout`)

`root: String` (folder root, as in `Layout.selected`), `path: PathBuf` (relative to the root), `line: u32`. `Layout.open_tabs: Vec<OpenTab>`, `Layout.active_tab: Option<usize>` (`None`: a non-file tab was active). Old layouts without them load as empty.

## `OpenDoc` (coris_ui, not persisted)

`id: DocId`, `path` (absolute), `state: Entity<EditorState>`, `format`, `disk`, `saved: SavedMark`, `notice: Option<Notice { Changed, Deleted }>`, `autosave_timer: Option<Task>`, `save_failed: bool`.

State transitions: `Clean ⇄ Modified` by edits, undo and save; `Clean/Modified → Notice(Changed)` only when `Modified` and the disk differs; a clean buffer reloads silently.
