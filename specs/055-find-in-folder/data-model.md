# Data Model: Find in Folder and Find in workspace like VS Code

All types below are in `coris_project::search` unless marked `coris_ui`.

## PathFilter

The two fields parsed once per search.

| Field | Meaning |
|---|---|
| `include: Vec<Pattern>` | Empty means every file. |
| `exclude: Vec<Pattern>` | Exclude wins over include. |

- `PathFilter::parse(include: &str, exclude: &str, folders: &[&str]) -> Result<PathFilter, String>`: `folders` holds the workspace's folder names when there is more than one, else is empty (R2). Errors name the pattern and the reason ("files to include: `src/[a`: unclosed character class").
- `PathFilter::folder(&self, name: &str) -> Option<FolderFilter>`: `None` when the include field is not empty and none of its patterns applies to this folder; the folder is then not searched.

## Pattern

| Field | Meaning |
|---|---|
| `folder: Option<String>` | Set for `./<FolderName>/…` in a multi-folder workspace. |
| `line: String` | The gitignore line (R2); empty for "the whole folder". |
| `anchored: bool` | Came from `./`. |
| `prefix: PathBuf` | Literal segments before the first glob character, for anchored patterns (R3). |

## FolderFilter

What one folder's walk uses.

| Field | Meaning |
|---|---|
| `include: Option<Gitignore>` | `None` = every file. |
| `exclude: Option<Gitignore>` | |
| `prefixes: Option<Vec<PathBuf>>` | `Some` when every include pattern is anchored (R3). |
| `only: Option<HashSet<PathBuf>>` | Open files relative to the folder, when "only open editors" is on. |

- `walks(rel_dir) -> bool` and `searches(rel_file) -> bool`; both are pure and unit-tested.

## SearchOptions (changed)

`hide_ignored`, `limit` as before, plus `filter: FolderFilter` (default: everything). The type stops being `Copy`.

## Query (unchanged)

The folder scope left `coris_ui::search::SearchPanel` (R7); `Query` itself never held it.

## SearchPanel state (`coris_ui`, changed)

| Removed | Added |
|---|---|
| `scope`, `menu_open` | `include: Entity<InputState>`, `exclude: Entity<InputState>` |
| | `open_only: bool` (default off), `use_ignore: bool` (default on) |
| | `editors: WeakEntity<Editors>` |

State changes: typing in either field → debounce 200 ms → run; Enter → run; either toggle → run; `set_include(text)` (Find in Folder) → details shown, run.

## FilesEvent (`coris_ui`, changed)

`FindInFolder(ProjectId)` becomes `FindInFolder { project: ProjectId, rel: PathBuf }`, emitted for every directory row.
