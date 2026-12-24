# Data model: Workspace, Files tab and layered settings

Types are grouped by the crate that owns them. Public signatures are in
[contracts/core-api.md](./contracts/core-api.md); on-disk formats in
[contracts/storage.md](./contracts/storage.md).

## `coris_project`

### Entry

One child of a directory, as `read_dir` returns it.

| Field | Type | Notes |
|---|---|---|
| `name` | `OsString` | File name; display uses its lossy UTF-8 form. |
| `kind` | `EntryKind` | `File`, `Directory` or `Symlink`. |
| `target` | `Option<EntryKind>` | For a symlink, the kind of its target; `None` when broken. Always `None` for others. |
| `ignored` | `bool` | Matched by ignore rules (research R3). |

Rules: `.git` is never returned. Order: directories (and symlinks to directories) first, then the
rest, each by name case-insensitively, ties by exact name (R2).

### DirState

What `FileTree` knows about one directory.

| State | Meaning | Rows shown |
|---|---|---|
| `Unread` | Never read | none |
| `Loading` | Read in flight | none (the previous children, if any, stay until the new list arrives) |
| `Loaded(Vec<Entry>)` | Children known | children |
| `Unreadable` | Read failed (permissions) | one row "Cannot read" in `muted` |

Transitions: `Unread → Loading` on expand; `Loading → Loaded | Unreadable` on `set_children`;
`Loaded → Loading` on `DirChanged`; any → `Unread` when the directory itself disappears.

### FileTree

The tree of one folder.

| Field | Type | Notes |
|---|---|---|
| `root` | `PathBuf` | Absolute folder path. |
| `dirs` | `HashMap<PathBuf, DirState>` | Keyed by path relative to `root`; `""` is the root. |
| `expanded` | `BTreeSet<PathBuf>` | Relative paths of expanded directories; the root counts. |
| `canonical` | `HashMap<PathBuf, PathBuf>` | Canonical path of each expanded directory, for cycle checks (R4). |

Derived: `rows(hide_ignored) -> Vec<TreeRow>`, depth-first over expanded directories, ignored
entries left out when `hide_ignored`.

Merge rule on re-read (`set_children` for a `Loaded` directory): entries matched by name keep their
expanded state and their subtree; entries gone are dropped with their subtree and leave
`expanded`.

### TreeRow

One visible row below a root row.

| Field | Type | Notes |
|---|---|---|
| `path` | `PathBuf` | Relative to the folder root. |
| `depth` | `u16` | 1 for children of the root, as in `003-main-shell`'s `TreeRow`. |
| `name` | `SharedString`-ready `String` | |
| `kind` | `RowKind` | `Dir { expanded, cycle }`, `File`, `Message(&'static str)` ("Cannot read"). |
| `ignored` | `bool` | Shown in `muted` when hide is off. |

### IgnoreRules

Per folder: cached `Gitignore` matcher per directory that has a `.gitignore`, plus
`.git/info/exclude` and the global excludes file. `is_ignored(rel_path, is_dir) -> bool`.
`invalidate(dir)` drops a directory's matcher.

### Watcher and FsEvent

`FsEvent::DirChanged(PathBuf)`: absolute path of a directory whose children may have changed.
`FsEvent::Error(String)`: the watcher lost events (for example inotify overflow); the UI re-reads
every expanded directory.

## `coris_workspace`

### Workspace

| Field | Type | Notes |
|---|---|---|
| `file` | `Option<PathBuf>` | The `.coris-workspace` file, `None` for a single folder or an unsaved workspace. |
| `name` | `String` | File stem of `file`, else the first folder's name, else "Untitled". |
| `projects` | `Vec<Project>` | In order. |
| `settings` | `toml::Table` | The workspace layer as read from the file. |

Rules: no two projects with the same canonical root (`WorkspaceError::DuplicateFolder`); a root that
does not exist stays in the list with `available = false` (User Story 2, scenario 4). Removing a
project never touches the disk.

### Project

| Field | Type | Notes |
|---|---|---|
| `id` | `ProjectId` | Unique within the running window. |
| `root` | `PathBuf` | Absolute. |
| `name` | `String` | Display name from the file, else the folder name. Duplicate names are shown as is. |
| `available` | `bool` | Root exists and is a directory. |

### WorkspaceFile (`*.coris-workspace`)

Unchanged shape (`folders`, `settings`). Saving writes a folder's path relative to the file's
directory when the folder is under it, absolute otherwise; a `name` only when it differs from the
folder name.

### WorkspaceKey

Identifies a workspace across runs, for `recent` and `layout`: the canonical path of the workspace
file, or of the folder for a single-folder workspace, prefixed `file:` or `folder:`.

### RecentWorkspace

| Field | Type |
|---|---|
| `key` | `WorkspaceKey` |
| `path` | `PathBuf` |
| `name` | `String` |
| `folder_count` | `u32` |
| `opened_at` | `i64` (Unix seconds) |

Newest first; at most 20 kept.

### Layout

Serialized as JSON in the `layout` table. Unknown fields are kept when rewriting (later specs add
fields).

| Field | Type | Notes |
|---|---|---|
| `right_tab` | `"files" \| "changes" \| "search"` | |
| `expanded` | `Vec<(String, PathBuf)>` | (folder root, relative directory); the folder root itself is `""`. |
| `selected` | `Option<(String, PathBuf)>` | |

Restoring drops entries whose path no longer exists (User Story 3, scenario 2).

### StateStore

One `rusqlite::Connection` to `<user data>/state.sqlite3`, or an in-memory one after a failure.
Owns `recent`, `layout` and `trusted_folder` (contracts/storage.md).

## `coris_settings`

### Settings (typed, resolved)

Existing `lsp` section, plus:

| Key | Type | Default | Scope |
|---|---|---|---|
| `files.hide_ignored` | bool | `false` | any |
| `startup.open` | `"last" \| "welcome"` | `"last"` | user only |

`USER_ONLY: &[&str]` lists dotted keys (and section prefixes) that only the user layer may set;
`014-settings-general` extends it.

### Layer

| Field | Type | Notes |
|---|---|---|
| `scope` | `SettingsScope` | `User`, `Workspace`, `Project`. |
| `path` | `PathBuf` | File it was read from (the workspace file for `Workspace`). |
| `table` | `toml::Table` | Last valid content; empty when the file is missing. |
| `error` | `Option<LayerError>` | Last parse error: path, line, column, message. Cleared by a valid read. |

### SettingsStore

Holds the user layer, the workspace layer and one layer per project. `resolve(project) -> Settings`
merges user → workspace → that project, after removing user-only keys from the last two (R6).
`reload(path)` re-reads the layer for that file. `write(scope, key, value)` edits one key (R7).
`errors()` lists layers with a parse error, for the banner.
