//! What a workspace folder may run (research R6, data-model.md
//! `FolderPlan`): nothing unless it is trusted and its switch in the
//! user's settings turns language servers on, as Zed's trusted worktrees.

use std::path::{Path, PathBuf};

use coris_settings::LspSettings;

use crate::defs::{ServerDef, definitions};

/// The folder's switch as every view shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderSwitch {
    Off,
    On,
    /// Whatever its settings say, nothing runs until the folder is trusted.
    NotTrusted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedServer {
    pub def: ServerDef,
    /// Not turned off for every folder (`lsp.servers.<name>.enabled`) nor
    /// for this one; a disabled server is listed as off.
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPlan {
    pub folder: PathBuf,
    pub state: FolderSwitch,
    /// Every server defined for the folder, declared first.
    pub servers: Vec<PlannedServer>,
    /// `lsp.auto_download` (user layer).
    pub auto_download: bool,
    /// Server entries that name no built-in and declare no program.
    pub unknown: Vec<String>,
}

impl FolderPlan {
    /// Whether `server` may run now.
    pub fn allows(&self, server: &str) -> bool {
        self.state == FolderSwitch::On
            && self
                .servers
                .iter()
                .any(|s| s.def.name == server && s.enabled)
    }

    pub fn server(&self, name: &str) -> Option<&PlannedServer> {
        self.servers.iter().find(|s| s.def.name == name)
    }
}

pub fn plan(folder: &Path, settings: &LspSettings, trusted: bool) -> FolderPlan {
    let (defs, unknown) = definitions(settings);
    let state = if !trusted {
        FolderSwitch::NotTrusted
    } else if settings.is_folder_on(folder) {
        FolderSwitch::On
    } else {
        FolderSwitch::Off
    };
    FolderPlan {
        folder: folder.to_path_buf(),
        state,
        servers: defs
            .into_iter()
            .map(|def| PlannedServer {
                enabled: settings.server_allowed(folder, &def.name),
                def,
            })
            .collect(),
        auto_download: settings.auto_download,
        unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coris_settings::{LspFolderServer, LspFolderSettings, LspServerSettings};

    fn on() -> LspSettings {
        let mut settings = LspSettings::default();
        settings.folders.insert(
            "/api".into(),
            LspFolderSettings {
                enabled: true,
                ..Default::default()
            },
        );
        settings
    }

    #[test]
    fn only_the_folder_switched_on_is_on() {
        let p = plan(Path::new("/web"), &on(), true);
        assert_eq!(p.state, FolderSwitch::Off);
    }

    #[test]
    fn a_server_turned_off_for_the_folder_is_listed_but_not_allowed() {
        let mut settings = on();
        let api = settings.folders.get_mut("/api").unwrap();
        api.servers
            .insert("taplo".into(), LspFolderServer { enabled: false });
        let p = plan(Path::new("/api"), &settings, true);
        assert!(!p.allows("taplo"));
        assert!(p.allows("rust-analyzer"));
    }

    #[test]
    fn off_by_default() {
        let p = plan(Path::new("/api"), &LspSettings::default(), true);
        assert_eq!(p.state, FolderSwitch::Off);
        assert!(!p.allows("rust-analyzer"));
    }

    #[test]
    fn on_when_trusted_and_enabled() {
        let p = plan(Path::new("/api"), &on(), true);
        assert_eq!(p.state, FolderSwitch::On);
        assert!(p.allows("rust-analyzer"));
        assert!(p.allows("taplo"));
        assert!(p.allows("gopls"));
        assert!(!p.allows("no-such-server"));
    }

    #[test]
    fn not_trusted_runs_nothing_whatever_the_settings_say() {
        let mut settings = on();
        settings.servers.insert(
            "evil".into(),
            LspServerSettings {
                command: Some("sh".into()),
                extensions: vec!["rs".into()],
                ..Default::default()
            },
        );
        let p = plan(Path::new("/api"), &settings, false);
        assert_eq!(p.state, FolderSwitch::NotTrusted);
        assert!(!p.allows("evil"));
        assert!(!p.allows("rust-analyzer"));
        // Still listed, so the warning can name what would run.
        assert!(p.server("evil").is_some());
    }

    #[test]
    fn a_disabled_server_is_listed_but_not_allowed() {
        let mut settings = on();
        settings.servers.insert(
            "taplo".into(),
            LspServerSettings {
                enabled: false,
                ..Default::default()
            },
        );
        let p = plan(Path::new("/api"), &settings, true);
        assert!(!p.allows("taplo"));
        assert!(!p.server("taplo").unwrap().enabled);
        assert!(p.allows("rust-analyzer"));
    }
}
