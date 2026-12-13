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

---

# Part C: quick pick and command center (design `de6c5d2`, `b0b3d17`)

Changes to the types above, and the new ones. See research R12 to R19. The spec's **Recent entry** is the existing `RecentWorkspace`. Its **Place** is `nav::Place`.

## `coris_workspace::palette` (changed)

| Type | Change |
|---|---|
| `Mode` (new) | `Files`, `Commands`, `Recent`. The mode the quick pick was opened in. Typing `>` in Files mode moves to `Commands`; an empty input in Commands mode moves back to `Files` (R13). |
| `Scope` | Now `Files` (sessions and files), `Commands`, `Sessions`, `Symbols` (the active editor's), `Text`, `Help` and `Recent`. `All` is removed. |
| `Query` | `Query::parse(mode, input)`. In `Mode::Files` a leading `>`, `%`, `#`, `@` or `?` gives `Commands`, `Text`, `Sessions`, `Symbols` or `Help`, and anything else gives `Files`. `Mode::Commands` always gives `Commands`, with the `>` stripped if present. `Mode::Recent` gives `Recent` with the whole input as text. `text` is the rest, trimmed. |
| `Group` | Unchanged: `Sessions`, `Files`, `Symbols` and `Commands`. Recent workspaces are not `ItemKey`s; their rows are built in `coris_ui` (below). |
| `rank` | For `Scope::Files`, each group keeps its best `GROUP_LIMIT` and the two are merged by score. Ties go to sessions, then to the R3 ties. Other scopes are unchanged. |
| `recent_order` | Returns recents in stored order (newest first) across groups, not grouped. For `Scope::Commands`, `command_order(recents, all_ids)` returns the recent command ids first, then the remaining ids in table order (R14). |

## `coris_workspace::nav` (new)

| Type | Fields | Notes |
|---|---|---|
| `Place` | `File { path: PathBuf, line: u32 }` or `Session(String)` | `path` is absolute; `line` starts at 0, the editor's caret line. |
| `History` | `places: Vec<Place>`, `at: usize` | Places behind `at` are Back, places after it are Forward. |

Functions on `History`:

- `visit(place)`. When the current place is a `File` with the same path and the lines are at most `NAV_JUMP_LINES` (10) apart, it sets the line. Otherwise it drops `places[at+1..]`, pushes, trims the front to `NAV_LIMIT` (50) and moves `at` to the end.
- `set_line(line)` sets the current `File` place's line; it does nothing for a session.
- `back(is_live: impl Fn(&Place) -> bool) -> Option<Place>` and `forward(…)` step over places that are no longer live and return the first live one, moving `at` to it. If there is none, they return `None` and leave `at` unchanged.
- `can_back()` and `can_forward()` say whether a place exists in that direction, live or not, so the buttons stay cheap.
- `clear()` is called when the workspace changes.

## `coris_workspace::state` (changed)

- `RecentWorkspace::is_workspace_file(&self) -> bool` is true for a `file:` key. No schema change: the version stays 3 and the `recent` table is reused (FR-013).

## `coris_ui::palette` (changed)

| Type | Change |
|---|---|
| `Palette` | Gains `mode: Mode`, `modes_shown: bool` (Files scope, empty text), and `recent_workspaces: Vec<RecentRow>`. It also gains `active_file: Option<PathBuf>` for `@` (R13) and `pointed: Option<usize>` for ×. `only_files` is removed: Files mode is the default now. |
| `PaletteEvent` | Gains `Remove(WorkspaceKey)`, `OpenRecent { path: PathBuf, new_window: bool }`, `SearchText(String)` and `SetMode(Mode)`. `Choose(ItemKey)` stays. |
| `Highlight` (new, replaces `Option<ItemKey>`) | `Mode(char)` (a mode row, keyed by its prefix; Go to File and Open Recent use `'f'` and `'r'`), `Item(ItemKey)`, `Recent(WorkspaceKey)`, or `Text`. It is kept by identity across results (FR-006). |
| `ModeRow` (const table) | `name`, `prefix: Option<char>`, `action: Option<fn() -> Box<dyn Action>>` (for key caps), `target: Mode or prefix`. These are the seven rows of US4.3, in design order. |
| `RecentRow` | `key: WorkspaceKey`, `path: PathBuf`, `name: SharedString` (with " (Workspace)"), `parent: SharedString` (`short_path`), `workspace: bool`. |
| `PaletteCommand` | `area` becomes `category`. `available` returns `Result<(), &'static str>`, where the error is the reason shown (R15). |
| `Row` | `kind` is removed and replaced by `icon` (session dot, file) and `tag: SharedString` ("recently opened", "recently used", "folders & workspaces"). `detail` holds the "session · folder · agent" or "folder · path" text. |
| `Shell.nav` (new) | `nav::History`, per window (R17). |

## State transitions

```text
closed --Ctrl P / click box--> open(Files, "")       : mode rows + recent sessions and files
closed --Ctrl Shift P--------> open(Commands, ">")   : recent commands first, then all
closed --Ctrl Shift O--------> open(Files, "@")      : active editor's symbols
closed --Ctrl R--------------> open(Recent, "")      : recent folders and workspaces
closed --Ctrl K--------------> closed                (FR-010)
open(Files, "")  --type ">"-------------> open(Commands, ">")
open(Commands, ">") --Backspace----------> open(Files, "")
open(any) --footer button / opening key--> open(that mode, its prefix)
open(Files, "") --choose mode row--------> open(Files or Recent, its prefix)
open(Commands) --choose unavailable------> open(Commands) + warning (R15)
open(Recent) --×-------------------------> open(Recent) minus that row (forget_recent)
open --Esc / click outside----------------> closed, focus restored
open --Enter / click-----------------------> closed, then: open item / run command / search text /
                                             open recent here (after unsaved check) or in a new window

history: visit → at = end | back → at moves to the previous live place | forward → the next live place
```
