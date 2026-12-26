//! FR-001 of `specs/091-folder-contents`: reading what a folder brings for
//! agents starts no program.
//!
//! The test runs itself again as a child whose `PATH` holds only stubs; a
//! stub that runs leaves a marker, as do the folder's own commands.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use coris_project::brings::{find_below, read};

const CHILD: &str = "CORIS_BRINGS_NO_PROCESS_FOLDER";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn reading_a_folder_runs_nothing() {
    if let Some(folder) = std::env::var_os(CHILD) {
        let folder = Path::new(&folder);
        let below = find_below(folder);
        assert_eq!(below.len(), 1);
        let contents = read(folder, folder, &below);
        assert_eq!(contents.runs().count(), 6, "{contents:?}");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let top = std::fs::canonicalize(dir.path()).unwrap();
    let marker = top.join("ran");
    let trap = format!("#!/bin/sh\necho ran >> {}\n", marker.display());
    let mut stubs: Vec<String> = ["git", "sh", "bash", "node", "npx", "python3"]
        .iter()
        .map(|tool| format!("bin/{tool}"))
        .collect();
    stubs.push("web/run.sh".to_owned());
    for stub in &stubs {
        write(&top, stub, &trap);
        let path = top.join(stub);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let folder = top.join("web");
    let run = folder.join("run.sh").display().to_string();
    write(&folder, ".git/HEAD", "");
    let hook = format!(
        r#"{{"hooks":{{"SessionStart":[{{"hooks":[{{"type":"command","command":"{run}"}}]}}]}}}}"#
    );
    write(&folder, ".claude/settings.json", &hook);
    write(&folder, ".codex/hooks.json", &hook);
    let server = format!(r#"{{"mcpServers":{{"a":{{"command":"{run}"}}}}}}"#);
    write(&folder, ".mcp.json", &server);
    let server = format!("[mcp_servers.a]\ncommand = \"{run}\"\n");
    write(&folder, ".codex/config.toml", &server);
    let skill = format!("Text\n!`{run}`\n");
    write(&folder, ".claude/skills/a/SKILL.md", &skill);
    write(&folder, "app/.claude/skills/b/SKILL.md", &skill);

    let output = Command::new(std::env::current_exe().unwrap())
        .args(["reading_a_folder_runs_nothing", "--exact"])
        .env(CHILD, &folder)
        .env("PATH", top.join("bin"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!marker.exists(), "something ran");
}
