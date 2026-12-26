//! Multi-root workspaces.
//!
//! A window shows one [`Workspace`]: an ordered list of project folders, like
//! a VS Code multi-root workspace. It is saved as a `*.coris-workspace` JSON
//! file. What is not shared with the people who open the same file (recent
//! workspaces, each workspace's layout, trusted folders) lives in a SQLite
//! database in the user data directory: [`StateStore`].
//!
//! Opening a workspace reads files and nothing else; nothing from a folder
//! is run.

pub mod command;
pub mod editor_menu;
mod file;
pub mod groups;
pub mod local_history;
pub mod menu;
pub mod nav;
pub mod palette;
mod paths;
pub mod session_writer;
mod state;
pub mod timeline;
pub mod updates;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use paths::{user_config_dir, user_data_dir};
pub use state::{
    CachedTask, CachedTasks, FolderAnswer, OpenWindow, RecentWorkspace, StateError, StateStore,
    StoredSession,
};

/// File extension of a saved workspace.
pub const WORKSPACE_FILE_EXTENSION: &str = "coris-workspace";

/// Identifies a project within one running workspace. Not stable across runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(pub u32);

/// One root folder of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub root: PathBuf,
    /// Display name; defaults to the folder name.
    pub name: String,
    /// The folder exists. A saved workspace keeps listing a folder that was
    /// moved or deleted, shown as unavailable.
    pub available: bool,
}

/// Identifies a workspace across runs: the workspace file, or the folder of
/// a workspace that is one folder opened alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorkspaceKey(String);

impl WorkspaceKey {
    pub fn file(path: &Path) -> Self {
        Self(format!("file:{}", canonical(path).display()))
    }

    pub fn folder(path: &Path) -> Self {
        Self(format!("folder:{}", canonical(path).display()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_stored(key: String) -> Self {
        Self(key)
    }
}

/// The set of projects open in one window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workspace {
    /// The `.coris-workspace` file, if saved.
    pub file: Option<PathBuf>,
    pub projects: Vec<Project>,
    /// Workspace-level settings layer: the `settings` of the file.
    pub settings: coris_settings::Table,
    /// Top-level keys of the file Coris does not know, kept on save.
    pub(crate) extra: serde_json::Map<String, serde_json::Value>,
    /// The file is one Coris made for a workspace the user has not saved
    /// (`060`).
    pub untitled: bool,
    pub(crate) next_id: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("folder is already in the workspace: {0}")]
    DuplicateFolder(PathBuf),
    #[error("not a folder: {0}")]
    NotAFolder(PathBuf),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}:{line}:{column}: {message}")]
    Parse {
        path: PathBuf,
        line: usize,
        column: usize,
        message: String,
    },
}

/// The canonical form of `path`, or `path` itself when it does not exist.
pub(crate) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `<millis>.coris-workspace` in `dir`, or the first of `<millis>-1`,
/// `<millis>-2`… that is not taken.
fn free_file(dir: &Path, millis: u128) -> PathBuf {
    let mut file = dir.join(format!("{millis}.{WORKSPACE_FILE_EXTENSION}"));
    let mut n = 0;
    while file.exists() {
        n += 1;
        file = dir.join(format!("{millis}-{n}.{WORKSPACE_FILE_EXTENSION}"));
    }
    file
}

fn folder_name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl Workspace {
    /// A workspace of one folder, opened alone.
    pub fn single(folder: PathBuf) -> Self {
        let mut workspace = Self::default();
        let _ = workspace.add_folder(folder);
        workspace
    }

    /// "Untitled" for an Untitled workspace; else the file's name without
    /// extension; else the first folder's name; else "Untitled".
    pub fn name(&self) -> String {
        if self.untitled {
            return "Untitled".into();
        }
        if let Some(stem) = self.file.as_ref().and_then(|f| f.file_stem()) {
            return stem.to_string_lossy().into_owned();
        }
        self.projects
            .first()
            .map_or_else(|| "Untitled".into(), |p| p.name.clone())
    }

    /// `path` relative to the innermost workspace folder holding it ("Copy
    /// Relative Path"); `None` outside every folder.
    pub fn relative_path<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        self.projects
            .iter()
            .filter_map(|p| path.strip_prefix(&p.root).ok())
            .min_by_key(|rel| rel.components().count())
    }

    /// Adds `folder` at the end. A folder inside another workspace folder is
    /// allowed; the same folder twice is not.
    pub fn add_folder(&mut self, folder: PathBuf) -> Result<ProjectId, WorkspaceError> {
        if !folder.is_dir() {
            return Err(WorkspaceError::NotAFolder(folder));
        }
        let root = canonical(&folder);
        if self.projects.iter().any(|p| p.root == root) {
            return Err(WorkspaceError::DuplicateFolder(root));
        }
        Ok(self.push(root, None))
    }

    pub(crate) fn push(&mut self, root: PathBuf, name: Option<String>) -> ProjectId {
        let id = ProjectId(self.next_id);
        self.next_id += 1;
        self.projects.push(Project {
            id,
            name: name.unwrap_or_else(|| folder_name(&root)),
            available: root.is_dir(),
            root,
        });
        id
    }

    /// Removes a folder from the workspace. Nothing on disk is touched.
    pub fn remove_folder(&mut self, id: ProjectId) -> Option<Project> {
        let at = self.projects.iter().position(|p| p.id == id)?;
        Some(self.projects.remove(at))
    }

    /// Keeps a workspace that has no file in a new one in `dir`, Coris's own
    /// folder for them: it is an Untitled workspace from then on (`060`).
    pub fn make_untitled(&mut self, dir: &Path) -> Result<(), WorkspaceError> {
        std::fs::create_dir_all(dir).map_err(|source| WorkspaceError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        self.save_as(&free_file(dir, millis))?;
        self.untitled = true;
        Ok(())
    }

    /// Notes whether the file is one of the Untitled workspaces in `dir`.
    pub fn mark_untitled(&mut self, dir: &Path) {
        let parent = self.file.as_deref().and_then(Path::parent);
        self.untitled = parent.is_some_and(|p| canonical(p) == canonical(dir));
    }

    /// The user has not saved this workspace, and it is more than a folder
    /// opened alone. Without a file, its Untitled one could not be written.
    pub fn is_unsaved(&self) -> bool {
        self.untitled || (self.file.is_none() && self.projects.len() > 1)
    }

    /// How this workspace is found again: its file, or its folder when it is
    /// one folder opened alone. `None` for an unsaved workspace of several
    /// folders, or of none.
    pub fn key(&self) -> Option<WorkspaceKey> {
        match (&self.file, self.projects.as_slice()) {
            (Some(file), _) => Some(WorkspaceKey::file(file)),
            (None, [only]) => Some(WorkspaceKey::folder(&only.root)),
            _ => None,
        }
    }
}

/// How a layout names a tab of the right sidebar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutTab {
    #[default]
    Files,
    Changes,
    Search,
    Tasks,
    Tests,
    Timeline,
}

/// A task kept on top of the Tasks view (`033`): its folder root, the file
/// that defines it relative to the folder, and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedTask {
    pub folder: PathBuf,
    pub file: PathBuf,
    pub name: String,
}

/// One file open in the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTab {
    /// The folder root, as in [`Layout::selected`].
    pub root: String,
    /// The file, relative to that root.
    pub path: PathBuf,
    /// Zero-based line of the cursor.
    pub line: u32,
    /// Its editor group (`011` FR-014) and whether the group showed it.
    #[serde(default)]
    pub group: usize,
    #[serde(default)]
    pub shown: bool,
    /// Pinned in its tab bar (`018` FR-019).
    #[serde(default)]
    pub pinned: bool,
    /// A preview tab, which the next search result replaces (`010` US2).
    #[serde(default)]
    pub preview: bool,
}

/// What the window looked like when a workspace was last closed. Fields of
/// later features are kept when it is saved again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub right_tab: LayoutTab,
    /// Directories open in the Explorer: (folder root, directory relative to
    /// it).
    pub expanded: Vec<(String, PathBuf)>,
    /// Folders closed in the Explorer, by root.
    pub collapsed_folders: Vec<String>,
    pub selected: Option<(String, PathBuf)>,
    /// File tabs of the center column, in order.
    pub open_tabs: Vec<OpenTab>,
    /// Index into `open_tabs` of the active file tab; `None` when Chat or
    /// Terminal was active.
    pub active_tab: Option<usize>,
    /// The split of the center column (`011-split-view`), when open.
    pub split: Option<SplitLayout>,
    /// The editor groups, when there is more than one (`011` FR-014).
    pub groups: Option<groups::GroupsLayout>,
    /// The blame gutter is shown (`018` FR-022).
    pub blame: bool,
    /// Session groups folded in the sidebar, by folder root; "" is "Other".
    pub collapsed_sessions: Vec<String>,
    /// Folder and source rows collapsed in the Tasks view (`033`).
    pub collapsed_tasks: Vec<String>,
    /// Tasks pinned in the Tasks view, in the order they were pinned.
    pub pinned_tasks: Vec<PinnedTask>,
    /// The sources the Timeline view shows (`034`).
    pub timeline_filter: timeline::Filter,
    /// Dragged widths of the sessions and right sidebars (`003` US6).
    pub sessions_width: Option<f32>,
    pub right_width: Option<f32>,
    /// The dragged height of the PROBLEMS panel (`019` US3).
    pub problems_height: Option<f32>,
    /// Where the workspace's window was last (`044`).
    pub window: Option<WindowPlacement>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Where a window was and how it was shown (`044`), to open it there again.
/// The position is the one the platform reports for the display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// Of the window when it is neither maximized nor full screen.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub mode: WindowMode,
    /// The display's identifier, when the platform gives one.
    #[serde(default)]
    pub display: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

impl WindowPlacement {
    /// Whether the window can go back on a display with these bounds: it is
    /// no larger than the display and its centre is on it.
    pub fn fits(&self, x: f32, y: f32, width: f32, height: f32) -> bool {
        let (cx, cy) = (self.x + self.width / 2., self.y + self.height / 2.);
        self.width > 0.
            && self.height > 0.
            && self.width <= width
            && self.height <= height
            && (x..x + width).contains(&cx)
            && (y..y + height).contains(&cy)
    }
}

/// The sizes a panel can be dragged to (`003` FR-010), in pixels: the width
/// of a side panel, the height of the one under the center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelRange {
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

/// The sessions sidebar.
pub const SESSIONS_PANEL: PanelRange = PanelRange {
    min: 200.,
    default: 264.,
    max: 420.,
};
/// The right sidebar.
pub const RIGHT_PANEL: PanelRange = PanelRange {
    min: 240.,
    default: 320.,
    max: 560.,
};
/// The PROBLEMS panel; the window and [`CENTER_MIN_HEIGHT`] are its limit.
pub const PROBLEMS_PANEL: PanelRange = PanelRange {
    min: 100.,
    default: 240.,
    max: 4000.,
};
/// The lowest the center column gets from a drag.
pub const CENTER_MIN_HEIGHT: f32 = 160.;
/// The narrowest the center column gets from a drag.
pub const CENTER_MIN_WIDTH: f32 = 480.;

impl PanelRange {
    /// The width a drag to `wanted` gives, when `room` is what the center
    /// column can give up; `None` when `wanted` is below the minimum, which
    /// snaps the panel closed.
    pub fn drag(&self, wanted: f32, room: f32) -> Option<f32> {
        (wanted >= self.min).then(|| wanted.min(self.max).min(room).max(self.min))
    }

    /// A saved width, kept inside the range; the default when none is saved.
    pub fn restore(&self, saved: Option<f32>) -> f32 {
        saved.map_or(self.default, |w| w.clamp(self.min, self.max))
    }
}

/// The two panes of a split center column: the session each shows, by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitLayout {
    pub left: Option<String>,
    pub right: Option<String>,
    pub right_focused: bool,
    /// The right sidebar is shown while split.
    pub sidebar: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|n| {
                let p = dir.join(n);
                std::fs::create_dir_all(&p).unwrap();
                p
            })
            .collect()
    }

    #[test]
    fn a_panel_drag_stays_in_range_and_snaps_closed_below_it() {
        let r = SESSIONS_PANEL;
        assert_eq!(r.drag(300., 1000.), Some(300.));
        assert_eq!(r.drag(900., 1000.), Some(420.), "the maximum");
        assert_eq!(
            r.drag(400., 350.),
            Some(350.),
            "the center keeps its minimum"
        );
        assert_eq!(r.drag(250., 100.), Some(200.), "never below the minimum");
        assert_eq!(r.drag(199., 1000.), None, "snaps closed");
        assert_eq!(r.restore(None), 264.);
        assert_eq!(r.restore(Some(9999.)), 420.);
        assert_eq!(RIGHT_PANEL.restore(Some(10.)), 240.);
    }

    #[test]
    fn a_relative_path_is_taken_from_the_innermost_folder() {
        let dir = tempfile::tempdir().unwrap();
        let roots = folders(dir.path(), &["app", "app/web"]);
        let mut ws = Workspace::single(roots[0].clone());
        ws.add_folder(roots[1].clone()).unwrap();
        let roots: Vec<PathBuf> = ws.projects.iter().map(|p| p.root.clone()).collect();
        let file = roots[1].join("src").join("main.rs");
        assert_eq!(
            ws.relative_path(&file),
            Some(Path::new("src").join("main.rs").as_path())
        );
        assert_eq!(
            ws.relative_path(&roots[0].join("a.rs")),
            Some(Path::new("a.rs"))
        );
        assert_eq!(ws.relative_path(&roots[0].with_file_name("x.rs")), None);
    }

    #[test]
    fn workspace_file_extension_is_coris_workspace() {
        assert_eq!(WORKSPACE_FILE_EXTENSION, "coris-workspace");
    }

    #[test]
    fn a_single_folder_workspace_is_named_and_keyed_by_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let api = folders(dir.path(), &["api"]).remove(0);
        let ws = Workspace::single(api.clone());
        assert_eq!(ws.name(), "api");
        assert_eq!(ws.projects.len(), 1);
        assert!(ws.projects[0].available);
        assert_eq!(ws.key(), Some(WorkspaceKey::folder(&api)));
        assert!(ws.key().unwrap().as_str().starts_with("folder:"));
    }

    #[test]
    fn an_empty_or_unsaved_multi_folder_workspace_has_no_key_and_is_untitled() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::default();
        assert_eq!(ws.name(), "Untitled");
        assert_eq!(ws.key(), None);
        for f in folders(dir.path(), &["a", "b"]) {
            ws.add_folder(f).unwrap();
        }
        assert_eq!(ws.name(), "a");
        assert_eq!(ws.key(), None);
    }

    #[test]
    fn an_untitled_workspace_is_a_file_in_the_folder_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = folders(dir.path(), &["a", "b"]).try_into().unwrap();
        let untitled = dir.path().join("data").join("workspaces");
        let mut ws = Workspace::single(a);
        assert!(!ws.is_unsaved(), "a folder opened alone");
        ws.add_folder(b).unwrap();
        assert!(ws.is_unsaved(), "not written yet");
        ws.make_untitled(&untitled).unwrap();
        assert!(ws.untitled && ws.is_unsaved());
        assert_eq!(ws.name(), "Untitled");
        let file = ws.file.clone().unwrap();
        assert_eq!(file.parent(), Some(canonical(&untitled).as_path()));
        assert_eq!(ws.key(), Some(WorkspaceKey::file(&file)));

        let text = std::fs::read_to_string(&file).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        for folder in json["folders"].as_array().unwrap() {
            assert!(Path::new(folder["path"].as_str().unwrap()).is_absolute());
        }

        // Opened again, the folder tells what it is.
        let mut back = Workspace::open_file(&file).unwrap();
        back.mark_untitled(&untitled);
        assert!(back.untitled);
        assert_eq!(back.projects.len(), 2);
        back.mark_untitled(dir.path());
        assert!(!back.untitled && !back.is_unsaved());

        // It stays one whatever folders it is left with.
        for project in ws.projects.clone() {
            ws.remove_folder(project.id);
            assert!(ws.is_unsaved());
        }
    }

    #[test]
    fn an_untitled_file_takes_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "7.coris-workspace",
            "7-1.coris-workspace",
            "7-2.coris-workspace",
        ] {
            let file = free_file(dir.path(), 7);
            assert_eq!(file.file_name(), Some(name.as_ref()));
            std::fs::write(file, "").unwrap();
        }
    }

    #[test]
    fn an_untitled_file_that_cannot_be_written_leaves_the_workspace_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = folders(dir.path(), &["a", "b"]).try_into().unwrap();
        let mut ws = Workspace::single(a);
        ws.add_folder(b).unwrap();
        let blocked = dir.path().join("file");
        std::fs::write(&blocked, "").unwrap();
        let before = ws.clone();
        assert!(ws.make_untitled(&blocked).is_err());
        assert_eq!(ws, before);
    }

    #[test]
    fn a_folder_can_be_added_once() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = folders(dir.path(), &["a", "b"]).try_into().unwrap();
        let mut ws = Workspace::single(a.clone());
        let id = ws.add_folder(b).unwrap();
        assert_eq!(ws.projects.len(), 2);
        assert_eq!(ws.projects[1].id, id);
        // The same folder by another spelling is still a duplicate.
        let again = a.join("..").join("a");
        assert!(matches!(
            ws.add_folder(again),
            Err(WorkspaceError::DuplicateFolder(_))
        ));
        assert_eq!(ws.projects.len(), 2);
    }

    #[test]
    fn something_that_is_not_a_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "").unwrap();
        let mut ws = Workspace::default();
        assert!(matches!(
            ws.add_folder(file),
            Err(WorkspaceError::NotAFolder(_))
        ));
        assert!(matches!(
            ws.add_folder(dir.path().join("missing")),
            Err(WorkspaceError::NotAFolder(_))
        ));
    }

    #[test]
    fn a_folder_inside_another_workspace_folder_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let outer = folders(dir.path(), &["outer"]).remove(0);
        let inner = folders(&outer, &["inner"]).remove(0);
        let mut ws = Workspace::single(outer);
        ws.add_folder(inner).unwrap();
        assert_eq!(ws.projects.len(), 2);
    }

    #[test]
    fn removing_a_folder_touches_nothing_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b] = folders(dir.path(), &["a", "b"]).try_into().unwrap();
        let mut ws = Workspace::single(a);
        let id = ws.add_folder(b.clone()).unwrap();
        let removed = ws.remove_folder(id).unwrap();
        assert_eq!(removed.name, "b");
        assert_eq!(ws.projects.len(), 1);
        assert!(b.is_dir());
        assert!(ws.remove_folder(id).is_none());
    }

    #[test]
    fn ids_are_not_reused() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c] = folders(dir.path(), &["a", "b", "c"]).try_into().unwrap();
        let mut ws = Workspace::single(a);
        let b_id = ws.add_folder(b).unwrap();
        ws.remove_folder(b_id);
        let c_id = ws.add_folder(c).unwrap();
        assert_ne!(b_id, c_id);
    }

    #[test]
    fn a_placement_fits_a_display_that_holds_its_centre_and_its_size() {
        let placement = WindowPlacement {
            x: 100.,
            y: 50.,
            width: 1200.,
            height: 800.,
            mode: WindowMode::Windowed,
            display: None,
        };
        assert!(placement.fits(0., 0., 1440., 900.));
        // Partly off the display, the centre still on it.
        assert!(placement.fits(600., 0., 1440., 900.));
        // The display is smaller than the window, or elsewhere.
        assert!(!placement.fits(0., 0., 1024., 768.));
        assert!(!placement.fits(1440., 0., 1440., 900.));
        let empty = WindowPlacement {
            width: 0.,
            ..placement.clone()
        };
        assert!(!empty.fits(0., 0., 1440., 900.));

        // An old layout has no placement; a saved one comes back.
        let old: Layout = serde_json::from_str("{}").unwrap();
        assert_eq!(old.window, None);
        let layout = Layout {
            window: Some(placement),
            ..Layout::default()
        };
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);
    }

    #[test]
    fn layout_keeps_fields_it_does_not_know() {
        let layout: Layout =
            serde_json::from_str(r#"{ "right_tab": "changes", "later": { "panes": 2 } }"#).unwrap();
        assert_eq!(layout.right_tab, LayoutTab::Changes);
        let again = serde_json::to_value(&layout).unwrap();
        assert_eq!(again["later"]["panes"], 2);
    }

    #[test]
    fn open_tabs_round_trip_and_old_layouts_load_empty() {
        let layout = Layout {
            open_tabs: vec![OpenTab {
                root: "/p".into(),
                path: "src/main.rs".into(),
                line: 7,
                group: 0,
                shown: false,
                pinned: true,
                preview: true,
            }],
            active_tab: Some(0),
            ..Layout::default()
        };
        let json = serde_json::to_string(&layout).unwrap();
        let back: Layout = serde_json::from_str(&json).unwrap();
        assert_eq!(back, layout);

        let old: Layout = serde_json::from_str(r#"{ "right_tab": "files", "x": 1 }"#).unwrap();
        assert!(old.open_tabs.is_empty());
        assert_eq!(old.active_tab, None);
        assert_eq!(serde_json::to_value(&old).unwrap()["x"], 1);
    }

    #[test]
    fn the_tasks_view_round_trips_and_old_layouts_have_nothing_collapsed_or_pinned() {
        let layout = Layout {
            right_tab: LayoutTab::Tasks,
            collapsed_tasks: vec!["/w/api".into()],
            pinned_tasks: vec![PinnedTask {
                folder: "/w/api".into(),
                file: "Cargo.toml".into(),
                name: "test".into(),
            }],
            ..Layout::default()
        };
        let json = serde_json::to_string(&layout).unwrap();
        assert!(json.contains("\"right_tab\":\"tasks\""));
        assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);

        let tests: Layout = serde_json::from_str(r#"{"right_tab":"tests"}"#).unwrap();
        assert_eq!(tests.right_tab, LayoutTab::Tests);

        let old: Layout = serde_json::from_str(r#"{"right_tab":"changes"}"#).unwrap();
        assert!(old.collapsed_tasks.is_empty() && old.pinned_tasks.is_empty());
    }

    #[test]
    fn the_timeline_view_and_its_filter_round_trip_and_old_layouts_show_all() {
        let layout = Layout {
            right_tab: LayoutTab::Timeline,
            timeline_filter: timeline::Filter {
                git: false,
                ..timeline::Filter::default()
            },
            ..Layout::default()
        };
        let json = serde_json::to_string(&layout).unwrap();
        assert!(json.contains("\"right_tab\":\"timeline\""));
        assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);

        let old: Layout = serde_json::from_str(r#"{"right_tab":"tasks"}"#).unwrap();
        assert_eq!(old.timeline_filter, timeline::Filter::default());
    }

    #[test]
    fn the_split_round_trips_and_old_layouts_have_none() {
        let layout = Layout {
            split: Some(SplitLayout {
                left: Some("s-1".into()),
                right: None,
                right_focused: true,
                sidebar: true,
            }),
            ..Layout::default()
        };
        let json = serde_json::to_string(&layout).unwrap();
        let back: Layout = serde_json::from_str(&json).unwrap();
        assert_eq!(back, layout);

        let old: Layout = serde_json::from_str(r#"{ "right_tab": "files" }"#).unwrap();
        assert_eq!(old.split, None);
    }

    #[test]
    fn open_tabs_survive_the_state_store() {
        let store = StateStore::in_memory();
        let key = WorkspaceKey::folder(Path::new("/tmp"));
        let layout = Layout {
            open_tabs: vec![OpenTab {
                root: "/p".into(),
                path: "a.rs".into(),
                line: 1,
                group: 0,
                shown: false,
                pinned: false,
                preview: false,
            }],
            active_tab: Some(0),
            ..Layout::default()
        };
        store.save_layout(&key, &layout).unwrap();
        assert_eq!(store.load_layout(&key).unwrap(), Some(layout));
    }
}
