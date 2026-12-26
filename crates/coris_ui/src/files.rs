//! The Explorer view of the right sidebar (`specs/001-app-shell`): every
//! folder of the workspace as a root row with its tree below, and the title
//! row's New File, New Folder, Refresh and Collapse actions, and the context
//! menu a right-click opens on a row or on the empty space below the tree.
//!
//! The panel is a view over `coris_project::FileTree`, one per folder. A
//! directory is read on the background executor when it is first expanded,
//! and again when the watcher reports a change in it. The rows of all
//! folders are drawn in one `uniform_list`, so a directory of 10,000 entries
//! costs the rows on screen only.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use coris_git::{ChangeKind, FileChange, GitRepository, Repository as _, status_letter};
use coris_project::{
    Entry, FileTree, FsEvent, IgnoreRules, NewEntry, RowKind, TreeRow, Watcher, create_entry,
    lone_dirs, read_dir, rename_entry,
};
use coris_settings::SettingsStore;
use coris_workspace::{Layout, Project, ProjectId, Workspace};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, ClipboardItem, Context, ElementId, Entity,
    EventEmitter, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window, anchored, deferred, div, uniform_list,
};

use crate::git_panel::{kind_color, unique_names};
use crate::icons::{self, Codicon};
use crate::theme::{self, color, size};
use crate::widgets::dot;
use crate::{sidebar, workspace_menu};

/// The Watcher is shared with the shell, which watches the settings files.
pub type SharedWatcher = Rc<RefCell<Watcher>>;

/// What the panel asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// "Add Folder to Workspace…" was chosen in the context menu.
    AddFolder,
    /// "Remove Folder from Workspace" was chosen on a folder's root row.
    RemoveFolder(ProjectId),
    /// "Show What This Folder Brings…" was chosen there.
    ShowContents(PathBuf),
    /// "Open to the Side" on a file.
    OpenToSide(PathBuf),
    /// "Reveal in Finder" (Linux: "Open Containing Folder") on an entry.
    Reveal(PathBuf),
    /// "Open in Integrated Terminal": a terminal starting in this folder.
    Terminal(PathBuf),
    /// "Find in Folder…" on a folder: `rel` inside the folder `project`.
    FindInFolder { project: ProjectId, rel: PathBuf },
    /// "Delete" on an entry, to confirm: `rel` inside the folder at `root`.
    Delete { root: PathBuf, rel: PathBuf },
    /// An entry was renamed from one absolute path to another.
    Renamed { from: PathBuf, to: PathBuf },
    /// The user opened, closed or selected something: the layout changed.
    Changed,
    /// A file was double-clicked, or Enter was pressed on it.
    Open(PathBuf),
}

impl EventEmitter<FilesEvent> for FilesPanel {}

/// One folder of the workspace as the panel shows it.
struct ProjectView {
    id: ProjectId,
    name: String,
    root: PathBuf,
    available: bool,
    tree: FileTree,
    rules: Arc<IgnoreRules>,
    hide_ignored: bool,
    /// Git status letters by path relative to `root`.
    letters: HashMap<PathBuf, (char, ChangeKind)>,
    /// The change that colours each directory holding changed files.
    dir_changes: HashMap<PathBuf, ChangeKind>,
    /// The repository's `.git` directory, once known.
    git_dir: Option<PathBuf>,
    /// Absolute directories this folder holds a watch on.
    watched: BTreeSet<PathBuf>,
    started: bool,
    status_busy: bool,
    status_dirty: bool,
}

impl ProjectView {
    fn new(project: &Project) -> Self {
        Self {
            id: project.id,
            name: project.name.clone(),
            root: project.root.clone(),
            available: project.available,
            tree: FileTree::new(project.root.clone()),
            rules: Arc::new(IgnoreRules::new(&project.root)),
            hide_ignored: false,
            letters: HashMap::new(),
            dir_changes: HashMap::new(),
            git_dir: None,
            watched: BTreeSet::new(),
            started: false,
            status_busy: false,
            status_dirty: false,
        }
    }

    fn abs(&self, rel: &Path) -> PathBuf {
        if rel.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.root.join(rel)
        }
    }
}

/// The entries of `rel`, ignored as git tells it: the rules above the folder
/// count, and a tracked file never is. `rules` answer outside a repository.
fn read_entries(
    root: &Path,
    rel: &Path,
    rules: &IgnoreRules,
) -> Result<Vec<Entry>, coris_project::ProjectError> {
    let mut entries = read_dir(root, rel, rules)?;
    let _ = ignore_as_git(&root.join(rel), &mut entries);
    Ok(entries)
}

/// What reading a directory gives: its entries, and those of the directories
/// below it that share a row with their only child.
type Listing = (Vec<Entry>, Vec<(PathBuf, Vec<Entry>)>);

fn read_listing(
    root: &Path,
    rel: &Path,
    rules: &IgnoreRules,
) -> Result<Listing, coris_project::ProjectError> {
    let entries = read_entries(root, rel, rules)?;
    let lone = lone_dirs(root, rel, &entries)
        .into_iter()
        .filter_map(|dir| {
            let entries = read_entries(root, &dir, rules).ok()?;
            Some((dir, entries))
        })
        .collect();
    Ok((entries, lone))
}

/// `None`, and `entries` as they were, when `dir` is in no repository.
fn ignore_as_git(dir: &Path, entries: &mut [Entry]) -> Option<()> {
    let repo = GitRepository::open(dir).ok()?;
    let root = std::fs::canonicalize(repo.root()).ok()?;
    let rel = dir.strip_prefix(&root).ok()?;
    let rules = IgnoreRules::with_exclude(&root, &repo.exclude_file().ok()?);
    let paths: Vec<PathBuf> = entries.iter().map(|e| rel.join(&e.name)).collect();
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let tracked = repo.tracked(&paths).ok()?;
    for ((entry, path), tracked) in entries.iter_mut().zip(paths).zip(tracked) {
        entry.ignored = !tracked && rules.is_ignored(path, entry.is_dir());
    }
    Some(())
}

/// One line of the list: a folder's root row, one of its rows, or the
/// name field of New File / New Folder with its error, if any.
enum Line {
    Root(usize),
    Row(usize, TreeRow),
    NewEntry { depth: usize },
    NewEntryError { depth: usize },
}

/// The name field of New File / New Folder, shown at the top of `parent`,
/// or of Rename, shown in place of the entry's row.
struct NewEntryField {
    project: ProjectId,
    parent: PathBuf,
    /// What is made, or what is renamed.
    kind: NewEntry,
    /// The entry being renamed, relative to the folder.
    rename: Option<PathBuf>,
    input: Entity<InputState>,
    error: Option<String>,
    _subscription: Subscription,
}

/// What a right-click opened the context menu on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MenuTarget {
    /// A row of a folder; `rel` empty is the folder's root row.
    Entry { project: ProjectId, rel: PathBuf },
    /// The empty space below the tree.
    Empty,
}

struct ContextMenu {
    target: MenuTarget,
    at: Point<Pixels>,
}

/// The items of the context menu, with VS Code's labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuItem {
    OpenToSide,
    NewFile,
    NewFolder,
    Reveal,
    Terminal,
    FindInFolder,
    CopyPath,
    CopyRelativePath,
    Rename,
    Delete,
    AddFolder,
    ShowContents,
    RemoveFolder,
}

impl MenuItem {
    fn label(self) -> &'static str {
        match self {
            MenuItem::OpenToSide => "Open to the Side",
            MenuItem::NewFile => "New File…",
            MenuItem::NewFolder => "New Folder…",
            MenuItem::Reveal if cfg!(target_os = "macos") => "Reveal in Finder",
            MenuItem::Reveal => "Open Containing Folder",
            MenuItem::Terminal => "Open in Integrated Terminal",
            MenuItem::FindInFolder => "Find in Folder…",
            MenuItem::CopyPath => "Copy Path",
            MenuItem::CopyRelativePath => "Copy Relative Path",
            MenuItem::Rename => "Rename…",
            MenuItem::Delete => "Delete",
            MenuItem::AddFolder => "Add Folder to Workspace…",
            MenuItem::ShowContents => "Show What This Folder Brings\u{2026}",
            MenuItem::RemoveFolder => "Remove Folder from Workspace",
        }
    }

    fn id(self) -> &'static str {
        match self {
            MenuItem::OpenToSide => "files-menu-open-to-side",
            MenuItem::NewFile => "files-menu-new-file",
            MenuItem::NewFolder => "files-menu-new-folder",
            MenuItem::Reveal => "files-menu-reveal",
            MenuItem::Terminal => "files-menu-terminal",
            MenuItem::FindInFolder => "files-menu-find-in-folder",
            MenuItem::CopyPath => "files-menu-copy-path",
            MenuItem::CopyRelativePath => "files-menu-copy-relative-path",
            MenuItem::Rename => "files-menu-rename",
            MenuItem::Delete => "files-menu-delete",
            MenuItem::AddFolder => "files-menu-add-folder",
            MenuItem::ShowContents => "files-menu-show-contents",
            MenuItem::RemoveFolder => "files-menu-remove-folder",
        }
    }
}

pub struct FilesPanel {
    projects: Vec<ProjectView>,
    selected: Option<(ProjectId, PathBuf)>,
    lines: Vec<Line>,
    watcher: Option<SharedWatcher>,
    pub(crate) focus: FocusHandle,
    /// The title row: the workspace's name.
    title: String,
    new_entry: Option<NewEntryField>,
    menu: Option<ContextMenu>,
    scroll: UniformListScrollHandle,
    /// The selection still to scroll into view once its directories are read.
    revealing: bool,
}

impl FilesPanel {
    pub fn new(
        workspace: &Workspace,
        settings: &SettingsStore,
        watcher: Option<SharedWatcher>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            projects: Vec::new(),
            selected: None,
            lines: Vec::new(),
            watcher,
            focus: cx.focus_handle(),
            title: String::new(),
            new_entry: None,
            menu: None,
            scroll: UniformListScrollHandle::new(),
            revealing: false,
        };
        panel.sync(workspace, settings, cx);
        panel
    }

    /// Follows a change of the workspace's folders. Folders that stay keep
    /// their tree; new ones are read; removed ones are released.
    pub fn sync(
        &mut self,
        workspace: &Workspace,
        settings: &SettingsStore,
        cx: &mut Context<Self>,
    ) {
        self.title = if workspace.file.is_some() || workspace.projects.len() > 1 {
            format!("{} (Workspace)", workspace.name())
        } else {
            workspace.name()
        };
        let names = unique_names(workspace.projects.iter().map(|p| p.name.as_str()));
        let mut old = std::mem::take(&mut self.projects);
        for (project, name) in workspace.projects.iter().zip(names) {
            let mut view = match old.iter().position(|v| v.id == project.id) {
                Some(at) => old.remove(at),
                None => ProjectView::new(project),
            };
            view.name = name;
            view.available = project.available;
            self.projects.push(view);
        }
        for view in old {
            self.release(view);
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|(id, _)| self.projects.iter().all(|v| v.id != *id))
        {
            self.selected = None;
        }
        self.apply_settings(settings, cx);
        for ix in 0..self.projects.len() {
            if self.projects[ix].available && !self.projects[ix].started {
                self.projects[ix].started = true;
                self.start(ix, cx);
            }
        }
        self.rebuild();
        cx.notify();
    }

    /// Takes the resolved settings of every folder (Hide ignored files).
    pub fn apply_settings(&mut self, settings: &SettingsStore, cx: &mut Context<Self>) {
        for view in &mut self.projects {
            view.hide_ignored = settings.resolve(Some(&view.root)).files.hide_ignored;
        }
        self.rebuild();
        cx.notify();
    }

    fn release(&mut self, view: ProjectView) {
        if let Some(watcher) = &self.watcher {
            let mut watcher = watcher.borrow_mut();
            for dir in &view.watched {
                watcher.unwatch_dir(dir);
            }
        }
    }

    fn start(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.projects[ix].tree.expand(Path::new("")) {
            self.read(ix, PathBuf::new(), cx);
        }
        self.sync_watches(ix);
        self.refresh_letters(ix, cx);
    }

    /// Reads `rel` of a folder on the background executor.
    fn read(&mut self, ix: usize, rel: PathBuf, cx: &mut Context<Self>) {
        let view = &self.projects[ix];
        let (id, root, rules) = (view.id, view.root.clone(), view.rules.clone());
        let task = {
            let rel = rel.clone();
            cx.background_executor()
                .spawn(async move { read_listing(&root, &rel, &rules) })
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.finish_read(id, &rel, result, cx))
                .ok();
        })
        .detach();
    }

    fn finish_read(
        &mut self,
        id: ProjectId,
        rel: &Path,
        result: Result<Listing, coris_project::ProjectError>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.projects.iter().position(|v| v.id == id) else {
            return;
        };
        let tree = &mut self.projects[ix].tree;
        let (result, lone) = match result {
            Ok((entries, lone)) => (Ok(entries), lone),
            Err(error) => (Err(error), Vec::new()),
        };
        tree.set_children(rel, result);
        // Closed in the meantime: nothing below it opens.
        if tree.is_expanded(rel) {
            for (dir, entries) in lone {
                if tree.expand(&dir) {
                    tree.set_children(&dir, Ok(entries));
                }
            }
        }
        self.sync_watches(ix);
        self.rebuild();
        cx.notify();
    }

    /// Watches exactly the directories of a folder that are open, and its
    /// `.git` directory.
    fn sync_watches(&mut self, ix: usize) {
        let Some(watcher) = self.watcher.clone() else {
            return;
        };
        let view = &mut self.projects[ix];
        let mut wanted: BTreeSet<PathBuf> =
            view.tree.expanded_dirs().map(|rel| view.abs(rel)).collect();
        wanted.extend(view.git_dir.clone());
        let mut watcher = watcher.borrow_mut();
        for dir in view.watched.difference(&wanted) {
            watcher.unwatch_dir(dir);
        }
        for dir in wanted.difference(&view.watched) {
            let _ = watcher.watch_dir(dir);
        }
        view.watched = wanted;
    }

    /// Reads the git status of a folder, if it is in a repository, to draw
    /// the letters of changed files. Reads only; nothing is run.
    fn refresh_letters(&mut self, ix: usize, cx: &mut Context<Self>) {
        let view = &mut self.projects[ix];
        if view.status_busy {
            view.status_dirty = true;
            return;
        }
        view.status_busy = true;
        view.status_dirty = false;
        let (id, root) = (view.id, view.root.clone());
        let task = cx.background_executor().spawn(async move {
            let repo = GitRepository::open(&root).ok()?;
            let status = repo.status().ok()?;
            Some((repo.root().to_path_buf(), status.changes))
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| this.finish_letters(id, found, cx))
                .ok();
        })
        .detach();
    }

    fn finish_letters(
        &mut self,
        id: ProjectId,
        found: Option<(PathBuf, Vec<FileChange>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.projects.iter().position(|v| v.id == id) else {
            return;
        };
        let view = &mut self.projects[ix];
        view.status_busy = false;
        match found {
            Some((repo_root, changes)) => {
                let repo_root = std::fs::canonicalize(&repo_root).unwrap_or(repo_root);
                view.letters = project_letters(&repo_root, &view.root, &changes);
                view.dir_changes = dir_changes(&view.letters);
                let git = repo_root.join(".git");
                view.git_dir = git.is_dir().then_some(git);
            }
            None => {
                view.letters.clear();
                view.dir_changes.clear();
                view.git_dir = None;
            }
        }
        let again = view.status_dirty;
        self.sync_watches(ix);
        if again {
            self.refresh_letters(ix, cx);
        }
        cx.notify();
    }

    /// A change on disk, from the watcher.
    pub fn on_fs_event(&mut self, event: FsEvent, cx: &mut Context<Self>) {
        match event {
            FsEvent::DirChanged(abs) => {
                for ix in 0..self.projects.len() {
                    let view = &self.projects[ix];
                    let Ok(rel) = abs.strip_prefix(&view.root).map(Path::to_path_buf) else {
                        if view.git_dir.as_deref() == Some(abs.as_path()) {
                            self.refresh_letters(ix, cx);
                        }
                        continue;
                    };
                    // An edited `.gitignore` applies to all that is below.
                    let dirs: Vec<PathBuf> = if view.rules.invalidate(&rel) {
                        let open = view.tree.expanded_dirs();
                        open.filter(|dir| dir.starts_with(&rel))
                            .map(|dir| view.abs(dir))
                            .collect()
                    } else {
                        vec![abs.clone()]
                    };
                    for dir in dirs {
                        if let Some(dir) = self.projects[ix].tree.changed(&dir) {
                            self.read(ix, dir, cx);
                        }
                    }
                    self.refresh_letters(ix, cx);
                }
            }
            FsEvent::Error(_) => {
                for ix in 0..self.projects.len() {
                    let root = self.projects[ix].root.clone();
                    let dirs: Vec<PathBuf> = self.projects[ix]
                        .tree
                        .expanded_dirs()
                        .map(Path::to_path_buf)
                        .collect();
                    for rel in dirs {
                        let abs = if rel.as_os_str().is_empty() {
                            root.clone()
                        } else {
                            root.join(&rel)
                        };
                        if let Some(dir) = self.projects[ix].tree.changed(&abs) {
                            self.projects[ix].rules.invalidate(&dir);
                            self.read(ix, dir, cx);
                        }
                    }
                    self.refresh_letters(ix, cx);
                }
            }
        }
        self.rebuild();
        cx.notify();
    }

    /// Expands or collapses a directory (`rel` empty: the folder itself).
    pub fn toggle(&mut self, ix: usize, rel: &Path, cx: &mut Context<Self>) {
        if self.projects[ix].tree.toggle(rel) {
            self.read(ix, rel.to_path_buf(), cx);
        }
        self.sync_watches(ix);
        self.rebuild();
        cx.emit(FilesEvent::Changed);
        cx.notify();
    }

    /// Opens the selected row when it is a file.
    pub fn open_selected(&mut self, cx: &mut Context<Self>) {
        if let Some((root, rel)) = self.selected() {
            let path = root.join(rel);
            if path.is_file() {
                cx.emit(FilesEvent::Open(path));
            }
        }
    }

    /// Opens the directories down to `path`, selects it and scrolls to it
    /// ("Reveal in Explorer"). False when no folder of the workspace holds it.
    pub fn reveal(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self
            .projects
            .iter()
            .enumerate()
            .filter(|(_, v)| path.starts_with(&v.root))
            .max_by_key(|(_, v)| v.root.components().count())
            .map(|(ix, _)| ix)
        else {
            return false;
        };
        let rel = path
            .strip_prefix(&self.projects[ix].root)
            .unwrap_or(path)
            .to_path_buf();
        let mut dir = PathBuf::new();
        let mut dirs = vec![dir.clone()];
        if let Some(parent) = rel.parent() {
            for part in parent.components() {
                dir.push(part);
                dirs.push(dir.clone());
            }
        }
        for dir in dirs {
            if self.projects[ix].tree.expand(&dir) {
                self.read(ix, dir, cx);
            }
        }
        self.sync_watches(ix);
        self.selected = Some((self.projects[ix].id, rel));
        self.revealing = true;
        self.rebuild();
        cx.emit(FilesEvent::Changed);
        cx.notify();
        true
    }

    pub fn select(&mut self, ix: usize, rel: &Path, cx: &mut Context<Self>) {
        self.selected = Some((self.projects[ix].id, rel.to_path_buf()));
        cx.emit(FilesEvent::Changed);
        cx.notify();
    }

    /// The git letter of the file `path`, as the Explorer shows it. The outer
    /// `None`: its folder is in no repository, or not in the window.
    pub(crate) fn letter(&self, path: &Path) -> Option<Option<(char, ChangeKind)>> {
        let views = self.projects.iter().filter(|v| v.git_dir.is_some());
        let of = views.filter_map(|v| Some((v, path.strip_prefix(&v.root).ok()?)));
        let (view, rel) = of.min_by_key(|(_, rel)| rel.components().count())?;
        Some(view.letters.get(rel).copied())
    }

    /// Test accessors.
    #[cfg(test)]
    pub(crate) fn letter_count(&self, name: &str) -> usize {
        self.projects
            .iter()
            .find(|v| v.name == name)
            .map_or(0, |v| v.letters.len())
    }

    #[cfg(test)]
    pub(crate) fn root_names(&self) -> Vec<String> {
        self.projects.iter().map(|v| v.name.clone()).collect()
    }

    /// Forgets every folder, before another workspace takes over.
    pub fn clear(&mut self) {
        for view in std::mem::take(&mut self.projects) {
            self.release(view);
        }
        self.selected = None;
        self.lines.clear();
    }

    pub fn selected(&self) -> Option<(&Path, &Path)> {
        let (id, rel) = self.selected.as_ref()?;
        let view = self.projects.iter().find(|v| v.id == *id)?;
        Some((&view.root, rel))
    }

    /// The open directories, the closed folders and the selection, for the
    /// saved layout.
    pub fn save_into(&self, layout: &mut Layout) {
        let root = |v: &ProjectView| v.root.to_string_lossy().into_owned();
        layout.expanded = self
            .projects
            .iter()
            .flat_map(|v| {
                v.tree
                    .expanded_dirs()
                    .filter(|rel| !rel.as_os_str().is_empty())
                    .map(move |rel| (root(v), rel.to_path_buf()))
            })
            .collect();
        layout.collapsed_folders = self
            .projects
            .iter()
            .filter(|v| !v.tree.is_expanded(Path::new("")))
            .map(root)
            .collect();
        layout.selected = self
            .selected()
            .map(|(root, rel)| (root.to_string_lossy().into_owned(), rel.to_path_buf()));
    }

    /// Opens and closes the folders and directories as a saved layout has
    /// them and selects its entry. What no longer exists is dropped.
    pub fn restore(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        for ix in 0..self.projects.len() {
            let root = self.projects[ix].root.clone();
            if layout
                .collapsed_folders
                .iter()
                .any(|r| Path::new(r) == root)
            {
                self.projects[ix].tree.collapse(Path::new(""));
            } else {
                for (_, rel) in layout.expanded.iter().filter(|(r, _)| Path::new(r) == root) {
                    if self.projects[ix].abs(rel).is_dir() && self.projects[ix].tree.expand(rel) {
                        self.read(ix, rel.clone(), cx);
                    }
                }
            }
            self.sync_watches(ix);
        }
        if let Some((root, rel)) = &layout.selected
            && let Some(view) = self.projects.iter().find(|v| v.root == Path::new(root))
            && view.abs(rel).exists()
        {
            self.selected = Some((view.id, rel.clone()));
        }
        self.rebuild();
        cx.notify();
    }

    fn rebuild(&mut self) {
        let mut lines = Vec::new();
        let field = self
            .new_entry
            .as_ref()
            .filter(|f| f.rename.is_none())
            .map(|f| (f.project, f.parent.clone(), f.error.is_some()));
        let renaming = self.new_entry.as_ref().and_then(|f| {
            let rel = f.rename.clone()?;
            Some((f.project, rel, f.error.is_some()))
        });
        for (ix, view) in self.projects.iter().enumerate() {
            lines.push(Line::Root(ix));
            if !view.available || !view.tree.is_expanded(Path::new("")) {
                continue;
            }
            let here = field
                .as_ref()
                .filter(|(id, _, _)| *id == view.id)
                .map(|(_, parent, error)| (parent.clone(), *error));
            let push_field = |lines: &mut Vec<Line>, depth: usize, error: bool| {
                lines.push(Line::NewEntry { depth });
                if error {
                    lines.push(Line::NewEntryError { depth });
                }
            };
            if let Some((parent, error)) = &here
                && parent.as_os_str().is_empty()
            {
                push_field(&mut lines, 1, *error);
            }
            for row in view.tree.rows(view.hide_ignored) {
                let opens_field = here.as_ref().is_some_and(|(parent, _)| {
                    !parent.as_os_str().is_empty()
                        && row.holds(parent)
                        && (*parent != row.path
                            || matches!(row.kind, RowKind::Dir { expanded: true, .. }))
                });
                let depth = usize::from(row.depth) + 1;
                if let Some((_, _, error)) = renaming
                    .as_ref()
                    .filter(|(id, rel, _)| *id == view.id && *rel == row.path)
                {
                    push_field(&mut lines, usize::from(row.depth), *error);
                    continue;
                }
                lines.push(Line::Row(ix, row));
                if opens_field && let Some((_, error)) = &here {
                    push_field(&mut lines, depth, *error);
                }
            }
        }
        self.lines = lines;
        if self.revealing
            && let Some((id, rel)) = &self.selected
            && let Some(at) = self.lines.iter().position(|line| {
                matches!(line, Line::Row(ix, row) if self.projects[*ix].id == *id && row.holds(rel))
            })
        {
            self.revealing = false;
            self.scroll.scroll_to_item(at, ScrollStrategy::Center);
        }
    }

    /// Refresh Explorer: every open directory and the git letters are read again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.on_fs_event(FsEvent::Error("refresh".into()), cx);
    }

    /// Collapse Folders in Explorer: every directory of every folder closes.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.projects.len() {
            self.projects[ix].tree.collapse(Path::new(""));
            self.sync_watches(ix);
        }
        self.rebuild();
        cx.emit(FilesEvent::Changed);
        cx.notify();
    }

    /// Where New File / New Folder puts its entry: `dir`, the selected
    /// folder, the folder of the selected file, or the first workspace
    /// folder.
    fn new_entry_target(&self, dir: Option<&Path>) -> Option<(usize, PathBuf)> {
        if let Some(dir) = dir {
            let holds = |v: &&ProjectView| v.available && dir.starts_with(&v.root);
            let view = self.projects.iter().filter(holds);
            let view = view.max_by_key(|v| v.root.components().count())?;
            let ix = self.projects.iter().position(|v| v.id == view.id)?;
            return Some((ix, dir.strip_prefix(&view.root).ok()?.to_path_buf()));
        }
        if let Some((id, rel)) = &self.selected
            && let Some(ix) = self.projects.iter().position(|v| v.id == *id)
        {
            let view = &self.projects[ix];
            let parent = if view.abs(rel).is_dir() {
                rel.clone()
            } else {
                rel.parent().map(Path::to_path_buf).unwrap_or_default()
            };
            return Some((ix, parent));
        }
        self.projects
            .iter()
            .position(|v| v.available)
            .map(|ix| (ix, PathBuf::new()))
    }

    /// Opens the name field of New File or New Folder, in `dir` or where the
    /// selection is.
    pub fn start_new_entry(
        &mut self,
        kind: NewEntry,
        dir: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((ix, parent)) = self.new_entry_target(dir) else {
            return;
        };
        self.open_field(ix, parent, kind, None, window, cx);
    }

    /// Opens the name field of Rename in place of `rel`'s row, holding its
    /// name with the part before the extension selected.
    fn start_rename(
        &mut self,
        ix: usize,
        rel: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = if self.projects[ix].abs(&rel).is_dir() {
            NewEntry::Folder
        } else {
            NewEntry::File
        };
        let name = rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        self.open_field(ix, parent, kind, Some(rel), window, cx);
        let stem = match name.rfind('.') {
            Some(at) if at > 0 && kind == NewEntry::File => at,
            _ => name.len(),
        };
        if let Some(field) = &self.new_entry {
            field.input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.set_selected_range(0..stem, cx);
            });
        }
    }

    fn open_field(
        &mut self,
        ix: usize,
        parent: PathBuf,
        kind: NewEntry,
        rename: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for dir in std::iter::once(Path::new("")).chain(parent.ancestors()) {
            if self.projects[ix].tree.expand(dir) {
                self.read(ix, dir.to_path_buf(), cx);
            }
        }
        self.sync_watches(ix);
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_new_entry(window, cx),
                InputEvent::Blur => this.cancel_new_entry(cx),
                InputEvent::Change => {
                    if let Some(field) = &mut this.new_entry
                        && field.error.take().is_some()
                    {
                        this.rebuild();
                        cx.notify();
                    }
                }
                InputEvent::Focus => {}
            },
        );
        input.update(cx, |state, cx| state.focus(window, cx));
        self.new_entry = Some(NewEntryField {
            project: self.projects[ix].id,
            parent,
            kind,
            rename,
            input,
            error: None,
            _subscription: subscription,
        });
        self.rebuild();
        cx.notify();
    }

    fn cancel_new_entry(&mut self, cx: &mut Context<Self>) {
        if self.new_entry.take().is_some() {
            self.rebuild();
            cx.notify();
        }
    }

    /// Creates the entry named in the field; a refused name keeps the field
    /// open with the reason under it.
    fn commit_new_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.new_entry else {
            return;
        };
        let Some(ix) = self.projects.iter().position(|v| v.id == field.project) else {
            return self.cancel_new_entry(cx);
        };
        let name = field.input.read(cx).value().to_string();
        let kind = field.kind;
        let parent = field.parent.clone();
        if let Some(rel) = field.rename.clone() {
            return self.commit_rename(ix, rel, &name, window, cx);
        }
        match create_entry(&self.projects[ix].root, &parent, &name, kind) {
            Ok(rel) => {
                self.new_entry = None;
                // A nested name creates folders the listings above do not
                // hold yet: every folder on the way opens and is read again.
                let dir = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                for at in dir.ancestors() {
                    self.projects[ix].tree.expand(at);
                    self.read(ix, at.to_path_buf(), cx);
                }
                self.sync_watches(ix);
                self.selected = Some((self.projects[ix].id, rel.clone()));
                window.focus(&self.focus, cx);
                if kind == NewEntry::File {
                    cx.emit(FilesEvent::Open(self.projects[ix].root.join(&rel)));
                }
                cx.emit(FilesEvent::Changed);
            }
            Err(error) => {
                if let Some(field) = &mut self.new_entry {
                    field.error = Some(error.to_string());
                }
            }
        }
        self.rebuild();
        cx.notify();
    }

    /// Renames the entry under the field; a refused name keeps the field
    /// open with the reason under it. The folders on both sides are read
    /// again and the renamed entry is selected.
    fn commit_rename(
        &mut self,
        ix: usize,
        rel: PathBuf,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.projects[ix].root.clone();
        match rename_entry(&root, &rel, name) {
            Ok(to) => {
                self.new_entry = None;
                let dirs =
                    [rel.parent(), to.parent()].map(|d| d.unwrap_or(Path::new("")).to_path_buf());
                for dir in dirs {
                    for at in dir.ancestors() {
                        self.projects[ix].tree.expand(at);
                    }
                    self.read(ix, dir, cx);
                }
                self.sync_watches(ix);
                self.selected = Some((self.projects[ix].id, to.clone()));
                window.focus(&self.focus, cx);
                if to != rel {
                    cx.emit(FilesEvent::Renamed {
                        from: root.join(&rel),
                        to: root.join(&to),
                    });
                }
                cx.emit(FilesEvent::Changed);
            }
            Err(error) => {
                if let Some(field) = &mut self.new_entry {
                    field.error = Some(error.to_string());
                }
            }
        }
        self.rebuild();
        cx.notify();
    }

    /// Opens the context menu at the pointer on `target`. A row is selected
    /// first, as VS Code does.
    fn open_menu(&mut self, target: MenuTarget, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let MenuTarget::Entry { project, rel } = &target {
            self.selected = Some((*project, rel.clone()));
        }
        self.menu = Some(ContextMenu { target, at });
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// The items of the menu on `target`, by group.
    fn menu_groups(&self, target: &MenuTarget) -> Vec<Vec<MenuItem>> {
        use MenuItem::*;
        let MenuTarget::Entry { project, rel } = target else {
            return vec![vec![NewFile, NewFolder], vec![AddFolder]];
        };
        let Some(view) = self.projects.iter().find(|v| v.id == *project) else {
            return Vec::new();
        };
        if rel.as_os_str().is_empty() {
            if !view.available {
                return vec![vec![CopyPath], vec![AddFolder, RemoveFolder]];
            }
            return vec![
                vec![NewFile, NewFolder, Reveal, Terminal, FindInFolder],
                vec![CopyPath],
                vec![ShowContents, AddFolder, RemoveFolder],
            ];
        }
        let first = if view.abs(rel).is_dir() {
            vec![NewFile, NewFolder, Reveal, Terminal, FindInFolder]
        } else {
            vec![OpenToSide, Reveal, Terminal]
        };
        vec![
            first,
            vec![CopyPath, CopyRelativePath],
            vec![Rename, Delete],
        ]
    }

    fn run_menu_item(
        &mut self,
        target: MenuTarget,
        item: MenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        cx.notify();
        let (ix, rel) = match target {
            MenuTarget::Entry { project, rel } => {
                match self.projects.iter().position(|v| v.id == project) {
                    Some(ix) => (ix, rel),
                    None => return,
                }
            }
            // The empty space: the selected entry's folder, else the first.
            MenuTarget::Empty => {
                let ix = self
                    .selected
                    .as_ref()
                    .and_then(|(id, _)| {
                        self.projects
                            .iter()
                            .position(|v| v.id == *id && v.available)
                    })
                    .or_else(|| self.projects.iter().position(|v| v.available));
                match (item, ix) {
                    (MenuItem::AddFolder, _) => return cx.emit(FilesEvent::AddFolder),
                    (_, Some(ix)) => (ix, PathBuf::new()),
                    (_, None) => return,
                }
            }
        };
        let view = &self.projects[ix];
        let (id, root, abs) = (view.id, view.root.clone(), view.abs(&rel));
        match item {
            MenuItem::NewFile | MenuItem::NewFolder => {
                let kind = if item == MenuItem::NewFile {
                    NewEntry::File
                } else {
                    NewEntry::Folder
                };
                self.open_field(ix, rel, kind, None, window, cx);
            }
            MenuItem::Rename => self.start_rename(ix, rel, window, cx),
            MenuItem::CopyPath => {
                cx.write_to_clipboard(ClipboardItem::new_string(abs.display().to_string()))
            }
            MenuItem::CopyRelativePath => {
                cx.write_to_clipboard(ClipboardItem::new_string(rel.display().to_string()))
            }
            MenuItem::OpenToSide => cx.emit(FilesEvent::OpenToSide(abs)),
            MenuItem::Reveal => cx.emit(FilesEvent::Reveal(abs)),
            MenuItem::Terminal => {
                let dir = if abs.is_dir() {
                    abs
                } else {
                    abs.parent().map_or(root, Path::to_path_buf)
                };
                cx.emit(FilesEvent::Terminal(dir));
            }
            MenuItem::FindInFolder => cx.emit(FilesEvent::FindInFolder { project: id, rel }),
            MenuItem::Delete => cx.emit(FilesEvent::Delete { root, rel }),
            MenuItem::AddFolder => cx.emit(FilesEvent::AddFolder),
            MenuItem::ShowContents => cx.emit(FilesEvent::ShowContents(root)),
            MenuItem::RemoveFolder => cx.emit(FilesEvent::RemoveFolder(id)),
        }
    }

    /// The context menu over the panel, at the pointer, with a backdrop
    /// that closes it.
    fn render_menu(&self, menu: &ContextMenu, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div()
            .id("files-context-menu")
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(theme::text(theme::TEXT_BASE))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)));
        // The last folder stays: a workspace is never left empty this way.
        let can_remove = self.projects.len() > 1;
        for (n, group) in self.menu_groups(&menu.target).into_iter().enumerate() {
            if n > 0 {
                list = list.child(workspace_menu::separator());
            }
            for item in group {
                let target = menu.target.clone();
                list = list.child(workspace_menu::item(
                    item.id(),
                    item.label(),
                    item != MenuItem::RemoveFolder || can_remove,
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run_menu_item(target.clone(), item, window, cx)
                    }),
                ));
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("files-context-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_menu(cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| this.close_menu(cx)),
                    )
                    .test_support(),
            )
            .child(deferred(
                anchored().position(menu.at).child(list.test_support()),
            ))
            .into_any_element()
    }

    fn render_line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match &self.lines[at] {
            Line::Root(ix) => self.render_root(*ix, cx),
            Line::Row(ix, tree_row) => self.render_row(*ix, tree_row, cx),
            Line::NewEntry { depth } => self.render_new_entry(*depth, cx),
            Line::NewEntryError { depth } => div()
                .id("files-new-entry-error")
                .min_h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_SM))
                .pl(size(sidebar::tree_inset(*depth) + theme::TREE_TWISTY_SIZE))
                .pr(size(theme::SPACE_10))
                .flex()
                .items_center()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::DANGER))
                .child(
                    self.new_entry
                        .as_ref()
                        .and_then(|f| f.error.clone())
                        .unwrap_or_default(),
                )
                .test_support()
                .into_any_element(),
        }
    }

    fn render_new_entry(&self, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(field) = &self.new_entry else {
            return div().into_any_element();
        };
        let icon = match field.kind {
            NewEntry::File => icons::file_icon(""),
            NewEntry::Folder => icons::folder_icon("", false),
        };
        let border = if field.error.is_some() {
            theme::DANGER
        } else {
            theme::PRIMARY
        };
        sidebar::tree_row(depth)
            .id(if field.rename.is_some() {
                "files-rename"
            } else {
                "files-new-entry"
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.cancel_new_entry(cx);
                }
            }))
            .child(sidebar::twisty(None))
            .child(icons::material(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE) - size(2.))
                    .flex()
                    .items_center()
                    .px(size(theme::SPACE_4))
                    .border_1()
                    .border_color(color(border))
                    .bg(color(theme::SUNKEN))
                    .child(
                        Input::new(&field.input)
                            .appearance(false)
                            .text_size(theme::text(theme::TEXT_BASE)),
                    ),
            )
            .test_support()
            .into_any_element()
    }

    fn render_root(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.projects[ix];
        let expanded = view.tree.is_expanded(Path::new(""));
        let project = view.id;
        let item = sidebar::tree_row(0)
            .id(id(format!("files-root-{}", view.name)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let target = MenuTarget::Entry {
                        project,
                        rel: PathBuf::new(),
                    };
                    this.open_menu(target, event.position, cx);
                }),
            )
            .hover(|style| style.bg(color(theme::ELEVATED)))
            .role(Role::TreeItem)
            .aria_label(view.name.clone())
            .child(sidebar::twisty(view.available.then_some(expanded)))
            .child(icons::material(icons::root_icon(&view.name, expanded)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(view.name.clone()),
            );
        if !view.available {
            return item
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Folder not found"),
                )
                .test_support()
                .into_any_element();
        }
        item.aria_expanded(expanded)
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(ix, Path::new(""), cx)),
            )
            .test_support()
            .into_any_element()
    }

    fn render_row(&self, ix: usize, tree_row: &TreeRow, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.projects[ix];
        let depth = usize::from(tree_row.depth);
        let key = tree_row.path.to_string_lossy().replace('\\', "/");
        let is_selected = self
            .selected
            .as_ref()
            .is_some_and(|(id, rel)| *id == view.id && tree_row.holds(rel));
        let path = tree_row.path.clone();
        let project = view.id;
        let menu_path = path.clone();
        let on_menu = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            let target = MenuTarget::Entry {
                project,
                rel: menu_path.clone(),
            };
            this.open_menu(target, event.position, cx);
        });
        let base = sidebar::tree_row(depth)
            .when(is_selected, |this| this.bg(color(theme::SELECTED)))
            .when(!is_selected, |this| {
                this.hover(|style| style.bg(color(theme::ELEVATED)))
            });
        match tree_row.kind {
            RowKind::Message => base
                .id(id(format!(
                    "files-msg-{}-{}",
                    view.name,
                    key.trim_end_matches("/.")
                )))
                .text_color(color(theme::MUTED))
                .child(sidebar::twisty(None))
                .child(tree_row.name.clone())
                .test_support()
                .into_any_element(),
            RowKind::Dir { expanded, cycle } => {
                let change = view.dir_changes.get(&tree_row.head).copied();
                let token = match change {
                    _ if cycle || tree_row.ignored => theme::SUBTLE,
                    Some(kind) => kind_color(kind),
                    None => theme::FOREGROUND,
                };
                base.id(id(format!("files-row-{}-{key}", view.name)))
                    .on_mouse_down(MouseButton::Right, on_menu)
                    .cursor_pointer()
                    .role(Role::TreeItem)
                    .aria_label(tree_row.name.clone())
                    .aria_expanded(expanded)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select(ix, &path, cx);
                        this.toggle(ix, &path, cx);
                    }))
                    .child(sidebar::twisty(Some(expanded)))
                    .child(icons::material(icons::folder_icon(
                        &tree_row
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                        expanded,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(token))
                            .child(tree_row.name.clone()),
                    )
                    .when_some(change, |this, kind| {
                        this.child(
                            dot(kind_color(kind), theme::DOT_SIZE_SMALL)
                                .opacity(theme::CHANGE_DOT_OPACITY)
                                .mr(size(theme::SPACE_2)),
                        )
                    })
                    .test_support()
                    .into_any_element()
            }
            RowKind::File => {
                let letter = view.letters.get(&tree_row.path).copied();
                let token = match letter {
                    Some((_, kind)) => kind_color(kind),
                    None if tree_row.ignored => theme::SUBTLE,
                    None => theme::FOREGROUND,
                };
                base.id(id(format!("files-row-{}-{key}", view.name)))
                    .on_mouse_down(MouseButton::Right, on_menu)
                    .cursor_pointer()
                    .role(Role::TreeItem)
                    .aria_label(tree_row.name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select(ix, &path, cx);
                        window.focus(&this.focus, cx);
                        // One click opens the file, as in the design.
                        this.open_selected(cx);
                    }))
                    .child(sidebar::twisty(None))
                    .child(icons::material(icons::file_icon(&tree_row.name)))
                    // Long names end in an ellipsis instead of pushing the letter out.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(token))
                            .child(tree_row.name.clone()),
                    )
                    .when_some(letter, |this, (letter, kind)| {
                        this.child(
                            div()
                                .flex_shrink_0()
                                .w(size(theme::SPACE_10))
                                .flex()
                                .justify_center()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(kind_color(kind)))
                                .child(letter.to_string()),
                        )
                    })
                    .test_support()
                    .into_any_element()
            }
        }
    }

    fn title_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            sidebar::action("files-new-file", "New File...", Codicon::NewFile)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.start_new_entry(NewEntry::File, None, window, cx)
                }))
                .test_support()
                .into_any_element(),
            sidebar::action("files-new-folder", "New Folder...", Codicon::NewFolder)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.start_new_entry(NewEntry::Folder, None, window, cx)
                }))
                .test_support()
                .into_any_element(),
            sidebar::action("files-refresh", "Refresh Explorer", Codicon::Refresh)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)))
                .test_support()
                .into_any_element(),
            sidebar::action(
                "files-collapse",
                "Collapse Folders in Explorer",
                Codicon::CollapseAll,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.collapse_all(cx)))
            .test_support()
            .into_any_element(),
        ]
    }
}

/// The change that colours a directory: the most pressing change below it
/// (a conflict or modification, then a deletion, then an addition), as
/// VS Code colours folders.
fn dir_changes(letters: &HashMap<PathBuf, (char, ChangeKind)>) -> HashMap<PathBuf, ChangeKind> {
    let rank = |kind: ChangeKind| match kind {
        ChangeKind::Conflicted => 3,
        ChangeKind::Modified => 2,
        ChangeKind::Deleted => 1,
        _ => 0,
    };
    let mut dirs: HashMap<PathBuf, ChangeKind> = HashMap::new();
    for (path, (_, kind)) in letters {
        for dir in path.ancestors().skip(1) {
            if dir.as_os_str().is_empty() {
                break;
            }
            let entry = dirs.entry(dir.to_path_buf()).or_insert(*kind);
            if rank(*kind) > rank(*entry) {
                *entry = *kind;
            }
        }
    }
    dirs
}

/// Git status letters of the files of one folder, by path relative to the
/// folder. `repo_root` is the repository's working directory, which may be
/// above the folder.
fn project_letters(
    repo_root: &Path,
    project_root: &Path,
    changes: &[FileChange],
) -> HashMap<PathBuf, (char, ChangeKind)> {
    let prefix = project_root
        .strip_prefix(repo_root)
        .unwrap_or(Path::new(""));
    let mut letters = HashMap::new();
    for change in changes {
        if let Ok(rel) = change.path.strip_prefix(prefix) {
            letters
                .entry(rel.to_path_buf())
                .or_insert((status_letter(change.kind), change.kind));
        }
    }
    letters
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

impl Render for FilesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = self.title_actions(cx);
        div()
            .id("files-view")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" && this.new_entry.is_none() {
                    this.open_selected(cx);
                }
            }))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(sidebar::title_row(self.title.clone(), actions))
            .child(
                uniform_list(
                    "files-list",
                    self.lines.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        range.map(|at| this.render_line(at, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                // Rows stop the event: what reaches the list is the empty
                // space below the tree.
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.open_menu(MenuTarget::Empty, event.position, cx)
                    }),
                )
                .flex_1()
                .min_h_0()
                .test_support(),
            )
            .when_some(self.menu.as_ref(), |this, menu| {
                this.child(self.render_menu(menu, cx))
            })
            .test_support()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_workspace::Workspace;
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, Pixels, TestAppContext, WindowHandle};

    use super::*;
    use crate::startup::Boot;
    use crate::tests::open_boot;
    use crate::{
        Shell,
        git_panel::tests::{click, present, with},
    };

    pub(crate) struct Opened {
        pub window: WindowHandle<Root>,
        pub shell: Entity<Shell>,
        /// The temporary directory holding `proj`, the opened folder.
        pub dir: tempfile::TempDir,
    }

    impl Opened {
        pub fn proj(&self) -> PathBuf {
            std::fs::canonicalize(self.dir.path().join("proj")).unwrap()
        }
    }

    pub(crate) fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Opens `proj` (from `setup`) as the only folder of a workspace.
    pub(crate) fn open_proj(cx: &mut TestAppContext, setup: impl FnOnce(&Path)) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        setup(&proj);
        let boot = Boot::for_test(Workspace::single(proj), &dir.path().join("user"));
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        Opened { window, shell, dir }
    }

    fn y(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, window, |window, _| window.find(id).bounds().origin.y)
    }

    pub(crate) fn right_click(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) {
        let id = id.to_owned();
        with(cx, window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
    }

    fn sample_project(proj: &Path) {
        write(proj, "src/routes/orders.rs", "");
        write(proj, "src/main.rs", "");
        write(proj, "Cargo.toml", "");
        write(proj, ".gitignore", "target/\n");
        write(proj, "target/app", "");
    }

    #[gpui_kit::test]
    fn the_folder_is_listed_directories_first_and_ignored_entries_can_be_hidden(
        cx: &mut TestAppContext,
    ) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "files": { "hide_ignored": true } }"#,
            );
        });
        let root = y(cx, o.window, "files-root-proj");
        let src = y(cx, o.window, "files-row-proj-src");
        let gitignore = y(cx, o.window, "files-row-proj-.gitignore");
        let cargo = y(cx, o.window, "files-row-proj-Cargo.toml");
        assert!(root < src && src < gitignore && gitignore < cargo);
        assert!(!present(cx, o.window, "files-row-proj-target"));
        assert!(
            !present(cx, o.window, "files-more"),
            "no More Actions button"
        );
    }

    #[gpui_kit::test]
    fn a_directory_expands_and_collapses_on_click(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        assert!(!present(cx, o.window, "files-row-proj-src/main.rs"));
        click(cx, o.window, "files-row-proj-src");
        assert!(present(cx, o.window, "files-row-proj-src/main.rs"));
        assert!(present(cx, o.window, "files-row-proj-src/routes"));
        assert!(!present(
            cx,
            o.window,
            "files-row-proj-src/routes/orders.rs"
        ));
        click(cx, o.window, "files-row-proj-src/routes");
        assert!(present(cx, o.window, "files-row-proj-src/routes/orders.rs"));
        click(cx, o.window, "files-row-proj-src");
        assert!(!present(cx, o.window, "files-row-proj-src/main.rs"));
        click(cx, o.window, "files-root-proj");
        assert!(!present(cx, o.window, "files-row-proj-Cargo.toml"));
        click(cx, o.window, "files-root-proj");
        assert!(present(cx, o.window, "files-row-proj-Cargo.toml"));
    }

    #[gpui_kit::test]
    fn folders_holding_one_folder_share_a_row_that_opens_on_the_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            write(proj, "java/com/shop/App.java", "");
        });
        // One row before anything is opened, and one click shows the files.
        assert!(present(cx, o.window, "files-row-proj-java/com/shop"));
        assert!(!present(cx, o.window, "files-row-proj-java"));
        assert!(!present(cx, o.window, "files-row-proj-java/com"));
        click(cx, o.window, "files-row-proj-java/com/shop");
        assert!(present(
            cx,
            o.window,
            "files-row-proj-java/com/shop/App.java"
        ));
        click(cx, o.window, "files-row-proj-java/com/shop");
        assert!(!present(
            cx,
            o.window,
            "files-row-proj-java/com/shop/App.java"
        ));

        // New File goes into the last folder.
        right_click(cx, o.window, "files-row-proj-java/com/shop");
        click(cx, o.window, "files-menu-new-file");
        name_entry(cx, &o, "Cart.java");
        assert!(o.proj().join("java/com/shop/Cart.java").is_file());

        // A file beside `com` splits the row.
        write(&o.proj(), "java/pom.xml", "");
        let changed = FsEvent::DirChanged(o.proj().join("java"));
        crate::tests::deliver(cx, o.window, &o.shell, changed);
        assert!(present(cx, o.window, "files-row-proj-java"));
        assert!(present(cx, o.window, "files-row-proj-java/com/shop"));
        assert!(present(cx, o.window, "files-row-proj-java/pom.xml"));
    }

    #[gpui_kit::test]
    fn ignored_entries_are_listed_and_marked(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        assert!(present(cx, o.window, "files-row-proj-target"));
        assert_eq!(ignored(cx, &o), ["target"]);
    }

    /// The paths of the rows drawn as ignored.
    fn ignored(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            let rows = files.lines.iter().filter_map(|line| match line {
                Line::Row(_, row) if row.ignored => Some(row.path.display().to_string()),
                _ => None,
            });
            rows.collect()
        })
    }

    #[gpui_kit::test]
    fn a_tracked_file_that_matches_a_rule_is_not_ignored(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            write(proj, ".gitignore", "*.log\n");
            write(proj, "kept.log", "");
            write(proj, "other.log", "");
            for args in [&["init", "-q"][..], &["add", "-f", "kept.log"]] {
                let mut git = std::process::Command::new("git");
                assert!(git.args(args).current_dir(proj).status().unwrap().success());
            }
        });
        assert_eq!(ignored(cx, &o), ["other.log"]);
    }

    #[gpui_kit::test]
    fn the_rules_above_the_folder_apply_in_a_repository(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            let above = proj.parent().unwrap();
            write(above, ".gitignore", "Cargo.toml\n");
            let mut git = std::process::Command::new("git");
            let init = git.args(["init", "-q"]).current_dir(above).status();
            assert!(init.unwrap().success());
        });
        assert_eq!(ignored(cx, &o), ["target", "Cargo.toml"]);
    }

    #[gpui_kit::test]
    fn an_edited_gitignore_applies_to_open_folders_below(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-src");
        assert_eq!(ignored(cx, &o), ["target"]);
        write(&o.proj(), ".gitignore", "main.rs\n");
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(o.proj()));
        assert_eq!(ignored(cx, &o), ["src/main.rs"]);
    }

    #[gpui_kit::test]
    fn clicking_a_file_selects_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-Cargo.toml");
        let proj = o.proj();
        cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            assert_eq!(
                files.selected(),
                Some((proj.as_path(), Path::new("Cargo.toml")))
            );
        });
    }

    #[gpui_kit::test]
    fn a_change_on_disk_shows_after_the_watcher_reports_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-src");
        write(&o.proj(), "src/new.rs", "");
        assert!(!present(cx, o.window, "files-row-proj-src/new.rs"));
        crate::tests::deliver(
            cx,
            o.window,
            &o.shell,
            FsEvent::DirChanged(o.proj().join("src")),
        );
        assert!(present(cx, o.window, "files-row-proj-src/new.rs"));
        // What was open stays open.
        assert!(present(cx, o.window, "files-row-proj-src/main.rs"));

        std::fs::remove_file(o.proj().join("src/main.rs")).unwrap();
        crate::tests::deliver(
            cx,
            o.window,
            &o.shell,
            FsEvent::DirChanged(o.proj().join("src")),
        );
        assert!(!present(cx, o.window, "files-row-proj-src/main.rs"));
    }

    /// Types `name` in the open New File or New Folder field, then Enter.
    fn name_entry(cx: &mut TestAppContext, o: &Opened, name: &str) {
        let input = cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            files
                .new_entry
                .as_ref()
                .expect("the field is open")
                .input
                .clone()
        });
        let name = name.to_owned();
        with(cx, o.window, |window, cx| {
            input.update(cx, |input, cx| input.set_value(name, window, cx));
        });
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn new_file_and_new_folder_create_entries_beside_the_selection(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-src");
        click(cx, o.window, "files-new-file");
        assert!(present(cx, o.window, "files-new-entry"));
        name_entry(cx, &o, "lib.rs");
        assert!(o.proj().join("src/lib.rs").is_file());
        assert!(!present(cx, o.window, "files-new-entry"));
        assert!(present(cx, o.window, "files-row-proj-src/lib.rs"));
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert!(matches!(shell.center, crate::CenterTab::File(_)));
        });

        // The new file is selected: a folder goes beside it, nested names too.
        click(cx, o.window, "files-new-folder");
        name_entry(cx, &o, "api/v1");
        assert!(o.proj().join("src/api/v1").is_dir());
        assert!(present(cx, o.window, "files-row-proj-src/api/v1"));

        // A name that is taken keeps the field open with the reason; Escape
        // closes it and creates nothing.
        click(cx, o.window, "files-row-proj-Cargo.toml");
        click(cx, o.window, "files-new-file");
        name_entry(cx, &o, "Cargo.toml");
        assert!(present(cx, o.window, "files-new-entry-error"));
        assert!(present(cx, o.window, "files-new-entry"));
        with(cx, o.window, |window, cx| window.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "files-new-entry"));
        assert_eq!(
            std::fs::read_to_string(o.proj().join("Cargo.toml")).unwrap(),
            ""
        );
    }

    #[gpui_kit::test]
    fn collapse_and_refresh(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-src");
        assert!(present(cx, o.window, "files-row-proj-src/main.rs"));
        click(cx, o.window, "files-collapse");
        assert!(!present(cx, o.window, "files-row-proj-src"));
        click(cx, o.window, "files-root-proj");
        assert!(present(cx, o.window, "files-row-proj-src"));
        assert!(!present(cx, o.window, "files-row-proj-src/main.rs"));

        // Refresh reads again what the watcher did not report.
        write(&o.proj(), "added.rs", "");
        assert!(!present(cx, o.window, "files-row-proj-added.rs"));
        click(cx, o.window, "files-refresh");
        assert!(present(cx, o.window, "files-row-proj-added.rs"));
    }

    fn menu_items(cx: &mut TestAppContext, o: &Opened) -> Vec<&'static str> {
        const ALL: [MenuItem; 13] = [
            MenuItem::OpenToSide,
            MenuItem::NewFile,
            MenuItem::NewFolder,
            MenuItem::Reveal,
            MenuItem::Terminal,
            MenuItem::FindInFolder,
            MenuItem::CopyPath,
            MenuItem::CopyRelativePath,
            MenuItem::Rename,
            MenuItem::Delete,
            MenuItem::AddFolder,
            MenuItem::ShowContents,
            MenuItem::RemoveFolder,
        ];
        let mut shown: Vec<(Pixels, &'static str)> = Vec::new();
        for item in ALL {
            let id = item.id().to_owned();
            if let Some(y) = with(cx, o.window, |w, _| {
                w.try_find(id).map(|e| e.bounds().origin.y)
            }) {
                shown.push((y, item.id().trim_start_matches("files-menu-")));
            }
        }
        shown.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        shown.into_iter().map(|(_, id)| id).collect()
    }

    fn clipboard(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
    }

    #[gpui_kit::test]
    fn the_context_menu_floats_at_the_pointer_on_rows_and_empty_space(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        let cargo = y(cx, o.window, "files-row-proj-Cargo.toml");
        right_click(cx, o.window, "files-row-proj-Cargo.toml");
        assert_eq!(
            menu_items(cx, &o),
            [
                "open-to-side",
                "reveal",
                "terminal",
                "copy-path",
                "copy-relative-path",
                "rename",
                "delete"
            ]
        );
        // Over the tree at the pointer: the rows do not move.
        assert_eq!(y(cx, o.window, "files-row-proj-Cargo.toml"), cargo);
        assert!(y(cx, o.window, "files-context-menu") >= cargo);
        cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            assert_eq!(files.selected().unwrap().1, Path::new("Cargo.toml"));
        });
        click(cx, o.window, "files-menu-copy-path");
        assert!(!present(cx, o.window, "files-context-menu"));
        let path = o.proj().join("Cargo.toml").display().to_string();
        assert_eq!(clipboard(cx), Some(path));

        right_click(cx, o.window, "files-row-proj-src");
        assert_eq!(
            menu_items(cx, &o),
            [
                "new-file",
                "new-folder",
                "reveal",
                "terminal",
                "find-in-folder",
                "copy-path",
                "copy-relative-path",
                "rename",
                "delete"
            ]
        );
        click(cx, o.window, "files-context-menu-backdrop");
        assert!(!present(cx, o.window, "files-context-menu"));
        assert!(
            !present(cx, o.window, "files-row-proj-src/main.rs"),
            "a right-click does not open the folder"
        );

        right_click(cx, o.window, "files-root-proj");
        assert_eq!(
            menu_items(cx, &o),
            [
                "new-file",
                "new-folder",
                "reveal",
                "terminal",
                "find-in-folder",
                "copy-path",
                "show-contents",
                "add-folder",
                "remove-folder"
            ]
        );
        click(cx, o.window, "files-context-menu-backdrop");

        // The list's middle is below the few rows of the sample.
        right_click(cx, o.window, "files-list");
        assert_eq!(menu_items(cx, &o), ["new-file", "new-folder", "add-folder"]);
        click(cx, o.window, "files-menu-new-folder");
        assert!(present(cx, o.window, "files-new-entry"));
    }

    #[gpui_kit::test]
    fn copy_relative_path_and_new_file_act_on_the_row(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-src");
        right_click(cx, o.window, "files-row-proj-src/main.rs");
        click(cx, o.window, "files-menu-copy-relative-path");
        let rel = Path::new("src").join("main.rs").display().to_string();
        assert_eq!(clipboard(cx), Some(rel));

        right_click(cx, o.window, "files-row-proj-src/routes");
        click(cx, o.window, "files-menu-new-file");
        name_entry(cx, &o, "mod.rs");
        assert!(o.proj().join("src/routes/mod.rs").is_file());
    }

    #[gpui_kit::test]
    fn rename_edits_the_name_in_place_and_open_tabs_follow(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-Cargo.toml");
        right_click(cx, o.window, "files-row-proj-Cargo.toml");
        click(cx, o.window, "files-menu-rename");
        assert!(present(cx, o.window, "files-rename"));
        assert!(!present(cx, o.window, "files-row-proj-Cargo.toml"));
        let value = cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            let input = &files.new_entry.as_ref().unwrap().input;
            input.read(cx).value().to_string()
        });
        assert_eq!(value, "Cargo.toml");

        // A name that is taken keeps the field open with the reason.
        name_entry(cx, &o, ".gitignore");
        assert!(present(cx, o.window, "files-new-entry-error"));
        assert!(o.proj().join("Cargo.toml").is_file());

        name_entry(cx, &o, "Build.toml");
        assert!(!present(cx, o.window, "files-rename"));
        assert!(o.proj().join("Build.toml").is_file());
        assert!(!o.proj().join("Cargo.toml").exists());
        assert!(present(cx, o.window, "files-row-proj-Build.toml"));
        let proj = o.proj();
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let paths: Vec<_> = shell
                .editors
                .read(cx)
                .docs()
                .iter()
                .map(|d| d.path.clone())
                .collect();
            assert_eq!(paths, [proj.join("Build.toml")]);
            assert_eq!(
                shell.files.read(cx).selected(),
                Some((proj.as_path(), Path::new("Build.toml")))
            );
        });

        // Escape leaves the name as it was.
        right_click(cx, o.window, "files-row-proj-Build.toml");
        click(cx, o.window, "files-menu-rename");
        with(cx, o.window, |window, cx| window.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "files-rename"));
        assert!(present(cx, o.window, "files-row-proj-Build.toml"));
    }

    #[gpui_kit::test]
    fn delete_asks_then_moves_the_file_to_the_trash_and_closes_its_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        click(cx, o.window, "files-row-proj-Cargo.toml");
        cx.update(|cx| assert!(matches!(o.shell.read(cx).center, crate::CenterTab::File(_))));
        right_click(cx, o.window, "files-row-proj-Cargo.toml");
        click(cx, o.window, "files-menu-delete");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert!(o.proj().join("Cargo.toml").is_file(), "Cancel keeps it");

        right_click(cx, o.window, "files-row-proj-Cargo.toml");
        click(cx, o.window, "files-menu-delete");
        click(cx, o.window, "dialog-confirm");
        assert!(!o.proj().join("Cargo.toml").exists());
        assert!(!present(cx, o.window, "files-row-proj-Cargo.toml"));
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert!(shell.editors.read(cx).docs().is_empty(), "its tab closed");
            assert!(!matches!(shell.center, crate::CenterTab::File(_)));
        });
    }

    #[gpui_kit::test]
    fn find_in_folder_shows_the_search_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            write(proj, "src/main.rs", "fn needle() {}\n");
            write(proj, "src/routes/orders.rs", "needle\n");
        });
        let search = cx.update(|cx| o.shell.read(cx).search.clone());
        let include = |cx: &mut TestAppContext| {
            cx.update(|cx| search.read(cx).include.read(cx).value().to_string())
        };
        click(cx, o.window, "files-row-proj-src");
        right_click(cx, o.window, "files-row-proj-src/routes");
        click(cx, o.window, "files-menu-find-in-folder");
        cx.update(|cx| assert_eq!(o.shell.read(cx).right, crate::RightTab::Search));
        assert_eq!(include(cx), "./src/routes");
        assert!(
            present(cx, o.window, "search-include"),
            "the details are shown"
        );
        let query = cx.update(|cx| search.read(cx).input.clone());
        with(cx, o.window, |window, cx| {
            assert!(gpui_kit::Focusable::focus_handle(query.read(cx), cx).is_focused(window));
        });
        query_for(cx, &o, "needle");
        assert!(present(
            cx,
            o.window,
            "search-file-proj-src/routes/orders.rs"
        ));
        assert!(!present(cx, o.window, "search-file-proj-src/main.rs"));
        // The root of a one-folder workspace: the whole folder.
        click(cx, o.window, "right-tab-Files");
        right_click(cx, o.window, "files-root-proj");
        click(cx, o.window, "files-menu-find-in-folder");
        assert_eq!(include(cx), "");
        assert!(present(cx, o.window, "search-file-proj-src/main.rs"));
    }

    fn query_for(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let search = cx.update(|cx| o.shell.read(cx).search.clone());
        let text = text.to_string();
        cx.update_window(o.window.into(), |_, window, cx| {
            search.update(cx, |search, cx| search.set_query(&text, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn find_in_folder_names_the_folder_when_there_are_two(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        write(&one, "src/x.txt", "needle\n");
        write(&two, "src/y.txt", "needle\n");
        let mut workspace = coris_workspace::Workspace::single(one);
        workspace.add_folder(two).unwrap();
        let boot = crate::startup::Boot::for_test(workspace, &dir.path().join("user"));
        let (window, shell) =
            crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let search = cx.update(|cx| shell.read(cx).search.clone());
        let include = |cx: &mut TestAppContext| {
            cx.update(|cx| search.read(cx).include.read(cx).value().to_string())
        };
        right_click(cx, window, "files-row-two-src");
        click(cx, window, "files-menu-find-in-folder");
        assert_eq!(include(cx), "./two/src");
        click(cx, window, "right-tab-Files");
        right_click(cx, window, "files-root-two");
        click(cx, window, "files-menu-find-in-folder");
        assert_eq!(include(cx), "./two");
        // What was there is replaced.
        click(cx, window, "right-tab-Files");
        right_click(cx, window, "files-root-one");
        click(cx, window, "files-menu-find-in-folder");
        assert_eq!(include(cx), "./one");
        let text = "needle".to_string();
        cx.update_window(window.into(), |_, window, cx| {
            search.update(cx, |search, cx| search.set_query(&text, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert!(present(cx, window, "search-file-one-src/x.txt"));
        assert!(!present(cx, window, "search-folder-two"));
        // A file row has no Find in Folder.
        click(cx, window, "right-tab-Files");
        click(cx, window, "files-row-one-src");
        right_click(cx, window, "files-row-one-src/x.txt");
        assert!(!present(cx, window, "files-menu-find-in-folder"));
    }

    #[gpui_kit::test]
    fn open_to_the_side_shows_the_file_in_another_group(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample_project);
        right_click(cx, o.window, "files-row-proj-Cargo.toml");
        click(cx, o.window, "files-menu-open-to-side");
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let crate::CenterTab::File(id) = shell.center else {
                panic!("the file is shown");
            };
            assert_ne!(shell.groups.owner(&crate::CenterTab::File(id)), 0);
        });
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_symlink_back_to_its_parent_does_not_expand(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "sub/file.txt", "");
            std::os::unix::fs::symlink("..", proj.join("sub/up")).unwrap();
        });
        click(cx, o.window, "files-row-proj-sub");
        assert!(present(cx, o.window, "files-row-proj-sub/up"));
        click(cx, o.window, "files-row-proj-sub/up");
        assert!(!present(cx, o.window, "files-row-proj-sub/up/sub"));
    }

    #[test]
    fn letters_are_relative_to_the_folder_even_below_the_repository_root() {
        let changes = vec![
            FileChange::new("api/src/main.rs", ChangeKind::Modified, false),
            FileChange::new("api/new.rs", ChangeKind::Untracked, false),
            FileChange::new("web/index.ts", ChangeKind::Modified, false),
            FileChange::new("api/src/main.rs", ChangeKind::Modified, true),
        ];
        let letters = project_letters(Path::new("/repo"), Path::new("/repo/api"), &changes);
        assert_eq!(letters.len(), 2);
        assert_eq!(letters[Path::new("src/main.rs")].0, 'M');
        assert_eq!(letters[Path::new("new.rs")].1, ChangeKind::Untracked);

        let all = project_letters(Path::new("/repo"), Path::new("/repo"), &changes);
        assert!(all.contains_key(Path::new("web/index.ts")));
    }
}
