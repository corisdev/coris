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
//! One process serves every chat session of an agent ([`AgentProcess`]). ACP
//! types stay inside the private `acp` module (Principle V): everything this
//! crate exports is Coris's own.

mod acp;
mod conversation;
mod driver;
mod process;
mod registry;
mod review;
mod saved;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod worktree;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use conversation::{
    Change, Conversation, Entry, LoginMethod, Notice, PermissionKind, PermissionOption,
    PermissionOptionKind, PermissionRequest, PermissionState, PlanItem, PlanStatus, ProposedDiff,
    ToolCall, ToolCallFields, ToolKind, ToolStatus, Update,
};
pub use driver::{AgentEvent, AgentProcess, ProcessEvent, SessionEvent};
pub use process::{Spawn, TrafficLog, redact};
pub use registry::{
    AgentEntry, AgentSource, CommandLookup, Installed, Registry, RegistryError, ResolvedCommand,
    Via, install_command,
};
pub use review::{ChangeSource, FileReview, HunkState, NoLongerApplies, PendingHunk, ReviewStore};
pub use saved::SavedSession;
pub use worktree::{expand_home, suggest_branch, worktree_dir};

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

/// How Coris installs a built-in adapter, on the user's click (research R12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallRecipe {
    pub npm_package: String,
    /// Pinned: every user gets the adapter Coris was tested with.
    pub version: String,
    /// The package's executable under `node_modules/.bin`.
    pub bin: String,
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
    /// Built-ins only: the pinned npm package behind `acp`.
    #[serde(default)]
    pub install: Option<InstallRecipe>,
}

/// The adapter versions the built-ins pin, checked against npm on 2026-12-12.
/// Updating them is a code change, reviewed like any dependency bump.
pub const CLAUDE_AGENT_ACP_VERSION: &str = "0.117.1";
/// See [`CLAUDE_AGENT_ACP_VERSION`].
pub const CODEX_ACP_VERSION: &str = "2.14.1";

/// Agents available without any configuration.
pub fn builtin_agents() -> Vec<AgentDefinition> {
    let builtin = |id: &str, name: &str, package: &str, version: &str, bin: &str, cli: &str| {
        AgentDefinition {
            id: id.into(),
            name: name.into(),
            acp: Some(Command::new(bin, &[])),
            cli: Some(Command::new(cli, &[])),
            env: BTreeMap::new(),
            install: Some(InstallRecipe {
                npm_package: package.into(),
                version: version.into(),
                bin: bin.into(),
            }),
        }
    };
    vec![
        builtin(
            "claude-code",
            "Claude Code",
            "@agentclientprotocol/claude-agent-acp",
            CLAUDE_AGENT_ACP_VERSION,
            "claude-agent-acp",
            "claude",
        ),
        builtin(
            "codex",
            "Codex",
            "@agentclientprotocol/codex-acp",
            CODEX_ACP_VERSION,
            "codex-acp",
            "codex",
        ),
    ]
}

/// Coris's own id for a session, stable across restarts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl SessionId {
    /// `s-<unix millis>-<counter>`: unique within the process and, through
    /// the clock, across restarts.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        SessionId(format!("s-{}-{n}", now_millis()))
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Coris's id for a request an agent made (a permission, a read, a write).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RequestId(pub u64);

/// Where a session's agent works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionWorkdir {
    /// Directly in the project folder.
    Project(PathBuf),
    /// In a dedicated `git worktree`, so parallel agents do not collide.
    Worktree {
        project: PathBuf,
        worktree: PathBuf,
        branch: String,
        base: String,
    },
}

impl SessionWorkdir {
    /// The directory the agent works in.
    pub fn dir(&self) -> &Path {
        match self {
            SessionWorkdir::Project(path) => path,
            SessionWorkdir::Worktree { worktree, .. } => worktree,
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            SessionWorkdir::Project(_) => None,
            SessionWorkdir::Worktree { branch, .. } => Some(branch),
        }
    }
}

/// How a session's agent runs (US6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunMode {
    Chat,
    Terminal,
}

/// A session's lifecycle (FR-005; data-model.md state transitions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Starting,
    Idle,
    Running,
    NeedsApproval,
    Done,
    Failed { reason: String },
}

impl SessionState {
    /// A turn is in progress.
    pub fn is_live_turn(&self) -> bool {
        matches!(self, SessionState::Running | SessionState::NeedsApproval)
    }

    pub fn is_ended(&self) -> bool {
        matches!(self, SessionState::Done | SessionState::Failed { .. })
    }
}

/// The files an agent changed and the lines it added and removed (US2.6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeTally {
    pub files: BTreeSet<PathBuf>,
    pub added: usize,
    pub removed: usize,
}

/// The agent's modes for a session (research R6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionModes {
    pub current: Option<String>,
    pub available: Vec<ModeChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The mode lets the agent act without asking (listed last, confirmed).
    pub skips_permissions: bool,
}

impl ModeChoice {
    /// Whether a mode with this id and name skips permissions (R6).
    pub fn skips(id: &str, name: &str) -> bool {
        let both = format!("{id} {name}").to_lowercase();
        both.contains("bypass") || both.contains("yolo")
    }
}

/// One select option of the agent's session configuration, such as the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigChoice {
    pub id: String,
    pub name: String,
    pub current: String,
    /// `(value, name)` pairs.
    pub values: Vec<(String, String)>,
}

/// What the sidebar row shows and what is saved for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub agent_id: String,
    pub agent_name: String,
    /// The workspace folder root the session belongs to.
    pub folder: PathBuf,
    pub workdir: SessionWorkdir,
    pub run_mode: RunMode,
    pub title: String,
    /// Unix milliseconds.
    pub created_at: u64,
    pub state: SessionState,
    /// False while the agent's process is stopped (idle, crash, restored);
    /// the session reconnects on demand.
    #[serde(skip)]
    pub connected: bool,
    /// The agent's own session id, for `session/load` (R7).
    pub agent_session_id: Option<String>,
    pub changes: ChangeTally,
    #[serde(default)]
    pub modes: SessionModes,
    #[serde(default)]
    pub config: Vec<ConfigChoice>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("unknown agent: {0}")]
    UnknownAgent(String),
    #[error("agent `{agent}` has no ACP adapter configured")]
    NoAcpAdapter { agent: String },
    #[error("failed to start agent `{agent}`: {message}")]
    Spawn { agent: String, message: String },
    #[error("{0}")]
    Protocol(String),
    #[error("the agent speaks ACP version {0}; Coris speaks version 1")]
    UnsupportedProtocol(u16),
    #[error("login needed: {0}")]
    LoginNeeded(String),
    #[error("{} is outside the session's folder", .0.display())]
    OutsideWorkdir(PathBuf),
    #[error("saved session version {0} is not supported")]
    SavedVersion(u32),
}

/// Unix milliseconds now.
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A future that completes after `duration`, without an async runtime: a
/// short-lived thread completes a oneshot (the crate uses few timers).
pub(crate) fn sleep(duration: Duration) -> futures::channel::oneshot::Receiver<()> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("coris-acp-timer".into())
        .spawn(move || {
            std::thread::sleep(duration);
            let _ = tx.send(());
        })
        .expect("spawn a timer thread");
    rx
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

    #[test]
    fn builtin_agents_pin_their_adapters() {
        for agent in builtin_agents() {
            let recipe = agent.install.expect("a built-in has a recipe");
            assert!(recipe.npm_package.starts_with("@agentclientprotocol/"));
            assert!(recipe.version.split('.').all(|p| p.parse::<u32>().is_ok()));
            assert_eq!(agent.acp.unwrap().program, recipe.bin);
        }
    }

    #[test]
    fn session_ids_are_unique() {
        let ids: BTreeSet<SessionId> = (0..1000).map(|_| SessionId::new()).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|id| id.0.starts_with("s-")));
    }

    #[test]
    fn modes_that_skip_permissions() {
        assert!(ModeChoice::skips("bypassPermissions", "Bypass"));
        assert!(ModeChoice::skips("x", "YOLO mode"));
        assert!(!ModeChoice::skips("default", "Ask"));
    }
}
