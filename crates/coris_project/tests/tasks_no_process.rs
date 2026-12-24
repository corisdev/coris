//! SC-002 of `specs/033-tasks`: listing a folder's tasks starts no program.
//!
//! The test runs itself again as a child whose `PATH` holds only stubs of
//! the tools the sources name; a stub that runs leaves a marker.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use coris_project::tasks::{SourceState, list_folder};

const CHILD: &str = "CORIS_TASKS_NO_PROCESS_FOLDER";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn listing_every_source_runs_nothing() {
    if let Some(folder) = std::env::var_os(CHILD) {
        let listed = list_folder(Path::new(&folder), &[]);
        assert_eq!(listed.sources.len(), 15);
        for source in &listed.sources {
            // A source only its tool can list waits for Refresh.
            if source.kind.tool_listed() {
                assert_eq!(source.state, SourceState::NeedsRefresh, "{}", source.label);
                assert!(source.tasks.is_empty(), "{}", source.label);
            } else {
                assert_eq!(source.state, SourceState::Listed, "{}", source.label);
                assert!(!source.tasks.is_empty(), "{}", source.label);
            }
        }
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let marker = dir.path().join("ran");
    std::fs::create_dir_all(&bin).unwrap();
    let tools = [
        "cargo",
        "npm",
        "pnpm",
        "yarn",
        "bun",
        "just",
        "make",
        "sh",
        "task",
        "docker",
        "composer",
        "deno",
        "python",
        "uv",
        "terraform",
        "gradle",
        "mvn",
        "rake",
        "mix",
    ];
    for tool in tools {
        let stub = bin.join(tool);
        let script = format!("#!/bin/sh\necho {tool} >> {}\n", marker.display());
        std::fs::write(&stub, script).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let folder = dir.path().join("folder");
    write(
        &folder,
        "Cargo.toml",
        "[package]\nname = \"api\"\n\n[[bin]]\nname = \"seed\"\n",
    );
    write(
        &folder,
        ".vscode/tasks.json",
        r#"{ "tasks": [{ "label": "up", "type": "shell", "command": "touch ran",
            "runOptions": { "runOn": "folderOpen" } }] }"#,
    );
    write(&folder, "build.rs", "fn main() { panic!() }\n");
    write(&folder, "src/main.rs", "fn main() {}\n");
    write(
        &folder,
        ".cargo/config.toml",
        "[alias]\nci = \"test --all\"\n",
    );
    write(
        &folder,
        "package.json",
        "{ \"scripts\": { \"preinstall\": \"touch ran\", \"dev\": \"vite\" } }\n",
    );
    write(&folder, "pnpm-lock.yaml", "");
    write(
        &folder,
        "justfile",
        "x := `touch ran`\nmigrate:\n    touch ran\n",
    );
    write(
        &folder,
        "Makefile",
        "X := $(shell touch ran)\nbuild:\n\ttouch ran\n",
    );

    write(
        &folder,
        "Taskfile.yml",
        "tasks:\n  gen:\n    cmds: [touch ran]\n",
    );
    write(&folder, "compose.yaml", "services:\n  db:\n    image: x\n");
    write(
        &folder,
        "deno.json",
        "{ \"tasks\": { \"dev\": \"touch ran\" } }\n",
    );
    write(
        &folder,
        "pyproject.toml",
        "[project.scripts]\napp = \"app:main\"\n",
    );
    write(&folder, "uv.lock", "");
    write(
        &folder,
        "composer.json",
        "{ \"scripts\": { \"post-install-cmd\": \"touch ran\", \"test\": \"phpunit\" } }\n",
    );
    write(&folder, "envs/dev/main.tf", "");
    write(&folder, "build.gradle", "new File('ran').text = ''\n");
    for wrapper in ["gradlew", "mvnw"] {
        let path = folder.join(wrapper);
        std::fs::write(&path, "#!/bin/sh\ntouch ran\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    write(&folder, "pom.xml", "<project/>\n");
    write(&folder, "Rakefile", "File.write('ran', '')\n");
    write(&folder, "mix.exs", "File.write!(\"ran\", \"\")\n");

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "listing_every_source_runs_nothing"])
        .env("PATH", &bin)
        .env(CHILD, &folder)
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(status.success(), "the listing failed in the child");
    assert!(!marker.exists(), "listing ran a program");
    assert!(
        !folder.join("ran").exists(),
        "listing ran the folder's code"
    );
}
