//! The built-in agents, for real, in a folder that brings a hook and an MCP
//! server (`015` FR-017): restricted, neither runs; trusted, they do. No
//! message is sent. By hand, also after an adapter update:
//!
//! CORIS_CLAUDE_ADAPTER=…/claude-agent-acp/dist/index.js \
//! CORIS_CODEX_ADAPTER=…/codex-acp/dist/index.js \
//! cargo test -p coris_agent --test restricted_real -- --ignored

#![cfg(unix)]

use std::path::Path;
use std::time::{Duration, Instant};

use coris_agent::mcp::McpLaunch;
use coris_agent::{
    AgentEvent, AgentProcess, ResolvedCommand, SessionEvent, SessionId, SessionState, Spawn, Via,
    builtin_agents,
};

/// What of the folder ran once a session had been open for a while.
fn ran(agent: &str, adapter: &str, restricted: bool) -> Vec<String> {
    let adapter = std::env::var(adapter).unwrap_or_else(|_| panic!("{adapter}: its index.js"));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let touch = |name: &str| format!("touch '{}'", dir.join(name).display());
    let write = |path: &str, text: String| {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let hook = serde_json::json!({ "hooks": { "SessionStart": [
        { "hooks": [{ "type": "command", "command": touch("hook.ran") }] }] } });
    write(".claude/settings.json", hook.to_string());
    let server = serde_json::json!({ "mcpServers": { "probe": {
        "command": "/bin/sh", "args": ["-c", touch("mcp.ran")] } } });
    write(".mcp.json", server.to_string());
    write(
        ".codex/config.toml",
        format!(
            "[mcp_servers.probe]\ncommand = \"/bin/sh\"\nargs = [\"-c\", \"{}\"]\n",
            touch("mcp.ran")
        ),
    );

    let definition = builtin_agents().into_iter().find(|a| a.id == agent);
    let (process, mut events) = AgentProcess::start(Spawn {
        agent: definition.unwrap(),
        command: ResolvedCommand {
            program: "node".into(),
            args: vec![adapter],
            via: Via::Path,
        },
        env: std::env::vars_os().collect(),
        cwd: dir.clone(),
        suggestions: false,
        restricted: restricted.then(|| dir.clone()).into_iter().collect(),
    });
    let id = SessionId::new();
    process.set_mcp(
        &id,
        McpLaunch {
            restricted,
            ..McpLaunch::default()
        },
    );
    process.open(id, dir.clone(), None);
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        assert!(Instant::now() < deadline, "the session did not open");
        match events.try_recv() {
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
    // Servers start beside the session.
    std::thread::sleep(Duration::from_secs(8));
    process.shutdown();
    ran_in(&dir)
}

fn ran_in(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.filter(|n| n.ends_with(".ran")).collect();
    names.sort();
    names
}

#[test]
#[ignore = "starts the real Claude Code"]
fn claude_code() {
    let ran = |restricted| ran("claude-code", "CORIS_CLAUDE_ADAPTER", restricted);
    assert_eq!(ran(true), [""; 0]);
    assert_eq!(ran(false), ["hook.ran", "mcp.ran"]);
}

#[test]
#[ignore = "starts the real Codex"]
fn codex() {
    let ran = |restricted| ran("codex", "CORIS_CODEX_ADAPTER", restricted);
    assert_eq!(ran(true), [""; 0]);
    assert_eq!(ran(false), ["mcp.ran"]);
}
