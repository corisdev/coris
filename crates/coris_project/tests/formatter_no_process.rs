//! FR-001 and FR-018 of `specs/086-project-formatters`: finding a project's
//! formatter, and deciding about it, starts no program.
//!
//! The test runs itself again as a child whose `PATH` holds only stubs of
//! the tools; a stub that runs leaves a marker.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use coris_project::formatter::{Answer, Target, decide, find_all, prepare, version};

const CHILD: &str = "CORIS_FORMATTER_NO_PROCESS_FOLDER";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn finding_a_formatter_runs_nothing() {
    if let Some(folder) = std::env::var_os(CHILD) {
        let folder = Path::new(&folder);
        let all = find_all(folder);
        assert_eq!(all.len(), 3);
        assert_eq!(version(folder, &all[0]).as_deref(), Some("3.0.0"));
        let target = Target::new(folder, &folder.join("a.ts")).unwrap();
        let places = target.places();
        assert!(decide(true, None, &places, Path::new("a.ts")).ask.is_some());
        let answer = Answer::agree(None, &all[0], &all);
        let decision = decide(true, Some(&answer), &places, Path::new("a.ts"));
        assert!(prepare(&target, &decision.run.unwrap()).is_ok());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let trap = format!("#!/bin/sh\necho ran >> {}\n", marker.display());
    for tool in ["node", "npm", "npx", "sh", "git", "prettier", "biome"] {
        write(dir.path(), &format!("bin/{tool}"), &trap);
        let path = dir.path().join("bin").join(tool);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let folder = std::fs::canonicalize(dir.path()).unwrap().join("web");
    let config = "require('fs').writeFileSync('ran', '')\n";
    write(&folder, "prettier.config.js", config);
    write(&folder, "oxfmt.config.ts", config);
    write(&folder, "biome.json", "{}");
    write(&folder, "a.ts", "");
    let package = r#"{ "version": "3.0.0", "bin": "cli.js" }"#;
    write(&folder, "node_modules/prettier/package.json", package);
    write(&folder, "node_modules/prettier/cli.js", &trap);

    let output = Command::new(std::env::current_exe().unwrap())
        .args(["finding_a_formatter_runs_nothing", "--exact"])
        .env(CHILD, &folder)
        .env("PATH", dir.path().join("bin"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!marker.exists(), "a tool ran");
    assert!(!folder.join("ran").exists(), "a configuration ran");
}
