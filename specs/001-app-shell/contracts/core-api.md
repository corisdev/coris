# Contract: core crate API

The public API that `coris_ui`, and later `009-welcome`, `007`/`014`–`017` (Settings),
`004-git-panel` (watcher, trust) and `011-split-view` (layout) call. Signatures are indicative;
names and behavior are the contract. No GPUI, `notify`, `ignore` or `rusqlite` type appears in
them (constitution I, V). All paths are `std::path` types.

## `coris_project`

```rust
pub fn read_dir(root: &Path, dir: &Path, rules: &IgnoreRules) -> Result<Vec<Entry>, ProjectError>;

pub struct IgnoreRules { /* per-folder cache */ }
impl IgnoreRules {
    pub fn new(root: &Path) -> Self;               // reads nothing until asked
    pub fn is_ignored(&self, rel: &Path, is_dir: bool) -> bool;
    pub fn invalidate(&self, rel_dir: &Path);       // after a .gitignore change
}

pub struct FileTree { /* see data-model.md */ }
impl FileTree {
    pub fn new(root: PathBuf) -> Self;              // root expanded, Unread
    /// Marks `dir` expanded; true when its children must be read now.
    pub fn expand(&mut self, dir: &Path) -> bool;
    pub fn collapse(&mut self, dir: &Path);
    pub fn toggle(&mut self, dir: &Path) -> bool;   // same return as expand
    pub fn set_children(&mut self, dir: &Path, result: Result<Vec<Entry>, ProjectError>);
    /// Directories to re-read after a DirChanged; only those currently expanded.
    pub fn changed(&mut self, abs_dir: &Path) -> Option<PathBuf>;
    pub fn expanded_dirs(&self) -> impl Iterator<Item = &Path>;
    pub fn rows(&self, hide_ignored: bool) -> Vec<TreeRow>;
}

pub enum FsEvent { DirChanged(PathBuf), Error(String) }

pub struct Watcher { /* owns the notify watcher and the coalescing thread */ }
impl Watcher {
    pub fn new(on_event: impl Fn(FsEvent) + Send + 'static) -> Result<Self, ProjectError>;
    pub fn watch_dir(&mut self, abs_dir: &Path) -> Result<(), ProjectError>;   // non-recursive, reference counted
    pub fn unwatch_dir(&mut self, abs_dir: &Path);                              // stops at count zero
}

pub enum ProjectError {
    Io { path: PathBuf, source: std::io::Error },
    OutsideProject(PathBuf),
    Watch(String),
}
```

Guarantees:

- `read_dir` follows no symlink beyond reading its target's kind, runs no process, and returns
  entries in the order of data-model.md `Entry`.
- `Watcher` reports each directory at most once per 100 ms, and within 1 s of a change.
- `FileTree::rows` is a pure function of the tree's state and `hide_ignored`.

## `coris_workspace`

```rust
impl Workspace {
    pub fn single(folder: PathBuf) -> Self;
    pub fn open_file(path: &Path) -> Result<Self, WorkspaceError>;   // missing folders: available = false
    pub fn save_as(&mut self, path: &Path) -> Result<(), WorkspaceError>;
    pub fn add_folder(&mut self, folder: PathBuf) -> Result<ProjectId, WorkspaceError>;
    pub fn remove_folder(&mut self, id: ProjectId) -> Option<Project>;
    pub fn key(&self) -> Option<WorkspaceKey>;                       // None while empty and unsaved
}

pub enum WorkspaceError {
    DuplicateFolder(PathBuf),
    NotAFolder(PathBuf),
    Io { path: PathBuf, source: std::io::Error },
    Parse { path: PathBuf, line: usize, column: usize, message: String },
}

pub fn user_data_dir() -> PathBuf;     // research R9
pub fn user_config_dir() -> PathBuf;   // research R9

pub struct StateStore { /* rusqlite connection */ }
impl StateStore {
    pub fn open(dir: &Path) -> Result<Self, StateError>;
    pub fn in_memory() -> Self;
    pub fn touch_recent(&self, entry: &RecentWorkspace) -> Result<(), StateError>;
    pub fn recent(&self, limit: usize) -> Result<Vec<RecentWorkspace>, StateError>;
    pub fn forget_recent(&self, key: &WorkspaceKey) -> Result<(), StateError>;
    pub fn load_layout(&self, key: &WorkspaceKey) -> Result<Option<Layout>, StateError>;
    pub fn save_layout(&self, key: &WorkspaceKey, layout: &Layout) -> Result<(), StateError>;
    pub fn is_trusted(&self, path: &Path) -> Result<bool, StateError>;
    pub fn set_trusted(&self, folder: &Path, trusted: bool) -> Result<(), StateError>;
    pub fn trusted_folders(&self) -> Result<Vec<PathBuf>, StateError>;
}
```

Guarantees:

- Opening a workspace file or folder reads files only; it runs nothing (FR-008, SC-005).
- `add_folder` compares canonical paths; a nested folder is allowed.
- `save_as` writes through a temporary file and a rename.
- `is_trusted` is true for a trusted folder and every path under it.

## `coris_settings`

```rust
pub struct SettingsStore { /* layers, see data-model.md */ }
impl SettingsStore {
    pub fn new(user_file: PathBuf) -> Self;
    pub fn set_workspace(&mut self, file: Option<PathBuf>, table: toml::Table);
    pub fn add_project(&mut self, root: &Path);        // reads <root>/.coris/settings.toml
    pub fn remove_project(&mut self, root: &Path);
    /// Re-reads the layer stored at `path`; true when resolved values may have changed.
    pub fn reload(&mut self, path: &Path) -> bool;
    pub fn resolve(&self, project: Option<&Path>) -> Settings;  // None: user + workspace
    pub fn write(&mut self, scope: Scope, key: &str, value: toml::Value) -> Result<PathBuf, SettingsError>;
    pub fn errors(&self) -> Vec<&LayerError>;
    pub fn watched_files(&self) -> Vec<PathBuf>;
}

pub enum Scope<'a> { User, Workspace, Project(&'a Path) }
pub const USER_ONLY: &[&str];
```

Guarantees:

- A layer whose file fails to parse keeps its last valid table (FR-011).
- `write` changes only the named key of the named file and keeps comments in TOML files
  (FR-012); writing a user-only key to another scope is `SettingsError::UserOnly`.
- `toml` types appear in this API: `toml` is Coris's own settings format, not an external
  protocol (constitution V does not apply).
