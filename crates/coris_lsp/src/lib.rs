//! Language servers (`019`).
//!
//! Servers are keyed by `(workspace folder, server name)` so each folder
//! decides on its own whether its servers run, and a folder that is not
//! trusted runs none (research R6, as Zed). The pieces:
//!
//! - [`defs`]: which servers exist (built in or declared in settings) and
//!   which files they serve.
//! - [`plan`]: what a folder may run, from its settings and its trust.
//! - [`Registry`]: the running servers of one window. It owns one process
//!   per `(folder, server)` with its own `Content-Length` stdio client on
//!   threads (research R3), keeps a copy of each open document and sends
//!   edits incrementally in UTF-16 (R4), stores diagnostics, and answers
//!   hover, definition, references, completion and symbol requests in
//!   Coris's own types.
//! - [`install`]: finding a server's program and the copies Coris
//!   installed, once per machine (`053`).
//! - [`installer`]: one installer per process, which installs a package
//!   only when the user presses Install and tells every window (`053`).
//! - [`change`], [`actions`]: what a server wants to change, and the entries
//!   of the Quick Fix menu (`075`).
//! - [`calls`]: who calls a function, as a tree (`078`).
//! - [`snippet`], [`signature`]: the placeholders of a completion, and what
//!   a call takes (`075`).
//! - [`diagnostics`], [`symbols`], [`completion`]: pure helpers the views
//!   use (shifting ranges through edits, problem rows, symbol chains, local
//!   completion filtering).
//!
//! No `lsp_types` value appears in this crate's public API (constitution V).

pub mod actions;
pub mod calls;
pub mod change;
pub mod completion;
mod convert;
pub mod defs;
pub mod diagnostics;
mod document;
pub mod install;
pub mod installer;
pub mod offer;
pub mod plan;
pub mod problem_list;
mod registry;
mod rpc;
mod server;
pub mod signature;
pub mod snippet;
pub mod symbols;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

use std::path::PathBuf;
use std::time::Instant;

pub use document::Edit;
pub use registry::{
    HoverBlock, HoverInfo, Launcher, Location, LspEvent, Offers, REQUEST_TIMEOUT, Registry,
    Standing, Started,
};

/// Identifies one language server of one workspace folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerKey {
    pub project_root: PathBuf,
    /// Server name as used in settings, for example `rust-analyzer`.
    pub server: String,
}

/// The state of one server of one folder (data-model.md `ServerState`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    /// The folder is off, not trusted, or the server is disabled in
    /// settings.
    Off,
    /// Stopped by the user for this run; settings are unchanged.
    Stopped,
    /// The folder is on but the server's package is not installed: it
    /// waits for Install (`053` FR-004).
    NotInstalled,
    /// Started, not yet answering; `progress` is the server's own message.
    Starting { progress: Option<String> },
    Running {
        since: Instant,
        progress: Option<String>,
    },
    /// Could not start, or crashed twice within a minute.
    Failed { reason: String },
}

/// How much a server's state needs attention, least first (`083`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Stopped,
    Running,
    /// Starting, not installed, or running with work under way.
    Waiting,
    Failed,
}

impl ServerState {
    pub fn urgency(&self) -> Urgency {
        match self {
            Self::Off | Self::Stopped => Urgency::Stopped,
            Self::Running { progress: None, .. } => Urgency::Running,
            Self::Running { .. } | Self::Starting { .. } | Self::NotInstalled => Urgency::Waiting,
            Self::Failed { .. } => Urgency::Failed,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }

    /// Starting: work under way that the status bar shows.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Starting { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urgency_orders_the_states_of_a_folder() {
        let running = |progress: Option<&str>| ServerState::Running {
            since: Instant::now(),
            progress: progress.map(Into::into),
        };
        let states = [
            (ServerState::Off, Urgency::Stopped),
            (ServerState::Stopped, Urgency::Stopped),
            (running(None), Urgency::Running),
            (running(Some("indexing")), Urgency::Waiting),
            (ServerState::Starting { progress: None }, Urgency::Waiting),
            (ServerState::NotInstalled, Urgency::Waiting),
            (
                ServerState::Failed {
                    reason: "boom".into(),
                },
                Urgency::Failed,
            ),
        ];
        for (state, urgency) in &states {
            assert_eq!(state.urgency(), *urgency, "{state:?}");
        }
        let most = |n: usize| states[..n].iter().map(|(s, _)| s.urgency()).max();
        assert_eq!(most(0), None);
        assert_eq!(most(2), Some(Urgency::Stopped));
        assert_eq!(most(3), Some(Urgency::Running));
        assert_eq!(most(6), Some(Urgency::Waiting));
        assert_eq!(most(7), Some(Urgency::Failed));
    }
}
