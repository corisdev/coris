//! Multi-root workspaces.
//!
//! A window shows one [`Workspace`]: an ordered list of project folders, like
//! a VS Code multi-root workspace. It is saved as a `*.coris-workspace` JSON
//! file ([`WorkspaceFile`]).
//!
//! Reading and writing the file, the recent-workspaces list and session
//! state (open tabs, dock layout) arrive with milestone M1.

use std::path::PathBuf;

use coris_settings::Settings;
use serde::{Deserialize, Serialize};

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
}

/// The set of projects open in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    pub projects: Vec<Project>,
    /// Workspace-level settings layer.
    pub settings: Settings,
}

/// On-disk form of a workspace (`*.coris-workspace`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFile {
    pub folders: Vec<WorkspaceFolder>,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFolder {
    /// Absolute, or relative to the workspace file.
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("folder is already in the workspace: {0}")]
    DuplicateFolder(PathBuf),
    #[error("not a folder: {0}")]
    NotAFolder(PathBuf),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_file_parses_minimal_form() {
        let file: WorkspaceFile = serde_json::from_str(
            r#"{ "folders": [{ "path": "api" }, { "path": "/srv/web", "name": "Web" }] }"#,
        )
        .unwrap();
        assert_eq!(file.folders.len(), 2);
        assert_eq!(file.folders[1].name.as_deref(), Some("Web"));
        assert!(!file.settings.lsp.enabled);
    }

    #[test]
    fn workspace_file_extension_is_coris_workspace() {
        assert_eq!(WORKSPACE_FILE_EXTENSION, "coris-workspace");
    }
}
