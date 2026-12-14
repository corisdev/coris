//! What the window starts with: the workspace to open, the settings and the
//! state database (`specs/001-app-shell`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use coris_settings::{SettingsStore, StartupOpen};
use coris_workspace::{RecentWorkspace, StateStore, Workspace, user_config_dir, user_data_dir};

pub struct Boot {
    pub workspace: Workspace,
    pub settings: SettingsStore,
    pub state: StateStore,
    /// Watch folders and settings files for changes.
    pub watch: bool,
    /// Things that went wrong while starting, for a banner.
    pub notices: Vec<String>,
    /// Where Coris installs agent adapters (`027` R12).
    pub agents_dir: PathBuf,
}

impl Boot {
    /// Opens `path` (a folder or a workspace file); without one, reopens the
    /// last workspace when Settings say so. Reads files only.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut notices = Vec::new();
        let settings = SettingsStore::new(user_config_dir().join("settings.json"));
        let state = match StateStore::open(&user_data_dir()) {
            Ok(state) => state,
            Err(e) => {
                notices.push(format!("Recent workspaces and layout won't be saved: {e}"));
                StateStore::in_memory()
            }
        };
        let workspace = match path {
            Some(path) => open_path(&path).unwrap_or_else(|e| {
                notices.push(e);
                Workspace::default()
            }),
            None => reopen_last(&settings, &state).unwrap_or_default(),
        };
        let mut boot = Self {
            workspace: Workspace::default(),
            settings,
            state,
            watch: true,
            notices,
            agents_dir: user_data_dir().join("agents"),
        };
        boot.adopt(workspace);
        boot
    }

    /// A start over `workspace` with settings and state of their own, for
    /// tests and screenshots.
    #[cfg(any(test, feature = "visual-test"))]
    pub fn for_test(workspace: Workspace, user_dir: &Path) -> Self {
        let mut boot = Self {
            workspace: Workspace::default(),
            settings: SettingsStore::new(user_dir.join("settings.json")),
            state: StateStore::in_memory(),
            watch: false,
            notices: Vec::new(),
            agents_dir: user_dir.join("agents"),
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

/// Puts `workspace` at the top of the recent list.
pub fn touch_recent(state: &StateStore, workspace: &Workspace) -> Result<(), String> {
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
/// workspace file.
pub fn open_path(path: &Path) -> Result<Workspace, String> {
    if path.is_dir() {
        Ok(Workspace::single(path.to_path_buf()))
    } else {
        Workspace::open_file(path).map_err(|e| e.to_string())
    }
}

/// The most recent workspace that still opens; ones that no longer do are
/// dropped from the list.
fn reopen_last(settings: &SettingsStore, state: &StateStore) -> Option<Workspace> {
    if settings.resolve(None).startup.open != StartupOpen::Last {
        return None;
    }
    for recent in state.recent(20).ok()? {
        match open_path(&recent.path) {
            Ok(workspace) if !workspace.projects.is_empty() => return Some(workspace),
            _ => {
                let _ = state.forget_recent(&recent.key);
            }
        }
    }
    None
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
        let ws = reopen_last(&settings, &state).unwrap();
        assert_eq!(ws.projects[0].root, std::fs::canonicalize(&b).unwrap());

        std::fs::remove_dir(&b).unwrap();
        let ws = reopen_last(&settings, &state).unwrap();
        assert_eq!(ws.projects[0].root, std::fs::canonicalize(&a).unwrap());
        assert_eq!(
            state.recent(10).unwrap().len(),
            1,
            "the deleted one is forgotten"
        );

        std::fs::remove_dir(&a).unwrap();
        assert!(reopen_last(&settings, &state).is_none());
    }

    #[test]
    fn by_default_the_welcome_screen_shows() {
        let dir = tempfile::tempdir().unwrap();
        let settings = SettingsStore::new(dir.path().join("settings.json"));
        let state = StateStore::in_memory();
        touch_recent(&state, &Workspace::single(folder(dir.path(), "a"))).unwrap();
        assert!(reopen_last(&settings, &state).is_none());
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
        assert!(reopen_last(&settings, &state).is_none());
    }

    #[test]
    fn a_folder_or_a_workspace_file_opens() {
        let dir = tempfile::tempdir().unwrap();
        let a = folder(dir.path(), "a");
        assert_eq!(open_path(&a).unwrap().projects.len(), 1);
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(&file, r#"{ "folders": [{ "path": "a" }] }"#).unwrap();
        assert_eq!(open_path(&file).unwrap().projects.len(), 1);
        assert!(open_path(&dir.path().join("missing.coris-workspace")).is_err());
    }
}
