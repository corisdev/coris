//! npm scripts: the `scripts` of a `package.json`, run with the package
//! manager the folder's lockfile names.

use std::path::Path;

use serde_json::Value;

use super::{TaskDef, line_after};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl PackageManager {
    /// The manager whose lockfile is in `root`; npm when there is none.
    pub fn of(root: &Path) -> Self {
        let has = |name: &str| root.join(name).is_file();
        if has("pnpm-lock.yaml") {
            Self::Pnpm
        } else if has("yarn.lock") {
            Self::Yarn
        } else if has("bun.lock") || has("bun.lockb") {
            Self::Bun
        } else {
            Self::Npm
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }
}

/// Parses JSON, with or without comments, into an object.
pub(crate) fn json_object(text: &str) -> Result<serde_json::Map<String, Value>, String> {
    let value: Value =
        jsonc_parser::parse_to_serde_value(text, &jsonc_parser::ParseOptions::default())
            .map_err(|e| e.to_string())?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err("not a JSON object".into()),
    }
}

/// The line of `"name":` at or after the line that opens `"section"`.
pub(crate) fn json_key_line(text: &str, section: &str, name: &str) -> u32 {
    let section = format!("\"{section}\"");
    let key = format!("\"{name}\"");
    line_after(
        text,
        |l| l.contains(&section),
        |l| {
            l.find(&key)
                .is_some_and(|at| l[at + key.len()..].trim_start().starts_with(':'))
        },
    )
}

/// One task per entry of `scripts`, in the file's order, then the dimmed
/// `install` every package has.
pub fn npm_tasks(package_json: &str, manager: PackageManager) -> Result<Vec<TaskDef>, String> {
    let package = json_object(package_json)?;
    let pm = manager.program();
    let mut tasks = Vec::new();
    let scripts = package.get("scripts").and_then(Value::as_object);
    for (name, script) in scripts.into_iter().flatten() {
        let Some(script) = script.as_str() else {
            continue;
        };
        let mut task = TaskDef::new(name, format!("{pm} run {name}"));
        task.shown = script.to_string();
        task.line = json_key_line(package_json, "scripts", name);
        tasks.push(task);
    }
    let mut install = TaskDef::new("install", format!("{pm} install"));
    install.shown = "install dependencies".into();
    install.dimmed = true;
    tasks.push(install);
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_list_in_file_order_with_install_last() {
        let text = "{\n  \"name\": \"web\",\n  \"scripts\": {\n    \"dev\": \"vite\",\n    \"build\": \"tsc && vite build\"\n  }\n}\n";
        let tasks = npm_tasks(text, PackageManager::Pnpm).unwrap();
        let rows: Vec<_> = tasks
            .iter()
            .map(|t| {
                (
                    t.name.as_str(),
                    t.shown.as_str(),
                    t.command.as_str(),
                    t.line,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("dev", "vite", "pnpm run dev", 4),
                ("build", "tsc && vite build", "pnpm run build", 5),
                ("install", "install dependencies", "pnpm install", 1),
            ]
        );
        assert!(tasks[2].dimmed && !tasks[0].dimmed);
    }

    #[test]
    fn a_package_without_scripts_still_offers_install() {
        let tasks = npm_tasks("{ \"name\": \"x\" }", PackageManager::Npm).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].command, "npm install");
    }

    #[test]
    fn bad_json_is_an_error() {
        assert!(npm_tasks("{ \"scripts\": {", PackageManager::Npm).is_err());
        assert!(npm_tasks("[]", PackageManager::Npm).is_err());
    }

    #[test]
    fn the_lockfile_names_the_manager() {
        for (lock, manager) in [
            ("pnpm-lock.yaml", PackageManager::Pnpm),
            ("yarn.lock", PackageManager::Yarn),
            ("bun.lock", PackageManager::Bun),
            ("bun.lockb", PackageManager::Bun),
            ("package-lock.json", PackageManager::Npm),
        ] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(lock), "").unwrap();
            assert_eq!(PackageManager::of(dir.path()), manager, "{lock}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(PackageManager::of(dir.path()), PackageManager::Npm);
    }
}
