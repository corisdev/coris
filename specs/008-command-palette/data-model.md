# Data model: Command palette

The spec's **Palette item** (kind, kind label, name, detail, action) is split here by layer: `ItemKey` is its identity and kind, `Candidate` is what gets matched, and `Row` (in `coris_ui`) carries the kind label, name and detail it is drawn with. The action follows from the `ItemKey` (`Shell::choose_palette_item`).

## `coris_workspace::palette` (core, no GPUI)

| Type | Fields | Notes |
|---|---|---|
| `Query` | `scope: Scope`, `text: String` | `Query::parse(&str)`. A leading `>` gives `Scope::Commands`, a leading `@` gives `Scope::Symbols`, anything else gives `Scope::All`. `text` is the rest, trimmed. An empty `text` means "show recents" (R6), except in `Scope::Commands`, where it means "all available commands" (US2.2). |
| `Scope` | `All`, `Commands`, `Symbols` | Which groups the query may show (FR-004). |
| `Group` | `Sessions`, `Files`, `Symbols`, `Commands` | Declared in display order (US1.3); `Ord` follows that order. |
| `ItemKey` | `Session(String)`, `File { folder: PathBuf, path: PathBuf }`, `Symbol { path: PathBuf, line: u32, name: String }`, `Command(String)` | `File.folder` is the folder's absolute path and `File.path` is relative to it; `Symbol.path` is absolute and `line` starts at 1. Stable identity, used for the highlight (FR-006) and recents. `to_text` and `from_text` give the stored form (R6). |
| `Candidate` | `key: ItemKey`, `text: String`, `name_start: usize` | What is matched. `text` is the session title, the folder-relative path, the symbol name or the command name. `name_start` is the byte offset of the file name inside `text`, for the file-name bonus (R3); it is 0 for other kinds. |
| `Ranked` | `group: Group`, `key: ItemKey`, `score: i32` | One result. |

Functions:

- `score(query: &str, candidate: &Candidate) -> Option<i32>` returns `None` unless every query character appears in order, ignoring case (R3).
- `rank(query: &Query, sources: &[(Group, &[Candidate])]) -> Vec<Ranked>` drops the groups the scope excludes, keeps each group's best `GROUP_LIMIT` (50) in descending score with ties broken as in R3, and returns them in group order.
- `recent_order(scope: Scope, recents: &[ItemKey], available: impl Fn(&ItemKey) -> bool) -> Vec<Ranked>` builds the empty-query list: recents that the scope allows and that still resolve, newest first within each group.
- `binding_label(keystrokes: &str) -> String` turns `"cmd-,"` into `"Ctrl ,"` and `"ctrl-shift-f"` into `"Ctrl Shift F"` (R7).

Constants: `GROUP_LIMIT = 50`, `PALETTE_RECENT_LIMIT = 10`.

## `coris_workspace::StateStore` (schema 2 → 3)

```sql
CREATE TABLE IF NOT EXISTS palette_recent (
  workspace_key TEXT NOT NULL,
  key           TEXT NOT NULL,   -- ItemKey::to_text
  opened_at     INTEGER NOT NULL,
  PRIMARY KEY (workspace_key, key)
);
```

- `touch_palette_recent(&WorkspaceKey, &ItemKey)` gives the item the workspace's next `opened_at`, a counter that only grows (so two choices in the same second keep their order), then deletes all but the newest `PALETTE_RECENT_LIMIT` rows of that workspace.
- `palette_recents(&WorkspaceKey) -> Vec<ItemKey>` returns the keys newest first. Rows that fail `from_text` are skipped.
- A read-only database (written by a newer Coris) records nothing, as for layouts.

## `coris_project::files`

- `list_files(root: &Path, hide_ignored: bool, cancel: &AtomicBool, batch: &(dyn Fn(Vec<PathBuf>) + Sync))` walks in parallel with the Search tab's settings (R5) and calls `batch` with relative paths of files, a few hundred at a time. It returns early when `cancel` is set.

## `coris_ui::palette` (view state)

| Type | Fields | Notes |
|---|---|---|
| `Palette` (entity) | `query: Entity<InputState>`, `results: Vec<Ranked>`, `highlighted: Option<ItemKey>`, `generation: u64`, `files: Vec<FolderFiles>` (a folder's root, name and batches of `Candidate`s), `rows` (the `Row`s of sessions, symbols and commands), `scroll: ScrollHandle`, `restore: Option<FocusHandle>` | Emits `PaletteEvent::{Close, Choose(ItemKey)}`; the shell acts on them. Sets its walk's cancel flag when dropped. |
| `Row` | `group: Group`, `key: ItemKey`, `kind: SharedString`, `name: SharedString`, `detail: SharedString` | What is drawn (US1.4). For a session, the kind is the folder, the name is the title and the detail is "agent · state". For a file: folder, file name, parent directory with a trailing separator. For a symbol: `fn`/`struct`/…, name, `file:line`. For a command: area, name, binding or empty. |
| `PaletteCommand` | `id: &'static str`, `area: &'static str`, `name: &'static str`, `action: Option<fn() -> Box<dyn Action>>`, `available: fn(&Shell, &App) -> bool`, `run: fn(&mut Shell, &mut Window, &mut Context<Shell>)` | The table in R7. `action` is only read for the key binding; choosing runs `run`. |
| `Shell.palette` | `Option<Entity<Palette>>` | Open while `Some`. |
| `Shell.file_index` | `Vec<(PathBuf, Vec<Arc<Vec<Candidate>>>)>` | Each folder root's files from the last finished walk, reused on the next open (R4). |
| `Shell.focus` | `FocusHandle` | Held by an empty child of the shell and focused at start, so window-wide keys reach the shell when nothing else has focus (R8). |
| `Shell.palette_recent` | `Vec<ItemKey>` | Used only when the workspace has no key (R6). |

## State transitions

```text
closed --Ctrl K / click field--> open(empty query: recents)
closed --Ctrl Shift P--> open(">": all commands)
open --Ctrl Shift P--> open(query replaced by ">")
open --type--> open(ranking…) --results--> open(results, highlight kept by key)
open --Esc / backdrop / Ctrl K--> closed (focus restored)
open --Enter / click row--> closed (focus to the shell) → record recent → act on item
```
