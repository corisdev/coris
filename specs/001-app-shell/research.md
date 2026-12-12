# Research: Workspace, Files tab and layered settings

Decisions taken while planning `001-app-shell`. Each has the decision, why, and what else was
considered.

## R1. The Files tree is a flattened list drawn with `uniform_list`

**Decision**: `coris_project::FileTree` keeps, per folder, the children read so far and the set of
expanded directories, and produces the visible rows as a flat `Vec<TreeRow>` (depth, name, kind,
ignored, expanded). `coris_ui` draws the rows of all folders with GPUI's `uniform_list`, so only
the rows on screen are laid out (SC-002). Rows keep the sizes and insets of `003-main-shell`
(`ROW_HEIGHT` 26, `TREE_DIR_INSET`, `TREE_FILE_INSET`, `TREE_INDENT`).

**Rationale**: Every row has the same height, which is exactly what `uniform_list` needs. Keeping
the flattening in the core crate makes expansion, sorting and the ignored filter unit-testable
without a window (constitution I, II).

**Alternatives considered**: `gpui-component`'s `tree` (built on `gpui-base::TreeState`): it owns
the expansion state and draws `ListItem`s with its own styling, so matching the design's rows and
keeping the state in a core crate would mean fighting it. A plain `div` per row: lays out every
row of a 10,000-entry directory.

## R2. A directory is read only when expanded, on the background executor

**Decision**: `FileTree::expand(dir)` marks the directory expanded and returns whether its
children must be read; `coris_ui` then calls `coris_project::read_dir` on
`cx.background_spawn` and hands the result back with `FileTree::set_children`. Children are
sorted directories first, then files and symlinks to files, each group by name
case-insensitively (ties broken by the exact name). Root folders read their top level at open.

**Rationale**: FR-005 and the 10,000-entry edge case: collapsed directories cost nothing, and a
slow disk never blocks a frame. Case-insensitive order is what macOS Finder and VS Code show.

**Alternatives considered**: Walking the whole folder at open (`ignore::WalkBuilder`): slow on
100,000 files (SC-001) and wasted on directories never opened.

## R3. Ignore rules: `ignore::gitignore` matchers per directory, cached

**Decision**: `coris_project::IgnoreRules` builds one `ignore::gitignore::Gitignore` per directory
that has a `.gitignore`, lazily, plus one for `.git/info/exclude` and one from the user's global
excludes file (`GitignoreBuilder::build_global`). An entry is ignored when the deepest matcher
that has an opinion says ignored (a `!` whitelist in a deeper file wins). The cache entry of a
directory is dropped when its `.gitignore` changes (R5). `.git` itself is never listed. Rules
apply whether or not the folder is a git repository (spec Assumptions: ignore files alone).

**Rationale**: FR-006 needs to know *that* an entry is ignored, not only skip it, because "Hide
ignored files" off shows ignored entries in `muted`. `ignore::WalkBuilder` skips ignored entries
and does not report them. The `ignore` crate is the one `docs/ARCHITECTURE.md` names (0.4) and
implements gitignore semantics exactly.

**Alternatives considered**: Asking `git2` (`Repository::is_path_ignored`): needs a repository,
which a plain folder may not be, and the spec keeps ignore state independent of git.
`git check-ignore`: starts a process (SC-005).

## R4. Symlinks are listed, expandable, and never followed into a cycle

**Decision**: `read_dir` reports a symlink with `EntryKind::Symlink` and the kind of its target
(`File`, `Directory`, or none when broken). A symlink to a directory expands like a directory.
`FileTree` keeps the canonical path of every expanded directory; a symlink whose canonical target
is the canonical path of one of its ancestors is shown but does not expand (its arrow is `▸` in
`subtle`). The watcher never follows symlinks.

**Rationale**: Spec edge case "Symlinks, including cycles". Comparing canonical paths with the
chain of ancestors catches every cycle the user can reach by expanding, without walking.

**Alternatives considered**: Never expanding symlinked directories: hides legitimate layouts
(monorepos linking packages). Expanding with a depth limit: still shows the cycle.

## R5. The watcher watches what is shown, not the whole folder

**Decision**: `coris_project::Watcher` wraps `notify` 9's `RecommendedWatcher` (FSEvents on
macOS, inotify on Linux) and watches, non-recursively and with a reference count per directory (two nested workspace roots may
watch the same directory; it stays watched until both release it), each workspace root, each expanded
directory, and `<repo>/.git` for git repositories (index and HEAD). It turns `notify` events into
`DirChanged(dir)` for the directory that contains the changed path, coalesced so each directory
is reported at most once per 100 ms. The UI re-reads that directory and merges the result into
`FileTree` by name, which keeps the expansion and selection of entries that still exist. A
`.gitignore` change also drops that directory's matcher (R3) and re-filters the rows under it.
Events are delivered to a callback the caller passes in; `coris_ui` forwards them into a
`futures` unbounded channel read by a task on the window.

**Rationale**: FR-007 and SC-003 (1 s), the large-burst edge case (100 ms coalescing), and
inotify's per-directory cost: watching only what is visible stays far under the default
`max_user_watches` on a 100,000-file project. Re-reading the directory instead of interpreting
create, rename and remove events individually handles rename pairs, editors' atomic saves and
dropped events the same way, and is correct by construction. A callback keeps async runtimes out
of the core crate.

**Alternatives considered**: Recursive watches on each root: one inotify watch per directory of
the whole project, and floods of events from `target/` during a build. `notify-debouncer-full`:
an extra crate for a 100 ms coalescing loop of a few lines.

## R6. Settings: TOML tables merged per key, then deserialized

**Decision**: Each layer is read into a generic `toml::Table` (the workspace layer, JSON inside
the workspace file, is converted through `serde`). Layers are merged key by key, recursively for
tables, the more specific layer winning; keys listed as user-only are removed from the workspace
and folder layers before merging. The merged table is deserialized into the typed `Settings`
(missing keys take their defaults). A file that fails to parse keeps the layer's last valid table
and records the error with its file, line and column (`toml::de::Error::span`,
`serde_json::Error::line`/`column`).

**Rationale**: FR-010, FR-011 and scenario 5 of User Story 4. Merging untyped tables is the only
way to tell "set to the default" from "not set" in a layer; the typed struct stays the one place
that defines keys and defaults.

**Alternatives considered**: Every field `Option<T>` in a "partial" twin of `Settings`: doubles
the schema and every new setting. Merging typed structs field by field with a macro: more code
for the same result.

## R7. Writing one value: `toml_edit` for TOML files, `serde_json` for the workspace file

**Decision**: `SettingsStore::write(scope, key, value)` edits the TOML file of the user or folder
layer with `toml_edit` (keeps comments, order and formatting of the other keys) and creates the
file and its directory if missing. For the workspace layer it reads the workspace file as a
`serde_json::Value`, sets the key under `settings`, and writes it back pretty-printed with keys in
their original order (`serde_json` feature `preserve_order`). Writes go through a temporary file
in the same directory and a rename. The watcher's echo of Coris's own write is recognised by
content and does not reload twice.

**Rationale**: FR-012. `toml_edit` (0.25) is the format-preserving TOML editor from the same project as `toml`;
it is the standard way to change one key and keep comments. JSON has no comments to keep, so `serde_json` is enough.

**Alternatives considered**: Re-serializing the whole typed `Settings`: writes every default into
the user's file and drops comments.

## R8. Settings keys introduced here

**Decision**: `coris_settings` gains `files.hide_ignored` (bool, default `true`, any layer) and
`startup.open` (`"last"` or `"welcome"`, default `"last"`, user only), and the user-only key list.
Other keys of `014-settings-general` and `015-settings-permissions` are added by those specs'
Part B. Trusted folders are *not* a settings key (R10).

**Rationale**: These are the only keys this feature's behavior reads (Files, startup). The user-only
mechanism is needed now so 014 can add its keys to the list.

## R9. Recent workspaces and layouts in one SQLite file

**Decision**: `coris_workspace::StateStore` opens `<user data>/state.sqlite3` with `rusqlite` 0.44
(feature `bundled`, so no system SQLite is needed) and keeps three tables: `recent`, `layout` and
`trusted_folder` (contracts/storage.md). The schema version is in `PRAGMA user_version`; a newer
version than the code knows is opened read-only and the user is told. Layout is a JSON column so
later specs (`011-split-view`) add fields without a migration. Opening failures (locked, corrupt)
fall back to an in-memory database so the window still works, with a banner.

User data directory: `$XDG_DATA_HOME/coris` or `~/.local/share/coris` on Linux,
`~/Library/Application Support/Coris` on macOS, computed from environment variables in a few
lines; user settings stay at `$XDG_CONFIG_HOME/coris/settings.toml` or
`~/.config/coris/settings.toml` on both platforms (`docs/ARCHITECTURE.md`).

**Rationale**: `docs/ARCHITECTURE.md` puts recent workspaces and layout in SQLite in the user data
directory so the workspace file can be committed. One file, one connection.

**Alternatives considered**: JSON files per workspace: no atomic update of the recent list from
two windows later. The `dirs` crate: two paths do not justify a dependency (constitution VI).

## R10. Trusted folders live in user data, not in settings files

**Decision**: `StateStore` keeps trusted folders as canonical paths (`trusted_folder` table).
`is_trusted(path)` is true for a trusted folder and anything under it. `004-git-panel` T054 and
`015-settings-permissions` Part B use this API.

**Rationale**: Spec FR-013 and constitution III: a folder's own `.coris/settings.toml` or a
committed workspace file must never be able to declare itself trusted, so trust cannot be a
setting in any layer a repository controls. Keeping it out of the user settings file too means a
copied dotfile does not silently trust paths on a new machine.

**Alternatives considered**: A user-only settings key: safe from repositories, but synced or
copied with dotfiles, which trusts folders the user never looked at on that machine.

## R11. How a workspace is opened in this feature

**Decision**: `coris [path]`: a directory opens as a single-folder workspace, a
`.coris-workspace` file as that workspace. With no argument, `startup.open = "last"` reopens the
most recent workspace; otherwise (or when there is none, or it fails) the window shows an empty
workspace: Files lists only "+ Add folder to workspace". The title bar chip opens the workspace
menu (spec Clarifications), built with `gpui-component`'s `DropdownMenu` and styled like the
dropdowns of `Menus.dc.html`; its folder and file pickers are `cx.prompt_for_paths` and
`cx.prompt_for_new_path`. The argument is read with `std::env::args_os` in `crates/coris`; no
argument parser crate.

**Rationale**: The milestone's "done when" needs a way to open a folder before `009-welcome`
Part B. When Welcome lands, the empty workspace case becomes the Welcome screen.

**Alternatives considered**: Building Welcome here: it is its own spec with its own design; this
feature provides the calls it needs.

## R12. Messages: toast through `gpui-component`, window banner local

**Decision**: The duplicate-folder message is a toast through `WindowExt::push_notification`. The
settings parse error and the state database fallback are a window banner under the title bar
(`Notifications.dc.html`), drawn by a small `banner.rs` in `coris_ui` unless `013-dialogs` lands
first, the same arrangement `004-git-panel` used for its dialogs.

**Rationale**: Scenario 6 of User Story 2 and scenario 4 of User Story 4 name the toast and the
window banner of `013-dialogs`.

## R13. Git status letters in Files read through `coris_git`, without running anything

**Decision**: For each folder inside a git repository, `coris_ui` reads `GitRepository::status`
(libgit2, no process, no hooks) on the background executor at open and after a `DirChanged` in
that folder or its `.git` directory, maps each path from the repository root to the project root (a project may be a subfolder of a
larger repository; only files under the project are kept), and draws the letter and color of
`003-main-shell`.
This uses only reads, so it does not wait for the trust check of `004-git-panel` FR-019.

**Rationale**: Scenario 6 of User Story 1; the rows already draw letters with sample data.
Constitution III holds because status reads run no repository code.

## R14. `coris_project::FileSystem` trait is removed

**Decision**: The unused `FileSystem` trait is replaced by the concrete functions and types of
contracts/core-api.md; tests use temporary directories (`tempfile`). `read_to_string` and `write`
come back with the editor (M2) when it needs them.

**Rationale**: Constitution VI: the trait has no implementation and no second use. Real
directories in tests also cover permissions, symlinks and the watcher, which an in-memory fake
would not.
