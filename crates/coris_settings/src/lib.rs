//! Layered settings.
//!
//! Settings are resolved from three layers, later layers overriding earlier
//! ones: user (`~/.config/coris/settings.toml`), workspace (the `settings` key
//! of the `.coris-workspace` file) and project (`<project>/.coris/settings.toml`).
//!
//! This crate owns the settings schema. Loading, merging and watching the
//! files arrive with milestone M1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where a settings layer was read from, in increasing order of precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsScope {
    User,
    Workspace,
    Project,
}

/// Fully resolved settings for one project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lsp: LspSettings,
}

/// Language server settings for one project.
///
/// `enabled` defaults to `false`: a language server runs code chosen by the
/// repository, so a project must opt in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspSettings {
    /// Master switch for every language server in the project.
    pub enabled: bool,
    /// Per-server overrides, keyed by server name (for example `rust-analyzer`).
    pub servers: BTreeMap<String, LspServerSettings>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspServerSettings {
    pub enabled: bool,
}

impl Default for LspServerSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl LspSettings {
    /// Whether `server` may run: the master switch is on and the server is
    /// not individually disabled.
    pub fn is_server_enabled(&self, server: &str) -> bool {
        self.enabled && self.servers.get(server).is_none_or(|s| s.enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_is_off_by_default() {
        let settings: Settings = toml::from_str("").unwrap();
        assert!(!settings.lsp.is_server_enabled("rust-analyzer"));
    }

    #[test]
    fn server_can_be_disabled_individually() {
        let settings: Settings = toml::from_str(
            r#"
            [lsp]
            enabled = true
            [lsp.servers.rust-analyzer]
            enabled = false
            "#,
        )
        .unwrap();
        assert!(!settings.lsp.is_server_enabled("rust-analyzer"));
        assert!(settings.lsp.is_server_enabled("gopls"));
    }
}
