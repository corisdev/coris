//! Language server lifecycle.
//!
//! Servers are keyed by `(project root, server name)` so each project decides
//! independently whether its servers run. The registry reacts to
//! [`coris_settings::LspSettings`] changes by starting or stopping servers
//! without restarting the app.
//!
//! The JSON-RPC stdio client and the real registry arrive with milestone M2.

use std::path::PathBuf;

use coris_settings::LspSettings;

/// Identifies one running (or stopped) language server.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerKey {
    pub project_root: PathBuf,
    /// Server name as used in settings, for example `rust-analyzer`.
    pub server: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    /// Not running because settings disable it.
    Disabled,
    Starting,
    Running,
    /// Exited or failed to start; the message is shown in the status bar.
    Failed(String),
}

#[derive(Debug, thiserror::Error)]
pub enum LspError {
    #[error("language server binary not found: {0}")]
    BinaryNotFound(String),
    #[error("language server exited: {0}")]
    Exited(String),
}

/// Owns every language server process of the application.
pub trait LspRegistry {
    /// Applies new settings for one project: starts servers that became
    /// enabled and stops those that became disabled.
    fn apply_settings(&mut self, project_root: &std::path::Path, settings: &LspSettings);
    fn state(&self, key: &ServerKey) -> ServerState;
    /// Stops every server of a project, for example when its folder is
    /// removed from the workspace.
    fn shutdown_project(&mut self, project_root: &std::path::Path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_object_safe() {
        fn _takes(_: &dyn LspRegistry) {}
    }
}
