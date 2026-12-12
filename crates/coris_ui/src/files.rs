//! The Files tab (`specs/001-app-shell`): every folder of the workspace as a
//! root row with its tree below.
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
use coris_project::{FileTree, FsEvent, IgnoreRules, RowKind, TreeRow, Watcher, read_dir};
use coris_settings::SettingsStore;
use coris_workspace::{Layout, Project, ProjectId, Workspace};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, uniform_list,
};

use crate::git_panel::{kind_color, unique_names};
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot};

/// The Watcher is shared with the shell, which watches the settings files.
pub type SharedWatcher = Rc<RefCell<Watcher>>;

/// What the panel asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// "+ Add folder to workspace" was pressed.
    AddFolder,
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
/// "Add folder" row.
enum Line {
    Root(usize),
    Row(usize, TreeRow),
    Add,
}

pub struct FilesPanel {
    projects: Vec<ProjectView>,
    selected: Option<(ProjectId, PathBuf)>,
    lines: Vec<Line>,
    watcher: Option<SharedWatcher>,
    focus: FocusHandle,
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
                let git = repo_root.join(".git");
                view.git_dir = git.is_dir().then_some(git);
            }
            None => {
                view.letters.clear();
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
        for (ix, view) in self.projects.iter().enumerate() {
            lines.push(Line::Root(ix));
            if view.available && view.tree.is_expanded(Path::new("")) {
                lines.extend(
                    view.tree
                        .rows(view.hide_ignored)
                        .into_iter()
                        .map(|row| Line::Row(ix, row)),
                );
            }
        }
        lines.push(Line::Add);
        self.lines = lines;
    }

    fn render_line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match &self.lines[at] {
            Line::Add => row()
                .id("files-add-folder")
                .pl(size(theme::SPACE_8))
                .text_color(color(theme::MUTED))
                .cursor_pointer()
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(FilesEvent::AddFolder)))
                .child("+ Add folder to workspace")
                .test_support()
                .into_any_element(),
            Line::Root(ix) => self.render_root(*ix, cx),
            Line::Row(ix, tree_row) => self.render_row(*ix, tree_row, cx),
        }
    }

    fn render_root(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.projects[ix];
        let expanded = view.tree.is_expanded(Path::new(""));
        let item = row()
            .id(id(format!("files-root-{}", view.name)))
            .pl(size(theme::SPACE_8))
            .font_weight(FontWeight::SEMIBOLD);
        if !view.available {
            return item
                .text_color(color(theme::MUTED))
                .child(view.name.clone())
                .child(
                    div()
                        .font_weight(FontWeight::NORMAL)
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
        item.cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(ix, Path::new(""), cx)),
            )
            .child(div().text_color(color(theme::MUTED)).child(if expanded {
                "▾"
            } else {
                "▸"
            }))
            .child(view.name.clone())
            .child(div().flex_1())
            .child(
                chip()
                    .id(id(format!("lsp-{}", view.name)))
                    .font_weight(FontWeight::NORMAL)
                    .child(dot(dot_token, theme::DOT_SIZE_SMALL))
                    .child(label)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }

    fn render_row(&self, ix: usize, tree_row: &TreeRow, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.projects[ix];
        let depth = f32::from(tree_row.depth);
        let key = tree_row.path.to_string_lossy().replace('\\', "/");
        let is_selected = self
            .selected
            .as_ref()
            .is_some_and(|(id, rel)| *id == view.id && *rel == tree_row.path);
        let letter = match tree_row.kind {
            RowKind::File => view.letters.get(&tree_row.path).copied(),
            _ => None,
        };
        let path = tree_row.path.clone();
        match tree_row.kind {
            RowKind::Message => row()
                .id(id(format!(
                    "files-msg-{}-{}",
                    view.name,
                    key.trim_end_matches("/.")
                )))
                .pl(size(theme::TREE_FILE_INSET + theme::TREE_INDENT * depth))
                .text_color(color(theme::MUTED))
                .child(tree_row.name.clone())
                .test_support()
                .into_any_element(),
            RowKind::Dir { expanded, cycle } => row()
                .id(id(format!("files-row-{}-{key}", view.name)))
                .pl(size(theme::TREE_DIR_INSET + theme::TREE_INDENT * depth))
                .cursor_pointer()
                .when(is_selected, |this| this.bg(color(theme::SELECTED)))
                .when(tree_row.ignored, |this| {
                    this.text_color(color(theme::MUTED))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select(ix, &path, cx);
                    this.toggle(ix, &path, cx);
                }))
                .child(
                    div()
                        .text_color(color(if cycle { theme::SUBTLE } else { theme::MUTED }))
                        .child(if expanded { "▾" } else { "▸" }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(tree_row.name.clone()),
                )
                .test_support()
                .into_any_element(),
            RowKind::File => row()
                .id(id(format!("files-row-{}-{key}", view.name)))
                .pl(size(theme::TREE_FILE_INSET + theme::TREE_INDENT * depth))
                .cursor_pointer()
                .when(is_selected, |this| this.bg(color(theme::SELECTED)))
                .when_some(letter, |this, (_, kind)| {
                    this.text_color(color(kind_color(kind)))
                })
                .when(letter.is_none() && tree_row.ignored, |this| {
                    this.text_color(color(theme::MUTED))
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.select(ix, &path, cx);
                    window.focus(&this.focus, cx);
                    if event.click_count() >= 2 {
                        this.open_selected(cx);
                    }
                }))
                // Long names end in an ellipsis instead of pushing the letter out.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(tree_row.name.clone()),
                )
                .when_some(letter, |this, (letter, _)| this.child(letter.to_string()))
                .test_support()
                .into_any_element(),
        }
    }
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

fn row() -> Div {
    div()
        .h(size(theme::ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pr(size(theme::SPACE_10))
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_BASE))
}

impl Render for FilesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("files-view")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" {
                    this.open_selected(cx);
                }
            }))
            .flex_1()
            .min_h_0()
            .pt(size(theme::SPACE_6))
            .flex()
            .flex_col()
            .child(
                uniform_list(
                    "files-list",
                    self.lines.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        range.map(|at| this.render_line(at, cx)).collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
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
        assert!(present(cx, o.window, "files-add-folder"));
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
                ".coris/settings.toml",
                "[files]\nhide_ignored = false\n",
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
