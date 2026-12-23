//! What a running session reports of its MCP servers (`052`): the status
//! Claude Code gives each server in its `system/init` message, the error
//! only its `/mcp` answer holds, and the actions the user can take. The
//! protocol stays in `acp.rs`; this takes plain JSON and text (Principle V).

use std::collections::BTreeMap;

use serde_json::Value;

use super::normalize;

/// How a server stands in a session (data-model.md `LiveStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveStatus {
    Connected,
    Connecting,
    NeedsSignIn,
    Failed,
    Off,
    /// A status this Coris does not know, as the agent wrote it.
    Unknown(String),
}

impl LiveStatus {
    /// From Claude Code's `connected`, `pending`, `needs-auth`, `failed`
    /// and `disabled`.
    pub fn parse(status: &str) -> Self {
        match status {
            "connected" => LiveStatus::Connected,
            "pending" => LiveStatus::Connecting,
            "needs-auth" => LiveStatus::NeedsSignIn,
            "failed" => LiveStatus::Failed,
            "disabled" => LiveStatus::Off,
            other => LiveStatus::Unknown(other.to_owned()),
        }
    }

    /// What a row says.
    pub fn label(&self) -> String {
        match self {
            LiveStatus::Connected => "Connected".into(),
            LiveStatus::Connecting => "Connecting\u{2026}".into(),
            LiveStatus::NeedsSignIn => "Needs sign-in".into(),
            LiveStatus::Failed => "Failed".into(),
            LiveStatus::Off => "Off".into(),
            LiveStatus::Unknown(other) => other.clone(),
        }
    }
}

/// Where Claude Code read a server it loaded itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeFrom {
    /// The folder's `.mcp.json` (`source: "project"`).
    Project,
    /// Its own settings, or a connector.
    Own,
}

/// Where a session's server comes from (data-model.md `LiveSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveSource {
    /// A server Coris passed to the session (`051`); its level is the one
    /// of its entry.
    Passed,
    ClaudeCode(ClaudeFrom),
}

/// One server of a `system/init` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitServer {
    pub name: String,
    pub status: LiveStatus,
    pub source: Option<String>,
    /// How many tools it has, where only their number is told.
    pub tools: usize,
}

/// What `system/init` says of the MCP servers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Init {
    pub servers: Vec<InitServer>,
    /// Every tool of the session, `mcp__<server>__<tool>` for MCP ones.
    pub tools: Vec<String>,
}

/// Reads the `message` of a `_claude/sdkMessage` notification: `None` for
/// anything but a `system/init` with its server list. Other fields are
/// ignored.
pub fn parse_init(message: &Value) -> Option<Init> {
    if message.get("type")?.as_str()? != "system" || message.get("subtype")?.as_str()? != "init" {
        return None;
    }
    let servers = message
        .get("mcp_servers")?
        .as_array()?
        .iter()
        .filter_map(|s| {
            Some(InitServer {
                name: s.get("name")?.as_str()?.to_owned(),
                status: LiveStatus::parse(s.get("status")?.as_str()?),
                source: s.get("source").and_then(Value::as_str).map(str::to_owned),
                tools: 0,
            })
        })
        .collect();
    let tools = message
        .get("tools")
        .and_then(Value::as_array)
        .map(|t| {
            t.iter()
                .filter_map(|t| t.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Some(Init { servers, tools })
}

/// The prefix of a server's tools: anything but `[A-Za-z0-9_-]` in its name
/// becomes `_` (`claude.ai Claude Docs` → `mcp__claude_ai_Claude_Docs__`).
pub fn tool_prefix(server: &str) -> String {
    format!("mcp__{}__", normalize(server))
}

/// The error of each failed server in the Markdown `/mcp` answers with: the
/// lines `` - `name`: error `` under **Failed**. A shape that does not look
/// so gives nothing.
pub fn parse_status_markdown(text: &str) -> BTreeMap<String, String> {
    let mut errors = BTreeMap::new();
    let mut in_failed = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            in_failed = false;
        } else if line.starts_with("**") {
            in_failed = line.trim_start_matches("**").starts_with("Failed**");
        } else if in_failed
            && let Some(rest) = line.strip_prefix("- `")
            && let Some((name, after)) = rest.split_once('`')
            && let Some(error) = after.strip_prefix(':')
        {
            let error = unescape(error.trim());
            if !error.is_empty() {
                errors.insert(name.to_owned(), error);
            }
        }
    }
    errors
}

/// The servers in the Markdown `/mcp` answers with, for a session that sends
/// no `system/init` (`073` R2): each with its state and number of tools, not
/// their names nor where it was set. `None` for a text of another shape.
pub fn parse_server_list(text: &str) -> Option<Init> {
    if !text
        .lines()
        .any(|l| l.trim().starts_with("**MCP servers:**"))
    {
        return None;
    }
    let mut servers = Vec::new();
    let mut add = |name: &str, status: &LiveStatus, tools| {
        servers.push(InitServer {
            name: name.to_owned(),
            status: status.clone(),
            source: None,
            tools,
        });
    };
    let mut group = None;
    for line in text.lines().map(str::trim) {
        if let Some(names) = line.strip_prefix("**Disabled:**") {
            for name in names.split('`').skip(1).step_by(2) {
                add(name, &LiveStatus::Off, 0);
            }
        } else if line.starts_with("**") {
            group = match line {
                "**Failed**" => Some(LiveStatus::Failed),
                "**Needs authentication**" => Some(LiveStatus::NeedsSignIn),
                "**Connecting**" => Some(LiveStatus::Connecting),
                "**Connected**" => Some(LiveStatus::Connected),
                _ => None,
            };
        } else if let Some(status) = &group
            && let Some((name, after)) = line.strip_prefix("- `").and_then(|l| l.split_once('`'))
        {
            let tools = after
                .strip_prefix(':')
                .filter(|_| *status == LiveStatus::Connected)
                .and_then(|n| n.split_whitespace().next()?.parse().ok());
            add(name, status, tools.unwrap_or(0));
        }
    }
    Some(Init {
        servers,
        tools: Vec::new(),
    })
}

/// Markdown's backslash escapes of punctuation, removed.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some(n)) if n.is_ascii_punctuation() => {}
            _ => out.push(c),
        }
    }
    out
}

/// One row of the popover (data-model.md `LiveServer`). Names and errors
/// are the agent's text and are shown as plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveServer {
    pub name: String,
    pub status: LiveStatus,
    pub source: LiveSource,
    /// Tool names without the server's prefix; none when the agent only told
    /// their number.
    pub tools: Vec<String>,
    pub tool_count: usize,
    /// For a passed server, the tools turned off in Settings.
    pub tools_off: Vec<String>,
    pub error: Option<String>,
    /// A passed server that Claude Code also loads from its own settings.
    pub also_claude: bool,
}

/// The servers of a session: `init` with `errors` from the `/mcp` answer
/// (kept only for a server still failed), `passed` the names of the servers Coris passed (`051`) and `tools_off`
/// their `(server, tool)` pairs. A server Coris passed that Claude Code
/// reports from its own source too is one row, marked `also_claude`.
pub fn live_servers(
    init: &Init,
    errors: &BTreeMap<String, String>,
    passed: &[String],
    tools_off: &[(String, String)],
) -> Vec<LiveServer> {
    init.servers
        .iter()
        .map(|s| {
            let is_passed = passed.contains(&s.name);
            let from_claude = matches!(s.source.as_deref(), Some("project" | "user" | "local"));
            let prefix = tool_prefix(&s.name);
            let tools: Vec<String> = init
                .tools
                .iter()
                .filter_map(|t| t.strip_prefix(&prefix))
                .map(str::to_owned)
                .collect();
            LiveServer {
                name: s.name.clone(),
                status: s.status.clone(),
                source: if is_passed {
                    LiveSource::Passed
                } else if s.source.as_deref() == Some("project") {
                    LiveSource::ClaudeCode(ClaudeFrom::Project)
                } else {
                    LiveSource::ClaudeCode(ClaudeFrom::Own)
                },
                tool_count: s.tools.max(tools.len()),
                tools,
                tools_off: tools_off
                    .iter()
                    .filter(|(server, _)| *server == s.name)
                    .map(|(_, tool)| tool.clone())
                    .collect(),
                error: (s.status == LiveStatus::Failed)
                    .then(|| errors.get(&s.name).cloned())
                    .flatten(),
                also_claude: is_passed && from_claude,
            }
        })
        .collect()
}

/// What the user asks of a session's servers (data-model.md `McpAction`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpAction {
    /// `/mcp`: read the list.
    Read,
    /// `/mcp reconnect [name]`.
    Reconnect(Option<String>),
    Enable(String),
    Disable(String),
    /// Reconnect a server that needs sign-in; the agent then asks to open
    /// its page.
    SignIn(String),
}

impl McpAction {
    /// The text of the hidden command.
    pub fn command(&self) -> String {
        match self {
            McpAction::Read => "/mcp".into(),
            McpAction::Reconnect(None) => "/mcp reconnect".into(),
            McpAction::Reconnect(Some(name)) | McpAction::SignIn(name) => {
                format!("/mcp reconnect {name}")
            }
            McpAction::Enable(name) => format!("/mcp enable {name}"),
            McpAction::Disable(name) => format!("/mcp disable {name}"),
        }
    }
}

/// A failure the adapter reports for servers Coris passed (data-model.md
/// `McpNotice`): the `_meta.claudeCode` of an agent message that tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpNotice {
    pub servers: Vec<String>,
    pub status: LiveStatus,
    /// What the adapter said after "Its tools are unavailable in this
    /// session.", when it said something.
    pub error: Option<String>,
}

/// The notice of an agent message whose `_meta.claudeCode` is `code` and
/// whose text is `text`: `None` unless its `kind` is `mcpServerStatus`.
pub fn parse_notice(code: &Value, text: &str) -> Option<McpNotice> {
    if code.get("kind")?.as_str()? != "mcpServerStatus" {
        return None;
    }
    let servers: Vec<String> = match (code.get("server"), code.get("servers")) {
        (Some(Value::String(one)), _) => vec![one.clone()],
        (_, Some(Value::Array(many))) => many
            .iter()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect(),
        _ => return None,
    };
    if servers.is_empty() {
        return None;
    }
    let status = LiveStatus::parse(
        code.get("status")
            .and_then(Value::as_str)
            .unwrap_or("failed"),
    );
    let plain: String = text
        .lines()
        .map(|l| l.trim().trim_start_matches('>').trim())
        .collect::<Vec<_>>()
        .join(" ");
    let error = plain
        .split_once("unavailable in this session.")
        .map(|(_, after)| after.trim().to_owned())
        .filter(|e| !e.is_empty() && !e.starts_with("Run /mcp"));
    Some(McpNotice {
        servers,
        status,
        error,
    })
}

/// The server a sign-in request names: "Authenticate with MCP server
/// <name>".
pub fn sign_in_server(message: &str) -> Option<&str> {
    message
        .strip_prefix("Authenticate with MCP server ")
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn captured() -> Value {
        json!({
            "type": "system", "subtype": "init",
            "mcp_servers": [
                { "name": "spike-missing", "status": "failed", "source": "project" },
                { "name": "spike-http", "status": "needs-auth", "source": "project" },
                { "name": "claude.ai Claude Docs", "status": "connected", "source": "claudeai" },
            ],
            "tools": ["Read", "mcp__claude_ai_Claude_Docs__batch", "mcp__claude_ai_Claude_Docs__query"],
            "model": "ignored",
        })
    }

    /// T002: the statuses, the init of research R2 and the tool prefix.
    #[test]
    fn init_gives_statuses_sources_and_tools() {
        assert_eq!(LiveStatus::parse("pending"), LiveStatus::Connecting);
        assert_eq!(LiveStatus::parse("needs-auth").label(), "Needs sign-in");
        assert_eq!(
            LiveStatus::parse("weird"),
            LiveStatus::Unknown("weird".into())
        );
        assert_eq!(LiveStatus::parse("weird").label(), "weird");
        let init = parse_init(&captured()).unwrap();
        assert_eq!(init.servers.len(), 3);
        assert_eq!(init.servers[1].status, LiveStatus::NeedsSignIn);
        assert_eq!(init.servers[1].source.as_deref(), Some("project"));
        assert_eq!(init.tools.len(), 3);
        // Other messages and shapes are not an init.
        assert_eq!(parse_init(&json!({ "type": "assistant" })), None);
        assert_eq!(
            parse_init(&json!({ "type": "system", "subtype": "status" })),
            None
        );
        assert_eq!(
            parse_init(&json!({ "type": "system", "subtype": "init" })),
            None
        );
        assert_eq!(
            tool_prefix("claude.ai Claude Docs"),
            "mcp__claude_ai_Claude_Docs__"
        );
        assert_eq!(tool_prefix("issue-tracker"), "mcp__issue-tracker__");
    }

    /// T003: the Markdown `/mcp` answered in research R2.
    #[test]
    fn the_failed_servers_errors_come_from_the_markdown() {
        let text = "- Couldn't reconnect `spike-http`: Server status: needs-auth\n\n**MCP servers:** 3 (1 failed, 1 needs authentication, 1 connected)\n\n**Failed**\n- `spike-missing`: ENOENT: no such file or directory, posix\\_spawn '/nonexistent/spike-mcp'\n- `other`\n\n**Needs authentication**\n- `spike-http`: not an error\n\n**Connected**\n- `claude.ai Claude Docs`: 9 tools\n\nRun `/mcp reconnect <server>` to reconnect one server.";
        let errors = parse_status_markdown(text);
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors["spike-missing"],
            "ENOENT: no such file or directory, posix_spawn '/nonexistent/spike-mcp'"
        );
        assert!(parse_status_markdown("Nothing like it.").is_empty());
        assert!(parse_status_markdown("No MCP servers are configured.").is_empty());
    }

    /// Without an init (`073`), the answer is the list.
    #[test]
    fn the_answer_alone_gives_the_servers_and_their_number_of_tools() {
        let text = "**MCP servers:** 6 (1 failed)\n\n**Failed**\n- `pg`: 2 tools lost\n\n**Needs authentication**\n- `docs`\n\n**Connecting**\n- `slow`\n\n**Connected**\n- `gh`: 12 tools\n- `one`\n\n**Disabled:** `a`, `b c`\n\nRun `/mcp reconnect <server>`.";
        let init = parse_server_list(text).unwrap();
        let got: Vec<_> = init
            .servers
            .iter()
            .map(|s| (&*s.name, s.status.clone(), s.tools))
            .collect();
        assert_eq!(
            got,
            [
                ("pg", LiveStatus::Failed, 0),
                ("docs", LiveStatus::NeedsSignIn, 0),
                ("slow", LiveStatus::Connecting, 0),
                ("gh", LiveStatus::Connected, 12),
                ("one", LiveStatus::Connected, 0),
                ("a", LiveStatus::Off, 0),
                ("b c", LiveStatus::Off, 0),
            ]
        );
        let rows = live_servers(&init, &parse_status_markdown(text), &["gh".into()], &[]);
        assert_eq!(
            (rows[3].tool_count, rows[3].source),
            (12, LiveSource::Passed)
        );
        assert_eq!(rows[0].error.as_deref(), Some("2 tools lost"));
        assert_eq!(parse_server_list("Not logged in"), None);
    }

    /// T004: rows from an init, the errors and what Coris passed.
    #[test]
    fn rows_join_the_init_the_errors_and_what_coris_passed() {
        let init = parse_init(&captured()).unwrap();
        let errors = parse_status_markdown("**Failed**\n- `spike-missing`: boom");
        let passed = vec!["spike-http".to_owned()];
        let off = vec![
            ("spike-http".to_owned(), "x".to_owned()),
            ("other".to_owned(), "y".to_owned()),
        ];
        let rows = live_servers(&init, &errors, &passed, &off);
        assert_eq!(rows[0].source, LiveSource::ClaudeCode(ClaudeFrom::Project));
        assert_eq!(rows[0].error.as_deref(), Some("boom"));
        // Passed by Coris and also read by Claude Code from `.mcp.json`.
        assert_eq!(rows[1].source, LiveSource::Passed);
        assert!(rows[1].also_claude);
        assert_eq!(rows[1].tools_off, vec!["x".to_owned()]);
        assert_eq!(rows[2].source, LiveSource::ClaudeCode(ClaudeFrom::Own));
        assert_eq!(rows[2].tools, vec!["batch".to_owned(), "query".to_owned()]);
        assert!(!rows[2].also_claude);
        // A server no longer failed drops its old error.
        let mut later = init.clone();
        later.servers[0].status = LiveStatus::Connected;
        assert_eq!(live_servers(&later, &errors, &passed, &off)[0].error, None);
    }

    /// T006: the adapter's failure notice, from the chunk's `_meta`.
    #[test]
    fn a_failure_notice_names_its_servers_and_error() {
        let code = json!({ "kind": "mcpServerStatus", "server": "pg", "status": "failed" });
        let text = "\n\n> **MCP server \"pg\" failed to start:** Its tools are unavailable in this session. DATABASE_URL is not set.\n\n";
        let notice = parse_notice(&code, text).unwrap();
        assert_eq!(notice.servers, ["pg"]);
        assert_eq!(notice.status, LiveStatus::Failed);
        assert_eq!(notice.error.as_deref(), Some("DATABASE_URL is not set."));
        let many = json!({ "kind": "mcpServerStatus", "servers": ["a", "b"], "status": "failed" });
        assert_eq!(parse_notice(&many, "").unwrap().servers, ["a", "b"]);
        let bare = "> **x:** Its tools are unavailable in this session. Run /mcp for the error.";
        assert_eq!(parse_notice(&code, bare).unwrap().error, None);
        assert_eq!(parse_notice(&json!({ "kind": "other" }), text), None);
        assert_eq!(parse_notice(&json!({ "toolName": "Read" }), text), None);
    }

    /// T005: the hidden command each action runs.
    #[test]
    fn actions_are_the_agents_mcp_commands() {
        assert_eq!(McpAction::Read.command(), "/mcp");
        assert_eq!(McpAction::Reconnect(None).command(), "/mcp reconnect");
        assert_eq!(
            McpAction::Reconnect(Some("a b".into())).command(),
            "/mcp reconnect a b"
        );
        assert_eq!(
            McpAction::SignIn("docs".into()).command(),
            "/mcp reconnect docs"
        );
        assert_eq!(
            McpAction::Enable("docs".into()).command(),
            "/mcp enable docs"
        );
        assert_eq!(
            McpAction::Disable("docs".into()).command(),
            "/mcp disable docs"
        );
        assert_eq!(
            sign_in_server("Authenticate with MCP server docs"),
            Some("docs")
        );
        assert_eq!(sign_in_server("Sign in"), None);
    }
}
