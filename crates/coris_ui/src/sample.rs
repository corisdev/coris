//! Placeholder content for the shell.
//!
//! The shell is laid out before the features behind it exist, so its panels
//! show this fixed data. Each item is replaced by the milestone that builds
//! the real thing: the editor in M2, the terminal in M3,
//! changes in M4. Agent sessions are real since M6 (`027`).

#[cfg(test)]
use coris_git::ChangeKind;

#[cfg(test)]
/// One repository of the workspace, for the git panel (`004-git-panel`).
/// The design's `Main.dc.html` Changes tab: `api` open with six changes,
/// `web` closed with one, `infra` clean.
pub struct SampleRepo {
    pub name: &'static str,
    pub branch: &'static str,
    pub upstream: Option<&'static str>,
    /// Open in the Changes tab when the window opens.
    pub expanded: bool,
    pub changes: &'static [SampleChange],
    pub branches: &'static [SampleRef],
    pub remotes: &'static [SampleRef],
    pub stashes: &'static [SampleRef],
    pub tags: &'static [SampleRef],
}

#[cfg(test)]
pub struct SampleChange {
    pub path: &'static str,
    pub kind: ChangeKind,
    pub staged: bool,
}

#[cfg(test)]
/// A branch, remote, stash or tag. Fields that do not apply stay empty.
pub struct SampleRef {
    pub name: &'static str,
    pub current: bool,
    pub upstream: Option<&'static str>,
    pub ahead: usize,
    pub merged: bool,
    pub url: Option<&'static str>,
    pub message: Option<&'static str>,
    /// Seconds before now.
    pub age: Option<i64>,
}

#[cfg(test)]
const MINUTE: i64 = 60;
#[cfg(test)]
const HOUR: i64 = 60 * MINUTE;
#[cfg(test)]
const DAY: i64 = 24 * HOUR;

#[cfg(test)]
const fn r(name: &'static str) -> SampleRef {
    SampleRef {
        name,
        current: false,
        upstream: None,
        ahead: 0,
        merged: false,
        url: None,
        message: None,
        age: None,
    }
}

#[cfg(test)]
const fn change(path: &'static str, kind: ChangeKind, staged: bool) -> SampleChange {
    SampleChange { path, kind, staged }
}

#[cfg(test)]
pub const REPOS: &[SampleRepo] = &[
    SampleRepo {
        name: "api",
        branch: "agent/refund",
        upstream: Some("origin/agent/refund"),
        expanded: true,
        changes: &[
            change("src/routes/mod.rs", ChangeKind::Conflicted, false),
            change("src/routes/payments.rs", ChangeKind::Added, true),
            change("src/routes/orders.rs", ChangeKind::Modified, true),
            change("src/models.rs", ChangeKind::Modified, false),
            change("tests/refund.rs", ChangeKind::Untracked, false),
            change("Cargo.lock", ChangeKind::Modified, false),
        ],
        branches: &[
            SampleRef {
                current: true,
                upstream: Some("origin/agent/refund"),
                ahead: 1,
                age: Some(2 * MINUTE),
                ..r("agent/refund")
            },
            SampleRef {
                upstream: Some("origin/main"),
                age: Some(HOUR),
                ..r("main")
            },
            SampleRef {
                merged: true,
                age: Some(2 * DAY),
                ..r("agent/axum-upgrade")
            },
        ],
        remotes: &[SampleRef {
            url: Some("github.com/acme/shop-api"),
            ..r("origin")
        }],
        stashes: &[SampleRef {
            message: Some("WIP on agent/refund"),
            age: Some(3 * HOUR),
            ..r("stash@{0}")
        }],
        tags: &[
            SampleRef {
                age: Some(3 * DAY),
                ..r("v1.4.0")
            },
            SampleRef {
                age: Some(21 * DAY),
                ..r("v1.3.2")
            },
        ],
    },
    SampleRepo {
        name: "web",
        branch: "agent/cart-test",
        upstream: None,
        expanded: false,
        changes: &[change(
            "src/cart/total.test.ts",
            ChangeKind::Modified,
            false,
        )],
        branches: &[
            SampleRef {
                current: true,
                age: Some(12 * MINUTE),
                ..r("agent/cart-test")
            },
            SampleRef {
                upstream: Some("origin/main"),
                age: Some(3 * HOUR),
                ..r("main")
            },
        ],
        remotes: &[SampleRef {
            url: Some("github.com/acme/shop-web"),
            ..r("origin")
        }],
        stashes: &[],
        tags: &[SampleRef {
            age: Some(7 * DAY),
            ..r("v2.0.1")
        }],
    },
    SampleRepo {
        name: "infra",
        branch: "main",
        upstream: Some("origin/main"),
        expanded: false,
        changes: &[],
        branches: &[SampleRef {
            current: true,
            upstream: Some("origin/main"),
            age: Some(2 * DAY),
            ..r("main")
        }],
        remotes: &[SampleRef {
            url: Some("github.com/acme/shop-infra"),
            ..r("origin")
        }],
        stashes: &[],
        tags: &[],
    },
];

#[cfg(test)]
/// The row selected when the window opens: repository and path.
pub const SELECTED_CHANGE: (&str, &str) = ("api", "src/models.rs");

/// Diagnostics counted in the status bar: true for an error, false for a
/// warning. The list itself arrives with the language server spec.
pub const PROBLEMS: &[Problem] = &[Problem { error: true }, Problem { error: false }];

pub struct Problem {
    pub error: bool,
}

/// Status bar: commits ahead and behind the upstream.
pub const AHEAD_BEHIND: (u32, u32) = (1, 0);
pub const LSP_STATUS: &str = "rust-analyzer on for api";
pub const AGENT_PROTOCOL: &str = "ACP";

#[cfg(test)]
/// A symbol for the command palette's SYMBOLS group (`008`), until language
/// servers give real ones (`019-lsp`). `file` is relative to the first
/// folder of the test workspace.
pub struct SampleSymbol {
    pub kind: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub line: u32,
}

#[cfg(test)]
/// The design's `CommandPalette.dc.html` symbols.
pub const SYMBOLS: &[SampleSymbol] = &[
    SampleSymbol {
        kind: "fn",
        name: "refund_order",
        file: "orders.rs",
        line: 11,
    },
    SampleSymbol {
        kind: "struct",
        name: "RefundRequest",
        file: "models.rs",
        line: 10,
    },
];

/// A recent workspace of the welcome screen (`009`): name, `~` path,
/// folders, sessions running.
pub struct SampleRecent {
    pub name: &'static str,
    pub path: &'static str,
    pub folders: u32,
    pub running: u32,
}

/// The welcome screen's recent workspaces, as `Welcome.dc.html` shows them.
pub const WELCOME_RECENT: &[SampleRecent] = &[
    SampleRecent {
        name: "shop-platform",
        path: "~/code/shop-platform.coris-workspace",
        folders: 3,
        running: 2,
    },
    SampleRecent {
        name: "billing-service",
        path: "~/code/billing-service",
        folders: 1,
        running: 0,
    },
    SampleRecent {
        name: "docs-site",
        path: "~/code/docs-site",
        folders: 1,
        running: 0,
    },
];

/// An agent of the welcome screen: id, name, command, found.
pub struct SampleAgent {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub found: bool,
}

/// The welcome screen's agents, as `Welcome.dc.html` shows them; one not
/// found shows the Install guide link, as the design does.
pub const WELCOME_AGENTS: &[SampleAgent] = &[
    SampleAgent {
        id: "claude-code",
        name: "Claude Code",
        command: "claude",
        found: true,
    },
    SampleAgent {
        id: "codex",
        name: "Codex",
        command: "codex",
        found: true,
    },
    SampleAgent {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        found: false,
    },
];
