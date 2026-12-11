//! Coding agents: which ones exist, and sessions with them.
//!
//! Each agent can be driven two ways:
//!
//! - over the Agent Client Protocol (ACP), by spawning its adapter as a
//!   subprocess speaking JSON-RPC on stdio, which backs the native chat panel;
//! - by running its CLI in an embedded terminal.
//!
//! Coris never stores API keys; authentication belongs to the agent's own CLI.
//!
//! The ACP client and session management arrive with milestone M6. ACP types
//! stay behind this crate's own types so protocol changes do not leak.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A command line: program plus arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Command {
    pub fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
        }
    }
}

/// How to launch one agent. Users add their own in settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDefinition {
    /// Stable identifier used in settings and session records.
    pub id: String,
    pub name: String,
    /// Starts the agent's ACP adapter on stdio. `None` means terminal only.
    #[serde(default)]
    pub acp: Option<Command>,
    /// Starts the agent's interactive CLI in a terminal.
    #[serde(default)]
    pub cli: Option<Command>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// Agents available without any configuration.
pub fn builtin_agents() -> Vec<AgentDefinition> {
    vec![
        AgentDefinition {
            id: "claude-code".into(),
            name: "Claude Code".into(),
            acp: Some(Command::new(
                "npx",
                &["-y", "@agentclientprotocol/claude-agent-acp"],
            )),
            cli: Some(Command::new("claude", &[])),
            env: BTreeMap::new(),
        },
        AgentDefinition {
            id: "codex".into(),
            name: "Codex".into(),
            acp: Some(Command::new(
                "npx",
                &["-y", "@agentclientprotocol/codex-acp"],
            )),
            cli: Some(Command::new("codex", &[])),
            env: BTreeMap::new(),
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionId(pub String);

/// Where a session's agent works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionWorkdir {
    /// Directly in the project folder.
    Project(PathBuf),
    /// In a dedicated `git worktree`, so parallel agents do not collide.
    Worktree { project: PathBuf, worktree: PathBuf },
}

/// The user's answer when an agent asks to run a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("unknown agent: {0}")]
    UnknownAgent(String),
    #[error("agent `{agent}` has no ACP adapter configured")]
    NoAcpAdapter { agent: String },
    #[error("failed to start agent `{agent}`: {message}")]
    Spawn { agent: String, message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_agents_have_unique_ids_and_both_launch_modes() {
        let agents = builtin_agents();
        let mut ids: Vec<_> = agents.iter().map(|a| a.id.as_str()).collect();
        ids.dedup();
        assert_eq!(ids, ["claude-code", "codex"]);
        assert!(agents.iter().all(|a| a.acp.is_some() && a.cli.is_some()));
    }
}
