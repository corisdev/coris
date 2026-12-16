//! Cargo: the commands every package has, its binaries, and the aliases of
//! `.cargo/config.toml`.

use toml::{Table, Value};

use super::{TaskDef, line_after};

/// The tasks of a `Cargo.toml`. `config` is the text of `.cargo/config.toml`
/// when there is one; `bin_files` are the files Cargo builds as binaries
/// without being told (`src/main.rs`, `src/bin/seed.rs`,
/// `src/bin/tool/main.rs`). A manifest without a package (only a workspace)
/// lists no binaries.
pub fn cargo_tasks(
    manifest: &str,
    config: Option<&str>,
    bin_files: &[String],
) -> Result<Vec<TaskDef>, String> {
    let table: Table = manifest
        .parse()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let mut tasks = vec![
        TaskDef::new("build", "cargo build"),
        TaskDef::new("test", "cargo test"),
        TaskDef::new("clippy", "cargo clippy --all-targets"),
    ];

    let package = table
        .get("package")
        .and_then(Value::as_table)
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str);
    if let Some(package) = package {
        let mut bins: Vec<(String, u32)> = Vec::new();
        let mut add = |name: &str, line: u32| {
            if !bins.iter().any(|(n, _)| n == name) {
                bins.push((name.to_string(), line));
            }
        };
        for file in bin_files {
            let parts: Vec<&str> = file.split('/').collect();
            match parts.as_slice() {
                ["src", "main.rs"] => add(package, 1),
                ["src", "bin", file] => add(file.trim_end_matches(".rs"), 1),
                ["src", "bin", dir, "main.rs"] => add(dir, 1),
                _ => {}
            }
        }
        let declared = table.get("bin").and_then(Value::as_array);
        for bin in declared.into_iter().flatten() {
            if let Some(name) = bin.get("name").and_then(Value::as_str) {
                let line = line_after(
                    manifest,
                    |l| l.trim() == "[[bin]]",
                    |l| {
                        let l = l.trim();
                        l.starts_with("name") && l.contains(&format!("\"{name}\""))
                    },
                );
                match bins.iter_mut().find(|(n, _)| n == name) {
                    Some(bin) => bin.1 = line,
                    None => bins.push((name.to_string(), line)),
                }
            }
        }
        for (name, line) in bins {
            let mut task = TaskDef::new(format!("run {name}"), format!("cargo run --bin {name}"));
            task.line = line;
            tasks.push(task);
        }
    }

    // A config that does not parse only loses its aliases.
    let aliases = config
        .and_then(|text| text.parse::<Table>().ok())
        .and_then(|t| t.get("alias").and_then(Value::as_table).cloned());
    for (name, value) in aliases.into_iter().flatten() {
        let expansion = match &value {
            Value::String(s) => s.clone(),
            Value::Array(words) => words
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            _ => continue,
        };
        let mut task = TaskDef::new(&name, format!("cargo {name}"));
        task.shown = format!("alias \u{b7} {expansion}");
        tasks.push(task);
    }
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(tasks: &[TaskDef]) -> Vec<(&str, &str)> {
        tasks
            .iter()
            .map(|t| (t.name.as_str(), t.shown.as_str()))
            .collect()
    }

    #[test]
    fn a_package_lists_its_commands_binaries_and_aliases() {
        let manifest = "[package]\nname = \"api\"\n\n[[bin]]\nname = \"api-server\"\npath = \"src/server.rs\"\n";
        let config = "[alias]\nci = \"xtask ci\"\nb = [\"build\", \"--release\"]\n";
        let files = ["src/main.rs", "src/bin/seed.rs", "src/bin/tool/main.rs"].map(String::from);
        let tasks = cargo_tasks(manifest, Some(config), &files).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("build", "cargo build"),
                ("test", "cargo test"),
                ("clippy", "cargo clippy --all-targets"),
                ("run api", "cargo run --bin api"),
                ("run seed", "cargo run --bin seed"),
                ("run tool", "cargo run --bin tool"),
                ("run api-server", "cargo run --bin api-server"),
                ("ci", "alias \u{b7} xtask ci"),
                ("b", "alias \u{b7} build --release"),
            ]
        );
        assert_eq!(tasks[7].command, "cargo ci");
        // The declared binary points at its `name` line.
        assert_eq!(tasks[6].line, 5);
        assert!(tasks.iter().all(|t| !t.dimmed && !t.asks_first));
    }

    #[test]
    fn a_binary_both_found_and_declared_is_listed_once() {
        let manifest = "[package]\nname = \"api\"\n[[bin]]\nname = \"seed\"\n";
        let files = ["src/bin/seed.rs".to_string()];
        let tasks = cargo_tasks(manifest, None, &files).unwrap();
        assert_eq!(tasks.len(), 4);
        assert_eq!(tasks[3].line, 4);
    }

    #[test]
    fn a_workspace_only_manifest_lists_no_binaries() {
        let manifest = "[workspace]\nmembers = [\"crates/*\"]\n";
        let tasks = cargo_tasks(manifest, None, &["src/main.rs".to_string()]).unwrap();
        assert_eq!(tasks.len(), 3);
    }

    #[test]
    fn bad_toml_is_an_error_and_a_bad_config_only_loses_aliases() {
        assert!(cargo_tasks("[package\nname = ", None, &[]).is_err());
        let tasks = cargo_tasks("[package]\nname = \"a\"\n", Some("[alias\n"), &[]).unwrap();
        assert_eq!(tasks.len(), 3);
    }
}
