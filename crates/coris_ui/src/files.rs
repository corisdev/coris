//! The Explorer view of the right sidebar (`specs/001-app-shell`): every
//! folder of the workspace as a root row with its tree below, and the title
//! row's New File, New Folder, Refresh, Collapse and "…" actions.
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
    FileTree, FsEvent, IgnoreRules, NewEntry, RowKind, TreeRow, Watcher, create_entry, read_dir,
};
use coris_settings::SettingsStore;
use coris_workspace::{Layout, Project, ProjectId, Workspace};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    Role, ScrollStrategy, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, UniformListScrollHandle, Window, div, uniform_list,
};

use crate::git_panel::{kind_color, unique_names};
use crate::icons::{self, Codicon};
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot};
use crate::{sidebar, workspace_menu};

/// The Watcher is shared with the shell, which watches the settings files.
pub type SharedWatcher = Rc<RefCell<Watcher>>;

/// What the panel asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// "Add folder to workspace…" was chosen in the "…" menu.
    AddFolder,
    /// "Save workspace as…" was chosen in the "…" menu.
    SaveWorkspace,
    /// A folder was chosen under "Remove folder" in the "…" menu.
    RemoveFolder(ProjectId),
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
    lsp_on: bool,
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
            hide_ignored: true,
            lsp_on: false,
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

/// One line of the list: a folder's root row, one of its rows, or the
/// name field of New File / New Folder with its error, if any.
enum Line {
    Root(usize),
    Row(usize, TreeRow),
    NewEntry { depth: usize },
    NewEntryError { depth: usize },
}

/// The name field of New File / New Folder, shown at the top of `parent`.
struct NewEntryField {
    project: ProjectId,
    parent: PathBuf,
    kind: NewEntry,
    input: Entity<InputState>,
    error: Option<String>,
    _subscription: Subscription,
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
    menu_open: bool,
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
            menu_open: false,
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

    /// Takes the resolved settings of every folder (Hide ignored files, the
    /// language server chip).
    pub fn apply_settings(&mut self, settings: &SettingsStore, cx: &mut Context<Self>) {
        for view in &mut self.projects {
            let resolved = settings.resolve(Some(&view.root));
            view.hide_ignored = resolved.files.hide_ignored;
            view.lsp_on = resolved.lsp.enabled;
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
                .spawn(async move { read_dir(&root, &rel, &rules) })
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
        result: Result<Vec<coris_project::Entry>, coris_project::ProjectError>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.projects.iter().position(|v| v.id == id) else {
            return;
        };
        self.projects[ix].tree.set_children(rel, result);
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
                    view.rules.invalidate(&rel);
                    if let Some(dir) = self.projects[ix].tree.changed(&abs) {
                        self.read(ix, dir, cx);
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

    /// Test accessors.
    #[cfg(test)]
    pub(crate) fn lsp_on(&self, name: &str) -> Option<bool> {
        self.projects
            .iter()
            .find(|v| v.name == name)
            .map(|v| v.lsp_on)
    }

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

    /// The expanded directories and the selection, for the saved layout.
    pub fn save_into(&self, layout: &mut Layout) {
        layout.expanded = self
            .projects
            .iter()
            .flat_map(|v| {
                v.tree
                    .expanded_dirs()
                    .filter(|rel| !rel.as_os_str().is_empty())
                    .map(|rel| (v.root.to_string_lossy().into_owned(), rel.to_path_buf()))
            })
            .collect();
        layout.selected = self
            .selected()
            .map(|(root, rel)| (root.to_string_lossy().into_owned(), rel.to_path_buf()));
    }

    /// Opens the directories of a saved layout and selects its entry. What
    /// no longer exists is dropped.
    pub fn restore(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        for (root, rel) in &layout.expanded {
            let Some(ix) = self.projects.iter().position(|v| v.root == Path::new(root)) else {
                continue;
            };
            if self.projects[ix].abs(rel).is_dir() && self.projects[ix].tree.expand(rel) {
                self.read(ix, rel.clone(), cx);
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
            .map(|f| (f.project, f.parent.clone(), f.error.is_some()));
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
                        && *parent == row.path
                        && matches!(row.kind, RowKind::Dir { expanded: true, .. })
                });
                let depth = usize::from(row.depth) + 1;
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
                matches!(line, Line::Row(ix, row) if self.projects[*ix].id == *id && row.path == *rel)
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

    /// Where New File / New Folder puts its entry: the selected folder, the
    /// folder of the selected file, or the first workspace folder.
    fn new_entry_target(&self) -> Option<(usize, PathBuf)> {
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

    /// Opens the name field of New File or New Folder.
    pub fn start_new_entry(&mut self, kind: NewEntry, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, parent)) = self.new_entry_target() else {
            return;
        };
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

    fn render_line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match &self.lines[at] {
            Line::Root(ix) => self.render_root(*ix, cx),
            Line::Row(ix, tree_row) => self.render_row(*ix, tree_row, cx),
            Line::NewEntry { depth } => self.render_new_entry(*depth, cx),
            Line::NewEntryError { depth } => div()
                .id("files-new-entry-error")
                .min_h(size(theme::TREE_ROW_HEIGHT))
                .pl(size(sidebar::tree_inset(*depth) + theme::TREE_TWISTY_SIZE))
                .pr(size(theme::SPACE_10))
                .flex()
                .items_center()
                .text_size(size(theme::TEXT_SM))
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
            .id("files-new-entry")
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
                    .h(size(theme::TREE_ROW_HEIGHT - 2.))
                    .flex()
                    .items_center()
                    .px(size(theme::SPACE_4))
                    .border_1()
                    .border_color(color(border))
                    .bg(color(theme::SUNKEN))
                    .child(
                        Input::new(&field.input)
                            .appearance(false)
                            .text_size(size(theme::TEXT_BASE)),
                    ),
            )
            .test_support()
            .into_any_element()
    }

    fn render_root(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.projects[ix];
        let expanded = view.tree.is_expanded(Path::new(""));
        let item = sidebar::tree_row(0)
            .id(id(format!("files-root-{}", view.name)))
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
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Folder not found"),
                )
                .test_support()
                .into_any_element();
        }
        let (dot_token, label) = if view.lsp_on {
            (theme::SUCCESS, "LSP on")
        } else {
            (theme::SUBTLE, "LSP off")
        };
        item.aria_expanded(expanded)
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(ix, Path::new(""), cx)),
            )
            .child(div().flex_1())
            .child(
                chip()
                    .id(id(format!("lsp-{}", view.name)))
                    .h(size(theme::STATE_CHIP_HEIGHT))
                    .child(dot(dot_token, theme::DOT_SIZE_SMALL))
                    .child(label)
                    .test_support(),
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
            .is_some_and(|(id, rel)| *id == view.id && *rel == tree_row.path);
        let path = tree_row.path.clone();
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
                let change = view.dir_changes.get(&tree_row.path).copied();
                let token = match change {
                    _ if cycle || tree_row.ignored => theme::SUBTLE,
                    Some(kind) => kind_color(kind),
                    None => theme::FOREGROUND,
                };
                base.id(id(format!("files-row-{}-{key}", view.name)))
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
                        &tree_row.name,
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
                                .text_size(size(theme::TEXT_SM))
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
                    this.start_new_entry(NewEntry::File, window, cx)
                }))
                .test_support()
                .into_any_element(),
            sidebar::action("files-new-folder", "New Folder...", Codicon::NewFolder)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.start_new_entry(NewEntry::Folder, window, cx)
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
            sidebar::action("files-more", "More Actions...", Codicon::Ellipsis)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.menu_open = !this.menu_open;
                    cx.notify();
                }))
                .test_support()
                .into_any_element(),
        ]
    }

    /// The "…" menu of the title row.
    fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.menu_open = false;
            cx.notify();
        };
        let mut menu = div()
            .id("files-menu")
            .absolute()
            .top(size(theme::SIDEBAR_TITLE_HEIGHT))
            .right(size(theme::SPACE_8))
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .text_size(size(theme::TEXT_BASE))
            .child(workspace_menu::item(
                "files-menu-add-folder",
                "Add folder to workspace…",
                true,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    close(this, cx);
                    cx.emit(FilesEvent::AddFolder);
                }),
            ))
            .child(workspace_menu::item(
                "files-menu-save-as",
                "Save workspace as…",
                !self.projects.is_empty(),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    close(this, cx);
                    cx.emit(FilesEvent::SaveWorkspace);
                }),
            ))
            .child(workspace_menu::separator())
            .child(
                div()
                    .h(size(theme::MENU_ITEM_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("Remove folder"),
            );
        // The last folder stays: a workspace is never left empty this way.
        let can_remove = self.projects.len() > 1;
        let names = unique_names(self.projects.iter().map(|p| p.name.as_str()));
        for (project, name) in self.projects.iter().zip(names) {
            let id = project.id;
            menu = menu.child(workspace_menu::item(
                &format!("files-menu-remove-{name}"),
                &name,
                can_remove,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    close(this, cx);
                    cx.emit(FilesEvent::RemoveFolder(id));
                }),
            ));
        }
        div()
            .id("files-menu-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)))
            .child(menu)
            .test_support()
            .into_any_element()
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
                .flex_1()
                .min_h_0(),
            )
            .when(self.menu_open, |this| this.child(self.render_menu(cx)))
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

    fn sample_project(proj: &Path) {
        write(proj, "src/routes/orders.rs", "");
        write(proj, "src/main.rs", "");
        write(proj, "Cargo.toml", "");
        write(proj, ".gitignore", "target/\n");
        write(proj, "target/app", "");
    }

    #[gpui_kit::test]
    fn the_folder_is_listed_directories_first_and_ignored_entries_are_hidden(
        cx: &mut TestAppContext,
    ) {
        let o = open_proj(cx, sample_project);
        let root = y(cx, o.window, "files-root-proj");
        let src = y(cx, o.window, "files-row-proj-src");
        let gitignore = y(cx, o.window, "files-row-proj-.gitignore");
        let cargo = y(cx, o.window, "files-row-proj-Cargo.toml");
        assert!(root < src && src < gitignore && gitignore < cargo);
        assert!(!present(cx, o.window, "files-row-proj-target"));
        assert!(present(cx, o.window, "files-more"));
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
    fn ignored_entries_show_dimmed_when_hide_ignored_is_off(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            sample_project(proj);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "files": { "hide_ignored": false } }"#,
            );
        });
        assert!(present(cx, o.window, "files-row-proj-target"));
        // Not shown for another folder: the layer is the folder's own.
        assert!(present(cx, o.window, "files-row-proj-src"));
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
    fn collapse_refresh_and_the_more_menu(cx: &mut TestAppContext) {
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

        click(cx, o.window, "files-more");
        assert!(present(cx, o.window, "files-menu-add-folder"));
        assert!(present(cx, o.window, "files-menu-save-as"));
        assert!(present(cx, o.window, "files-menu-remove-proj"));
        click(cx, o.window, "files-more");
        assert!(!present(cx, o.window, "files-menu"));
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
