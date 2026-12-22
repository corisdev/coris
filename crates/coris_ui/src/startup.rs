//! What the window starts with: the workspace to open, the settings and the
//! state database (`specs/001-app-shell`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use coris_settings::{SettingsStore, StartupOpen};
use coris_workspace::local_history::LocalHistory;
use coris_workspace::{
    RecentWorkspace, StateStore, WORKSPACE_FILE_EXTENSION, Workspace, WorkspaceError,
    user_config_dir,
};

use crate::windows::AppState;

pub struct Boot {
    pub workspace: Workspace,
    pub settings: SettingsStore,
    /// Shared by every window (`036` research R4).
    pub state: Rc<StateStore>,
    /// Local history, shared by every window (`034`).
    pub local_history: Arc<Mutex<LocalHistory>>,
    /// Watch folders and settings files for changes.
    pub watch: bool,
    /// Things that went wrong while starting, for a banner.
    pub notices: Vec<String>,
    /// Where Coris installs agent adapters (`027` R12).
    pub agents_dir: PathBuf,
    /// Where the Untitled workspaces are kept (`060`).
    pub untitled_dir: PathBuf,
}

impl Boot {
    /// The windows to open at start: `path` (a folder or a workspace file)
    /// in one; without one, the workspaces of the windows open at quit when
    /// Settings say so, or after an update whatever they say (`045`), the
    /// focused one flagged, and every Untitled workspace whatever they say
    /// (`060`); else one welcome window. Reads files only.
    pub fn open_all(
        path: Option<PathBuf>,
        after_update: bool,
        app: &AppState,
    ) -> Vec<(Self, bool)> {
        // Start-up problems are shown once, by the first window.
        let mut notices = std::mem::take(&mut *app.notices.borrow_mut());
        if let Some(path) = path {
            let workspace = open_path(&path, &app.untitled_dir).unwrap_or_else(|e| {
                notices.push(e);
                Workspace::default()
            });
            let settings = SettingsStore::new(user_settings_file());
            return vec![(Self::start(workspace, settings, notices, app), true)];
        }
        let settings = SettingsStore::new(user_settings_file());
        let dir = &app.untitled_dir;
        let mut windows = reopen_windows(&settings, &app.state, after_update, dir);
        add_untitled(&mut windows, dir, &mut notices);
        if windows.is_empty() {
            windows.push((Workspace::default(), true));
        }
        windows
            .into_iter()
            .map(|(workspace, focused)| {
                let settings = SettingsStore::new(user_settings_file());
                let notices = std::mem::take(&mut notices);
                (Self::start(workspace, settings, notices, app), focused)
            })
            .collect()
    }

    /// Opens `path` (a folder or a workspace file) in a window of its own;
    /// one that does not open leaves the welcome screen and says why.
    pub fn open(path: PathBuf, app: &AppState) -> Self {
        let mut notices = Vec::new();
        let workspace = open_path(&path, &app.untitled_dir).unwrap_or_else(|e| {
            notices.push(e);
            Workspace::default()
        });
        let settings = SettingsStore::new(user_settings_file());
        Self::start(workspace, settings, notices, app)
    }

    /// A start on the welcome screen, for File › New Window (`036`).
    pub fn welcome(app: &AppState) -> Self {
        Self::over(Workspace::default(), app)
    }

    /// A start over `workspace`, opened already.
    pub fn over(workspace: Workspace, app: &AppState) -> Self {
        let settings = SettingsStore::new(user_settings_file());
        // What went wrong while starting, when a command opens the first window.
        let notices = std::mem::take(&mut *app.notices.borrow_mut());
        Self::start(workspace, settings, notices, app)
    }

    fn start(
        workspace: Workspace,
        settings: SettingsStore,
        notices: Vec<String>,
        app: &AppState,
    ) -> Self {
        let mut boot = Self {
            workspace: Workspace::default(),
            settings,
            state: app.state.clone(),
            local_history: app.local_history.clone(),
            // Tests do not watch the file system.
            watch: !cfg!(test),
            notices,
            agents_dir: app.agents_dir.clone(),
            untitled_dir: app.untitled_dir.clone(),
        };
        boot.adopt(workspace);
        boot
    }

    /// A start over `workspace` with settings and state of their own, for
    /// tests and screenshots.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn for_test(workspace: Workspace, user_dir: &Path) -> Self {
        Self::for_test_sharing(workspace, user_dir, Rc::new(StateStore::in_memory()))
    }

    /// As [`Boot::for_test`], over the state database of another window.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn for_test_sharing(workspace: Workspace, user_dir: &Path, state: Rc<StateStore>) -> Self {
        let mut boot = Self {
            workspace: Workspace::default(),
            settings: SettingsStore::new(user_dir.join("settings.json")),
            state,
            local_history: Arc::new(Mutex::new(LocalHistory::in_memory(Default::default()))),
            watch: false,
            notices: Vec::new(),
            agents_dir: user_dir.join("agents"),
            untitled_dir: user_dir.join("workspaces"),
        };
        boot.adopt(workspace);
        boot
    }

    /// Makes `workspace` the open one: its settings layers, and the top of
    /// the recent list.
    pub fn adopt(&mut self, workspace: Workspace) {
        adopt(&mut self.settings, &self.state, &self.workspace, &workspace);
        self.workspace = workspace;
    }
}

/// The user's settings file; in tests, one that does not exist.
pub(crate) fn user_settings_file() -> PathBuf {
    if cfg!(test) {
        std::env::temp_dir().join("coris-ui-test-user/settings.json")
    } else {
        user_config_dir().join("settings.json")
    }
}

/// Swaps the workspace layers of `settings` from `old` to `new`.
pub fn adopt(settings: &mut SettingsStore, state: &StateStore, old: &Workspace, new: &Workspace) {
    for project in &old.projects {
        settings.remove_project(&project.root);
    }
    settings.set_workspace(new.file.clone(), new.settings.clone());
    for project in new.projects.iter().filter(|p| p.available) {
        settings.add_project(&project.root);
    }
    let _ = touch_recent(state, new);
}

/// Puts `workspace` at the top of the recent list; an Untitled one is not
/// listed (`060`).
pub fn touch_recent(state: &StateStore, workspace: &Workspace) -> Result<(), String> {
    if workspace.untitled {
        return Ok(());
    }
    let Some(key) = workspace.key() else {
        return Ok(());
    };
    let Some(path) = workspace
        .file
        .clone()
        .or_else(|| workspace.projects.first().map(|p| p.root.clone()))
    else {
        return Ok(());
    };
    let opened_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    state
        .touch_recent(&RecentWorkspace {
            key,
            path,
            name: workspace.name(),
            folder_count: workspace.projects.len() as u32,
            opened_at,
        })
        .map_err(|e| e.to_string())
}

/// A directory opens as a one-folder workspace, anything else as a
/// workspace file, an Untitled one when it is in `untitled_dir`.
pub fn open_path(path: &Path, untitled_dir: &Path) -> Result<Workspace, String> {
    if path.is_dir() {
        Ok(Workspace::single(path.to_path_buf()))
    } else {
        let mut workspace = Workspace::open_file(path).map_err(|e| e.to_string())?;
        workspace.mark_untitled(untitled_dir);
        Ok(workspace)
    }
}

/// One folder or workspace file as [`open_path`] does; several folders
/// together, in order, as an unsaved workspace (`058` FR-005).
pub fn open_paths(paths: &[PathBuf], untitled_dir: &Path) -> Result<Workspace, String> {
    let [first, rest @ ..] = paths else {
        return Ok(Workspace::default());
    };
    let mut workspace = open_path(first, untitled_dir)?;
    for folder in rest {
        match workspace.add_folder(folder.clone()) {
            Ok(_) | Err(WorkspaceError::DuplicateFolder(_)) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(workspace)
}

/// The most recent workspace that still opens; ones that no longer do are
/// dropped from the list.
fn reopen_last(
    settings: &SettingsStore,
    state: &StateStore,
    always: bool,
    untitled_dir: &Path,
) -> Option<Workspace> {
    if !always && settings.resolve(None).startup.open != StartupOpen::Last {
        return None;
    }
    for recent in state.recent(20).ok()? {
        match open_path(&recent.path, untitled_dir) {
            Ok(workspace) if !workspace.projects.is_empty() => return Some(workspace),
            _ => {
                let _ = state.forget_recent(&recent.key);
            }
        }
    }
    None
}

/// The workspaces of the windows open at the last quit, in order, each with
/// whether its window was focused; the ones that no longer open are dropped
/// from the recent list and skipped. Empty with "Welcome" (`036` FR-008),
/// unless `after_update`: a Restart to update brings the windows back.
fn reopen_windows(
    settings: &SettingsStore,
    state: &StateStore,
    after_update: bool,
    untitled_dir: &Path,
) -> Vec<(Workspace, bool)> {
    if !after_update && settings.resolve(None).startup.open != StartupOpen::Last {
        return Vec::new();
    }
    let saved = state.open_windows().unwrap_or_default();
    if saved.is_empty() {
        // A database from before windows were saved: the most recent one.
        return reopen_last(settings, state, after_update, untitled_dir)
            .into_iter()
            .map(|workspace| (workspace, true))
            .collect();
    }
    saved
        .into_iter()
        .filter_map(|window| match open_path(&window.path, untitled_dir) {
            Ok(workspace) if !workspace.projects.is_empty() || workspace.untitled => {
                Some((workspace, window.focused))
            }
            _ => {
                let _ = state.forget_recent(&window.key);
                None
            }
        })
        .collect()
}

/// Adds the Untitled workspaces of `dir` that `windows` does not show yet.
/// Saving one, or choosing not to, deletes its file, so any still there was
/// left by Quit or a crash, and nothing else lists it (`060` R9).
fn add_untitled(windows: &mut Vec<(Workspace, bool)>, dir: &Path, notices: &mut Vec<String>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension() == Some(WORKSPACE_FILE_EXTENSION.as_ref()))
        .collect();
    // Oldest first: the stem is when it was made.
    files.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    for file in files {
        match open_path(&file, dir) {
            Ok(workspace) => {
                if windows.iter().all(|(w, _)| w.key() != workspace.key()) {
                    windows.push((workspace, false));
                }
            }
            Err(e) => notices.push(e),
        }
    }
    if windows.iter().all(|(_, focused)| !focused)
        && let Some((_, focused)) = windows.last_mut()
    {
        *focused = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn the_last_workspace_reopens_and_a_deleted_one_falls_through() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (folder(dir.path(), "a"), folder(dir.path(), "b"));
        let mut settings = SettingsStore::new(dir.path().join("settings.json"));
        settings
            .write(coris_settings::Scope::User, "startup.open", "last".into())
            .unwrap();
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(a.clone())).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        touch_recent(&state, &Workspace::single(b.clone())).unwrap();

        // Same-second entries still order by insertion.
        let ws = reopen_last(&settings, &state, false, dir.path()).unwrap();
        assert_eq!(ws.projects[0].root, std::fs::canonicalize(&b).unwrap());

        std::fs::remove_dir(&b).unwrap();
        let ws = reopen_last(&settings, &state, false, dir.path()).unwrap();
        assert_eq!(ws.projects[0].root, std::fs::canonicalize(&a).unwrap());
        assert_eq!(
            state.recent(10).unwrap().len(),
            1,
            "the deleted one is forgotten"
        );

        std::fs::remove_dir(&a).unwrap();
        assert!(reopen_last(&settings, &state, false, dir.path()).is_none());
    }

    #[test]
    fn by_default_the_welcome_screen_shows() {
        let dir = tempfile::tempdir().unwrap();
        let settings = SettingsStore::new(dir.path().join("settings.json"));
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(folder(dir.path(), "a"))).unwrap();
        assert!(reopen_last(&settings, &state, false, dir.path()).is_none());
    }

    fn last_setting(dir: &Path) -> SettingsStore {
        let mut settings = SettingsStore::new(dir.join("settings.json"));
        settings
            .write(coris_settings::Scope::User, "startup.open", "last".into())
            .unwrap();
        settings
    }

    fn saved(path: &Path, focused: bool) -> coris_workspace::OpenWindow {
        coris_workspace::OpenWindow {
            key: Workspace::single(path.to_path_buf()).key().unwrap(),
            path: path.to_path_buf(),
            focused,
        }
    }

    #[test]
    fn every_window_open_at_quit_reopens_in_order_and_a_gone_one_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            folder(dir.path(), "a"),
            folder(dir.path(), "b"),
            folder(dir.path(), "c"),
        );
        let settings = last_setting(dir.path());
        let state = StateStore::in_memory();
        state
            .save_open_windows(&[saved(&a, false), saved(&b, true), saved(&c, false)])
            .unwrap();
        let root = |w: &(Workspace, bool)| w.0.projects[0].root.clone();
        let canon = |p: &PathBuf| std::fs::canonicalize(p).unwrap();

        let windows = reopen_windows(&settings, &state, false, dir.path());
        assert_eq!(
            windows.iter().map(root).collect::<Vec<_>>(),
            [canon(&a), canon(&b), canon(&c)]
        );
        assert_eq!(
            windows.iter().map(|w| w.1).collect::<Vec<_>>(),
            [false, true, false]
        );

        std::fs::remove_dir(&b).unwrap();
        let windows = reopen_windows(&settings, &state, false, dir.path());
        assert_eq!(
            windows.iter().map(root).collect::<Vec<_>>(),
            [canon(&a), canon(&c)]
        );

        // None can open: the caller shows the welcome screen.
        std::fs::remove_dir(&a).unwrap();
        std::fs::remove_dir(&c).unwrap();
        assert!(reopen_windows(&settings, &state, false, dir.path()).is_empty());
    }

    #[test]
    fn without_saved_windows_the_most_recent_workspace_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        let settings = last_setting(dir.path());
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(a.clone())).unwrap();
        let windows = reopen_windows(&settings, &state, false, dir.path());
        assert_eq!(windows.len(), 1);
        assert_eq!(
            windows[0].0.projects[0].root,
            std::fs::canonicalize(a).unwrap()
        );
    }

    #[test]
    fn welcome_opens_no_window_even_with_windows_saved() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        let settings = SettingsStore::new(dir.path().join("settings.json"));
        let state = StateStore::in_memory();
        state.save_open_windows(&[saved(&a, true)]).unwrap();
        assert!(reopen_windows(&settings, &state, false, dir.path()).is_empty());
    }

    #[test]
    fn after_a_restart_for_an_update_the_windows_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        let settings = SettingsStore::new(dir.path().join("settings.json"));
        assert_eq!(settings.resolve(None).startup.open, StartupOpen::Welcome);
        let state = StateStore::in_memory();
        state.save_open_windows(&[saved(&a, true)]).unwrap();
        assert!(reopen_windows(&settings, &state, false, dir.path()).is_empty());
        let windows = reopen_windows(&settings, &state, true, dir.path());
        assert_eq!(windows.len(), 1);
        assert_eq!(
            windows[0].0.projects[0].root,
            std::fs::canonicalize(&a).unwrap()
        );
        // From before windows were saved: the most recent one.
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(a)).unwrap();
        assert!(reopen_windows(&settings, &state, false, dir.path()).is_empty());
        assert_eq!(reopen_windows(&settings, &state, true, dir.path()).len(), 1);
    }

    #[test]
    fn welcome_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        let mut settings = SettingsStore::new(dir.path().join("settings.json"));
        settings
            .write(
                coris_settings::Scope::User,
                "startup.open",
                "welcome".into(),
            )
            .unwrap();
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(a)).unwrap();
        assert!(reopen_last(&settings, &state, false, dir.path()).is_none());
    }

    #[test]
    fn a_folder_or_a_workspace_file_opens() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        let untitled = dir.path().join("workspaces");
        assert_eq!(open_path(&a, dir.path()).unwrap().projects.len(), 1);
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(&file, r#"{ "folders": [{ "path": "a" }] }"#).unwrap();
        assert_eq!(open_path(&file, &untitled).unwrap().projects.len(), 1);
        assert!(open_path(&dir.path().join("missing.coris-workspace"), dir.path()).is_err());
    }

    /// Two folders kept as an Untitled workspace in `dir/workspaces`.
    fn untitled(dir: &Path) -> Workspace {
        let mut workspace = Workspace::single(folder(dir, "a"));
        workspace.add_folder(folder(dir, "b")).unwrap();
        workspace.make_untitled(&dir.join("workspaces")).unwrap();
        workspace
    }

    #[test]
    fn an_untitled_workspace_is_not_in_the_recent_list() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateStore::in_memory();
        touch_recent(&state, &untitled(dir.path())).unwrap();
        assert!(state.recent(10).unwrap().is_empty());
    }

    fn app(dir: &Path) -> AppState {
        AppState {
            state: Rc::new(StateStore::in_memory()),
            local_history: Arc::new(Mutex::new(LocalHistory::in_memory(Default::default()))),
            agents_dir: dir.join("agents"),
            untitled_dir: dir.join("workspaces"),
            notices: Default::default(),
        }
    }

    /// The Welcome setting and no saved windows, as after a crash.
    #[test]
    fn every_untitled_workspace_reopens_at_a_start_without_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (untitled(dir.path()), untitled(dir.path()));
        let app = app(dir.path());
        std::fs::write(app.untitled_dir.join("0.coris-workspace"), "{").unwrap();
        std::fs::write(app.untitled_dir.join("other.txt"), "").unwrap();

        let windows = Boot::open_all(None, false, &app);
        let keys: Vec<_> = windows.iter().map(|(b, _)| b.workspace.key()).collect();
        assert_eq!(keys, [one.key(), two.key()]);
        assert!(windows.iter().all(|(b, _)| b.workspace.untitled));
        let focused: Vec<_> = windows.iter().map(|w| w.1).collect();
        assert_eq!(focused, [false, true]);
        // The one that does not parse is reported, and kept.
        assert_eq!(windows[0].0.notices.len(), 1);
        assert!(app.untitled_dir.join("0.coris-workspace").exists());
        assert!(app.state.recent(10).unwrap().is_empty());

        // A path opens alone; the others wait.
        let windows = Boot::open_all(Some(folder(dir.path(), "a")), false, &app);
        assert_eq!(windows.len(), 1);
        assert!(!windows[0].0.workspace.untitled);
        assert!(one.file.unwrap().exists() && two.file.unwrap().exists());
    }

    #[test]
    fn an_untitled_window_saved_at_quit_reopens_once_in_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let c = folder(dir.path(), "c");
        let mut workspace = untitled(dir.path());
        // Left with no folder, it is still an Untitled workspace.
        for project in workspace.projects.clone() {
            workspace.remove_folder(project.id);
        }
        workspace.write_folders().unwrap();
        let settings = last_setting(dir.path());
        let state = StateStore::in_memory();
        let row = coris_workspace::OpenWindow {
            key: workspace.key().unwrap(),
            path: workspace.file.clone().unwrap(),
            focused: true,
        };
        state.save_open_windows(&[row, saved(&c, false)]).unwrap();
        let untitled_dir = dir.path().join("workspaces");
        let mut windows = reopen_windows(&settings, &state, false, &untitled_dir);
        add_untitled(&mut windows, &untitled_dir, &mut Vec::new());
        assert_eq!(windows.len(), 2);
        assert!(windows[0].0.untitled && windows[0].1);
        assert!(!windows[1].0.untitled && !windows[1].1);
    }

    #[test]
    fn several_folders_open_as_one_workspace_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [folder(dir.path(), "web"), folder(dir.path(), "api")];
        let twice = [paths.as_slice(), &paths].concat();
        let workspace = open_paths(&twice, dir.path()).unwrap();
        let names: Vec<_> = workspace.projects.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["web", "api"]);
        assert_eq!(workspace.key(), None);
        assert!(open_paths(&[paths[0].clone(), dir.path().join("gone")], dir.path()).is_err());
    }
}
