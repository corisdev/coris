//! Placeholder content for the shell.
//!
//! The shell is laid out before the features behind it exist, so its panels
//! show this fixed data. Each item is replaced by the milestone that builds
//! the real thing: the file tree in M1, the editor in M2, the terminal in M3,
//! changes in M4 and agent sessions in M6.

use crate::theme;

pub const WORKSPACE_NAME: &str = "shop-platform";

/// One folder of the workspace.
pub struct Folder {
    pub name: &'static str,
    pub language: &'static str,
    pub lsp_on: bool,
    /// Expanded in the file tree.
    pub expanded: bool,
    pub tree: &'static [TreeRow],
}

pub const FOLDERS: &[Folder] = &[
    Folder {
        name: "api",
        language: "Rust",
        lsp_on: true,
        expanded: true,
        tree: API_TREE,
    },
    Folder {
        name: "web",
        language: "TypeScript",
        lsp_on: false,
        expanded: true,
        tree: WEB_TREE,
    },
    Folder {
        name: "infra",
        language: "Terraform",
        lsp_on: false,
        expanded: false,
        tree: &[],
    },
];

/// What a session is doing, shown at the end of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// Waiting for the user to allow or deny a tool call.
    NeedsApproval,
    /// Working; the label is how long it has run.
    Running(&'static str),
    Done,
}

pub struct Session {
    pub folder: &'static str,
    pub title: &'static str,
    pub agent: &'static str,
    /// Branch the session works on, if it has its own.
    pub branch: Option<&'static str>,
    /// Shown instead of the branch, for example "merged into main".
    pub note: Option<(&'static str, &'static str)>,
    pub added: u32,
    pub removed: u32,
    pub own_worktree: bool,
    pub state: SessionState,
    pub selected: bool,
}

pub const SESSIONS: &[Session] = &[
    Session {
        folder: "api",
        title: "Add refund endpoint",
        agent: "Claude Code",
        branch: Some("agent/refund"),
        note: None,
        added: 51,
        removed: 0,
        own_worktree: true,
        state: SessionState::NeedsApproval,
        selected: true,
    },
    Session {
        folder: "api",
        title: "Upgrade axum to 0.9",
        agent: "Claude Code",
        branch: None,
        note: Some(("merged into", "main")),
        added: 0,
        removed: 0,
        own_worktree: false,
        state: SessionState::Done,
        selected: false,
    },
    Session {
        folder: "web",
        title: "Fix flaky cart test",
        agent: "Codex",
        branch: Some("agent/cart-test"),
        note: None,
        added: 6,
        removed: 2,
        own_worktree: true,
        state: SessionState::Running("4m"),
        selected: false,
    },
];

/// The session shown in the center column.
pub fn selected_session() -> &'static Session {
    SESSIONS.iter().find(|s| s.selected).unwrap_or(&SESSIONS[0])
}

/// Sessions whose agent has not finished.
pub fn running_count() -> usize {
    SESSIONS
        .iter()
        .filter(|s| s.state != SessionState::Done)
        .count()
}

pub fn approval_count() -> usize {
    SESSIONS
        .iter()
        .filter(|s| s.state == SessionState::NeedsApproval)
        .count()
}

/// Agents known to the workspace, in the order the sidebar lists them.
pub const AGENTS: &[&str] = &["Claude Code", "Codex", "Gemini CLI"];

pub const MODEL_NAME: &str = "Opus 5.5";
pub const MODEL_EFFORT: &str = "Medium";
pub const PERMISSION_MODE: &str = "Auto";
/// File attached to the composer.
pub const ATTACHED_FILE: &str = "orders.rs";

pub struct TreeRow {
    pub depth: u8,
    pub name: &'static str,
    /// `Some(expanded)` for a directory.
    pub dir: Option<bool>,
    /// Git status letter, if the file has one.
    pub status: Option<(&'static str, u32)>,
    /// Excluded by ignore rules; drawn dimmed.
    pub ignored: bool,
    /// Created by an agent in the current session.
    pub by_agent: bool,
    /// Open in the editor.
    pub selected: bool,
}

const fn row(depth: u8, name: &'static str) -> TreeRow {
    TreeRow {
        depth,
        name,
        dir: None,
        status: None,
        ignored: false,
        by_agent: false,
        selected: false,
    }
}

const fn dir(depth: u8, name: &'static str, expanded: bool) -> TreeRow {
    TreeRow {
        dir: Some(expanded),
        ..row(depth, name)
    }
}

const fn file(depth: u8, name: &'static str) -> TreeRow {
    row(depth, name)
}

const fn changed(depth: u8, name: &'static str, status: &'static str, color: u32) -> TreeRow {
    TreeRow {
        status: Some((status, color)),
        ..row(depth, name)
    }
}

/// Contents of the `api` folder.
pub const API_TREE: &[TreeRow] = &[
    dir(1, "src", true),
    dir(2, "routes", true),
    TreeRow {
        selected: true,
        ..changed(3, "orders.rs", "M", theme::WARNING)
    },
    TreeRow {
        by_agent: true,
        ..changed(3, "payments.rs", "A", theme::SUCCESS)
    },
    file(3, "mod.rs"),
    file(2, "main.rs"),
    changed(2, "models.rs", "M", theme::WARNING),
    dir(1, "tests", false),
    dir(1, ".coris", true),
    file(2, "settings.toml"),
    TreeRow {
        ignored: true,
        ..dir(1, "target", false)
    },
    file(1, "Cargo.toml"),
];

/// Contents of the `web` folder.
pub const WEB_TREE: &[TreeRow] = &[dir(1, "src", false), file(1, "package.json")];

pub struct Change {
    pub name: &'static str,
    pub dir: &'static str,
    pub status: &'static str,
    pub color: u32,
    pub staged: bool,
}

pub const CHANGES: &[Change] = &[
    Change {
        name: "mod.rs",
        dir: "src/routes",
        status: "M",
        color: theme::WARNING,
        staged: false,
    },
    Change {
        name: "payments.rs",
        dir: "src/routes",
        status: "A",
        color: theme::SUCCESS,
        staged: true,
    },
    Change {
        name: "orders.rs",
        dir: "src/routes",
        status: "M",
        color: theme::WARNING,
        staged: true,
    },
    Change {
        name: "models.rs",
        dir: "src",
        status: "M",
        color: theme::WARNING,
        staged: false,
    },
    Change {
        name: "refund.rs",
        dir: "tests",
        status: "U",
        color: theme::SUCCESS,
        staged: false,
    },
    Change {
        name: "Cargo.lock",
        dir: "",
        status: "M",
        color: theme::WARNING,
        staged: false,
    },
];

pub const USER_PROMPT: &str =
    "Add POST /orders/:id/refund. Support partial refunds and cover it with tests.";
pub const AGENT_REPLY: &str =
    "I'll add the handler next to get_order and put the payment call in a new routes/payments.rs.";
pub const TOOL_CALLS: &[(&str, &str, &str)] = &[
    ("Read", "routes/orders.rs", ""),
    ("Create", "routes/payments.rs", "+42"),
    ("Edit", "routes/orders.rs", "+9"),
];
pub const PENDING_COMMAND: &str = "cargo test -p api refund";
/// Permission buttons of the pending command, the first one primary.
pub const PERMISSION_CHOICES: &[&str] = &["Allow once", "Always allow cargo test", "Deny"];
/// Files changed by the session so far: count, lines added, lines removed.
pub const CHANGE_SUMMARY: (u32, u32, u32) = (2, 51, 0);

/// Terminal sessions shown above the terminal; the first is active.
pub const TERMINAL_TABS: &[&str] = &["claude", "zsh"];
pub const TERMINAL_LINES: &[&str] = &[
    "api agent/refund $ claude --resume",
    "Claude Code · ~/shop-platform/.worktrees/refund",
    "",
    "> Add POST /orders/:id/refund. Support partial refunds and cover it with tests.",
    "",
    "● Read(src/routes/orders.rs)",
    "● Write(src/routes/payments.rs)  +42",
    "● Update(src/routes/orders.rs)  +9",
    "",
    "Bash command: cargo test -p api refund",
    "Do you want to proceed?",
    "  1. Yes    2. Yes, and don't ask again for cargo test    3. No",
];

/// The file open in the center column.
pub const OPEN_FILE: &str = "orders.rs";
pub const OPEN_FILE_STATUS: (&str, u32) = ("M", theme::WARNING);
/// Breadcrumb of the open file, last item is the symbol at the cursor.
pub const OPEN_FILE_PATH: &[&str] = &["api", "src", "routes", "orders.rs", "refund_order"];
/// Lines from this number on were added by the agent (1-based).
pub const AGENT_LINES_FROM: usize = 10;
/// Line with a diagnostic, and the message shown after it.
pub const ERROR_LINE: (usize, &str) = (
    17,
    "expected `Order`, found `Result<Order, PaymentError>`  rust-analyzer",
);

pub const CODE_LINES: &[&str] = &[
    "use axum::{extract::Path, Json};",
    "use crate::models::{Order, RefundRequest};",
    "",
    "/// Returns one order by id.",
    "pub async fn get_order(Path(id): Path<u64>) -> Json<Order> {",
    "    let order = Order::find(id).await;",
    "    Json(order)",
    "}",
    "",
    "/// Refunds an order, in full or in part.",
    "pub async fn refund_order(",
    "    Path(id): Path<u64>,",
    "    Json(req): Json<RefundRequest>,",
    ") -> Json<Order> {",
    "    let order = Order::find(id).await;",
    "    let refunded = payments::refund(&order, req.amount).await;",
    "    Json(refunded)",
    "}",
];

/// A diagnostic in the problems list.
pub struct Problem {
    pub error: bool,
    pub message: &'static str,
    pub location: &'static str,
}

pub const PROBLEMS: &[Problem] = &[
    Problem {
        error: true,
        message: "mismatched types: expected `Order`, found `Result<Order, PaymentError>`",
        location: "17:10 · rust-analyzer",
    },
    Problem {
        error: false,
        message: "unused import: `RefundRequest`",
        location: "models.rs 3:5 · rust-analyzer",
    },
];

/// Status bar: commits ahead and behind the upstream.
pub const AHEAD_BEHIND: (u32, u32) = (1, 0);
pub const LSP_STATUS: &str = "rust-analyzer on for api";
pub const AGENT_PROTOCOL: &str = "ACP";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_session_is_selected() {
        assert_eq!(SESSIONS.iter().filter(|s| s.selected).count(), 1);
        assert_eq!(selected_session().title, "Add refund endpoint");
    }

    #[test]
    fn title_bar_counts_match_the_design() {
        assert_eq!(running_count(), 2);
        assert_eq!(approval_count(), 1);
    }

    #[test]
    fn every_session_belongs_to_a_workspace_folder() {
        assert!(
            SESSIONS
                .iter()
                .all(|s| FOLDERS.iter().any(|f| f.name == s.folder))
        );
    }
}
