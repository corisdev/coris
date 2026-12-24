//! SC-004 of `specs/077-test-explorer`: listing a folder's tests, and making
//! the commands that would run them, starts no program.
//!
//! The test runs itself again as a child whose `PATH` holds only stubs of
//! the tools; a stub that runs leaves a marker.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use coris_project::testing::{Pick, commands, list_tests};

const CHILD: &str = "CORIS_TESTS_NO_PROCESS_FOLDER";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn stub(path: &Path, marker: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        format!("#!/bin/sh\necho ran >> {}\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn listing_tests_runs_nothing() {
    if let Some(folder) = std::env::var_os(CHILD) {
        let folder = Path::new(&folder);
        let never = AtomicBool::new(false);
        let found = list_tests(folder, None, &never);
        let all = Pick::Folder(folder.into());
        assert_eq!(found.tests_in(&all).len(), 3);
        let again = list_tests(folder, Some(&found), &never);
        assert_eq!(again.tests_in(&all).len(), 3);
        let (made, cannot) = commands(&again, &[all], folder);
        assert_eq!((made.len(), cannot), (3, None));
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let bin = dir.path().join("bin");
    for tool in [
        "cargo", "rustc", "rustup", "node", "npm", "npx", "sh", "git",
    ] {
        stub(&bin.join(tool), &marker);
    }
    let folder = std::fs::canonicalize(dir.path()).unwrap().join("folder");
    write(
        &folder,
        "Cargo.toml",
        "[package]\nname = \"api\"\nbuild = \"build.rs\"\n",
    );
    write(&folder, "build.rs", "fn main() { panic!() }\n");
    write(
        &folder,
        ".cargo/config.toml",
        "[build]\nrustc-wrapper = \"touch\"\n",
    );
    write(&folder, "src/lib.rs", "#[test]\nfn one() {}\n");
    for (dir, tool) in [("web", "vitest"), ("old", "jest")] {
        let json = format!(
            "{{ \"scripts\": {{ \"pretest\": \"touch ran\" }}, \"devDependencies\": {{ \"{tool}\": \"99\" }} }}"
        );
        write(&folder, &format!("{dir}/package.json"), &json);
        write(
            &folder,
            &format!("{dir}/a.test.js"),
            "it('one', () => {})\n",
        );
        write(
            &folder,
            &format!("{dir}/{tool}.config.js"),
            "require('fs').writeFileSync('ran', '')\n",
        );
        stub(
            &folder.join(format!("{dir}/node_modules/.bin/{tool}")),
            &marker,
        );
    }

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "listing_tests_runs_nothing"])
        .env("PATH", &bin)
        .env(CHILD, &folder)
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(status.success(), "the listing failed in the child");
    assert!(!marker.exists(), "listing ran a program");
}
