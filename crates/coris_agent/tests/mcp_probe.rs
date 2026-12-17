//! The probe against `coris-fake-mcp-server` as a real subprocess (`051`
//! T009): two pages of tools, the folder it starts in, and how it fails.
#![cfg(unix)]

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use coris_agent::CommandLookup;
use coris_agent::mcp::{Layer, Level, ProbeState, Server, merge, probe};

const FAKE: &str = env!("CARGO_BIN_EXE_coris-fake-mcp-server");

fn server(entry: serde_json::Value, level: Level) -> Server {
    let list = serde_json::json!([entry]);
    merge(&[Layer {
        level,
        file: None,
        servers: Some(&list),
    }])
    .remove(0)
}

fn env(extra: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = vec![("PATH".into(), "/usr/bin:/bin".into())];
    env.extend(extra.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    env
}

fn run(
    mode: &str,
    cwd: &Path,
    extra: &[(&str, &str)],
    timeout: Duration,
) -> coris_agent::mcp::ProbeResult {
    let s = server(
        serde_json::json!({
            "name": "fake", "command": FAKE, "args": [mode],
            "env": { "MCP_TOKEN": "${env:SECRET}", "MCP_PLAIN": "visible" }
        }),
        Level::Folder(cwd.to_path_buf()),
    );
    let e = env(extra);
    let lookup = CommandLookup::new(&e, cwd.join("agents"));
    probe(&s, cwd, &e, &lookup, timeout)
}

#[test]
fn lists_every_page_of_tools_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let result = run(
        "normal",
        &cwd,
        &[("SECRET", "tok-abcdef")],
        Duration::from_secs(10),
    );
    let ProbeState::Running { tools, .. } = &result.state else {
        panic!("{result:?}");
    };
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["echo", "add", "delete"]);
    assert_eq!(tools[0].description, "Echo the input");
    assert!(
        result
            .log
            .iter()
            .any(|l| l == &format!("started in {}", cwd.display())),
        "{:?}",
        result.log
    );
}

#[test]
fn what_it_prints_is_masked() {
    let dir = tempfile::tempdir().unwrap();
    let result = run(
        "env",
        dir.path(),
        &[("SECRET", "tok-abcdef")],
        Duration::from_secs(10),
    );
    assert!(matches!(result.state, ProbeState::Running { .. }));
    assert!(
        result.log.iter().any(|l| l == "MCP_TOKEN=***"),
        "{:?}",
        result.log
    );
    assert!(result.log.iter().any(|l| l == "MCP_PLAIN=visible"));
    assert!(!result.log.iter().any(|l| l.contains("tok-abcdef")));
}

#[test]
fn failures_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let secret = [("SECRET", "tok-abcdef")];
    let reason = |r: coris_agent::mcp::ProbeResult| match r.state {
        ProbeState::Failed { reason, .. } => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        reason(run("exit", dir.path(), &secret, Duration::from_secs(10))),
        "Exited with code 1: Error: DATABASE_URL is not set"
    );
    let started = Instant::now();
    assert_eq!(
        reason(run(
            "silent",
            dir.path(),
            &secret,
            Duration::from_millis(500)
        )),
        "Did not answer in 1 s."
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        reason(run("garbage", dir.path(), &secret, Duration::from_secs(10))),
        "Not an MCP server: hello from a server that is not MCP"
    );
    assert_eq!(
        reason(run("normal", dir.path(), &[], Duration::from_secs(10))),
        "SECRET is not set."
    );

    let missing = server(
        serde_json::json!({ "name": "m", "command": "uvx", "args": ["x"] }),
        Level::User,
    );
    let e = env(&[("PATH", "/nowhere")]);
    let lookup = CommandLookup::new(&e, dir.path().join("agents"));
    let result = probe(&missing, dir.path(), &e, &lookup, Duration::from_secs(5));
    assert_eq!(reason(result.clone()), "uvx was not found.");
    assert_eq!(result.log, ["uvx was not found."]);
}
