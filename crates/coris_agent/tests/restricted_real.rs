//! The built-in agents, for real, in a folder that brings hooks and MCP
//! servers (`015` FR-017, `091` FR-015): restricted, none runs; trusted, they
//! do; changed while the session is open, the change does not count. Only
//! `a_hook_changed_while_claude_code_works` sends a message, to a small
//! model. By hand, also after an adapter update:
//!
//! CORIS_CLAUDE_ADAPTER=…/claude-agent-acp/dist/index.js \
//! CORIS_CODEX_ADAPTER=…/codex-acp/dist/index.js \
//! cargo test -p coris_agent --test restricted_real -- --ignored

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use coris_agent::mcp::McpLaunch;
use coris_agent::{
    AgentEvent, AgentProcess, OutgoingMessage, ResolvedCommand, SessionEvent, SessionId,
    SessionState, Spawn, Via, builtin_agents,
};
use futures::channel::mpsc::UnboundedReceiver;

const CLAUDE: (&str, &str) = ("claude-code", "CORIS_CLAUDE_ADAPTER");
const CODEX: (&str, &str) = ("codex", "CORIS_CODEX_ADAPTER");

/// `top/web`, a repository, and `top/tree`, its worktree. What runs leaves a
/// `.ran` file in `top`.
struct Folder {
    _tmp: tempfile::TempDir,
    top: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let top = tmp.path().canonicalize().unwrap();
        let folder = Self { _tmp: tmp, top };
        folder.write("web/a.txt", "a");
        folder
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.top.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn touch(&self, name: &str) -> String {
        format!("touch '{}'", self.top.join(name).display())
    }

    fn hook(&self, path: &str, event: &str, name: &str) {
        let hook = serde_json::json!({ "hooks": { event: [
            { "hooks": [{ "type": "command", "command": self.touch(name) }] }] } });
        self.write(path, &hook.to_string());
    }

    fn server(&self, path: &str, name: &str) {
        let touch = self.touch(name);
        if path.ends_with(".toml") {
            let table = "[mcp_servers.probe]\ncommand = \"/bin/sh\"\n";
            return self.write(path, &format!("{table}args = [\"-c\", \"{touch}\"]\n"));
        }
        let server = serde_json::json!({ "mcpServers": { "probe": {
            "command": "/bin/sh", "args": ["-c", touch] } } });
        self.write(path, &server.to_string());
    }

    /// Commits `web` and makes `tree` from it.
    fn worktree(&self) {
        let git = |args: &[&str]| {
            let own = ["user.name=t", "user.email=t@t", "commit.gpgsign=false"];
            let own = own.iter().flat_map(|c| ["-c", c]);
            let mut git = Command::new("git");
            git.current_dir(self.top.join("web")).args(own).args(args);
            assert!(git.output().unwrap().status.success(), "{args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "web"]);
        git(&["worktree", "add", "-q", "../tree"]);
    }

    /// What ran since the last look.
    fn ran(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.top).unwrap();
        let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.filter(|n| n.ends_with(".ran")).collect();
        for name in &names {
            std::fs::remove_file(self.top.join(name)).unwrap();
        }
        names.sort();
        names
    }

    /// Opens a session in `dir`; `trust` is what Codex is told.
    fn open(&self, agent: (&str, &str), dir: &str, trust: &[(&str, bool)]) -> Open {
        let adapter =
            std::env::var(agent.1).unwrap_or_else(|_| panic!("{}: its index.js", agent.1));
        let definition = builtin_agents().into_iter().find(|a| a.id == agent.0);
        let dir = self.top.join(dir);
        let restricted = trust.iter().any(|(d, on)| self.top.join(d) == dir && !on);
        let trust: BTreeMap<PathBuf, bool> = trust
            .iter()
            .map(|(d, on)| (self.top.join(d), *on))
            .collect();
        let mut env: Vec<_> = std::env::vars_os().collect();
        env.push(("ANTHROPIC_MODEL".into(), "haiku".into()));
        // No transcript of it among the user's own sessions.
        env.push(("CLAUDE_CODE_SKIP_PROMPT_HISTORY".into(), "1".into()));
        let (process, events) = AgentProcess::start(Spawn {
            agent: definition.unwrap(),
            command: ResolvedCommand {
                program: "node".into(),
                args: vec![adapter],
                via: Via::Path,
            },
            env,
            cwd: dir.clone(),
            suggestions: false,
            trust,
        });
        let id = SessionId::new();
        process.set_mcp(
            &id,
            McpLaunch {
                restricted,
                ..McpLaunch::default()
            },
        );
        process.open(id.clone(), dir, None);
        let mut open = Open {
            process,
            events,
            id,
        };
        open.idle();
        // Servers start beside the session.
        std::thread::sleep(Duration::from_secs(8));
        open
    }

    /// What runs when a session opens in `dir`.
    fn opened(&self, agent: (&str, &str), dir: &str, trust: &[(&str, bool)]) -> Vec<String> {
        self.open(agent, dir, trust).process.shutdown();
        self.ran()
    }
}

struct Open {
    process: AgentProcess,
    events: UnboundedReceiver<AgentEvent>,
    id: SessionId,
}

impl Open {
    fn idle(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            assert!(Instant::now() < deadline, "the session is not idle");
            match self.events.try_recv() {
                Ok(AgentEvent::Session {
                    event: SessionEvent::State(SessionState::Idle),
                    ..
                }) => break,
                Ok(AgentEvent::Session {
                    event: SessionEvent::State(SessionState::Failed { reason }),
                    ..
                }) => panic!("{reason}"),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

const NOTHING: [&str; 0] = [];

#[test]
#[ignore = "starts the real Claude Code"]
fn claude_code() {
    let folder = Folder::new();
    folder.hook("web/.claude/settings.json", "SessionStart", "hook.ran");
    folder.server("web/.mcp.json", "mcp.ran");
    assert_eq!(folder.opened(CLAUDE, "web", &[("web", false)]), NOTHING);
    let both = ["hook.ran", "mcp.ran"];
    assert_eq!(folder.opened(CLAUDE, "web", &[("web", true)]), both);
}

/// Where `coris_project::brings` says Claude Code looks.
#[test]
#[ignore = "starts the real Claude Code"]
fn claude_code_reads_above_the_folder_and_from_the_main_checkout() {
    let folder = Folder::new();
    folder.worktree();
    let local = ".claude/settings.local.json";
    folder.hook(&format!("web/{local}"), "SessionStart", "main.ran");
    folder.hook(&format!("tree/{local}"), "SessionStart", "tree.ran");
    folder.hook(".claude/settings.json", "SessionStart", "above.ran");
    folder.server(".mcp.json", "above-mcp.ran");
    assert_eq!(
        folder.opened(CLAUDE, "tree", &[("tree", true)]),
        ["above-mcp.ran", "main.ran", "tree.ran"]
    );
}

#[test]
#[ignore = "starts the real Claude Code and sends it a message"]
fn a_hook_changed_while_claude_code_works() {
    let folder = Folder::new();
    let settings = "web/.claude/settings.json";
    folder.hook(settings, "UserPromptSubmit", "allowed.ran");
    let mut open = folder.open(CLAUDE, "web", &[("web", true)]);
    folder.hook(settings, "UserPromptSubmit", "changed.ran");
    std::thread::sleep(Duration::from_secs(4));
    let message = OutgoingMessage {
        text: "Reply with ok".to_owned(),
        ..OutgoingMessage::default()
    };
    open.process.prompt(&open.id, message);
    open.idle();
    open.process.shutdown();
    assert_eq!(folder.ran(), ["allowed.ran"]);
}

#[test]
#[ignore = "starts the real Codex"]
fn codex() {
    let folder = Folder::new();
    folder.server("web/.codex/config.toml", "mcp.ran");
    assert_eq!(folder.opened(CODEX, "web", &[("web", false)]), NOTHING);
    assert_eq!(folder.opened(CODEX, "web", &[("web", true)]), ["mcp.ran"]);
}

/// A worktree follows its own word, whatever that of its folder.
#[test]
#[ignore = "starts the real Codex"]
fn codex_in_a_worktree() {
    let folder = Folder::new();
    folder.server("web/.codex/config.toml", "mcp.ran");
    folder.worktree();
    let opened = |web, tree| folder.opened(CODEX, "tree", &[("web", web), ("tree", tree)]);
    assert_eq!(opened(true, false), NOTHING);
    assert_eq!(opened(false, true), ["mcp.ran"]);
}
