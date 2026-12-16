//! The sources fewer folders have: `Taskfile.yml`, Compose services,
//! Composer scripts, Deno tasks, `pyproject.toml` scripts and Terraform
//! directories. Each reads its file; nothing is run.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use saphyr::{LoadableYamlNode as _, Yaml};
use serde_json::Value;

use super::npm::{json_key_line, json_object};
use super::{TaskDef, line_after};

/// Terraform directories are looked for this many levels under the folder.
const TERRAFORM_DEPTH: usize = 3;

/// The names of the mapping at `section` of a YAML document, with each
/// entry's value.
fn yaml_entries<'a>(docs: &'a [Yaml<'a>], section: &str) -> Vec<(&'a str, &'a Yaml<'a>)> {
    docs.first()
        .and_then(|doc| doc.as_mapping_get(section))
        .and_then(Yaml::as_mapping)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.as_str()?, value)))
        .collect()
}

/// The line of `name:` at or after the line that opens `section:`.
fn yaml_key_line(text: &str, section: &str, name: &str) -> u32 {
    let section = format!("{section}:");
    let starts = |line: &str, key: &str| {
        let line = line.trim_start();
        [key, &format!("\"{key}\""), &format!("'{key}'")]
            .iter()
            .any(|k| line.strip_prefix(*k).is_some_and(|r| r.starts_with(':')))
    };
    line_after(text, |l| l.starts_with(&section), |l| starts(l, name))
}

/// One task per entry of `tasks`, shown with its first command, else its
/// description. Internal tasks cannot be run by name and are left out.
pub fn taskfile_tasks(text: &str) -> Result<Vec<TaskDef>, String> {
    let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
    let mut tasks = Vec::new();
    for (name, value) in yaml_entries(&docs, "tasks") {
        let field = |key: &str| value.as_mapping_get(key);
        if field("internal").and_then(Yaml::as_bool) == Some(true) {
            continue;
        }
        // A task is a mapping, or just its commands.
        let first = field("cmds")
            .or(value.is_sequence().then_some(value))
            .and_then(|cmds| cmds.as_sequence_get(0))
            .or(field("cmd"))
            .or(value.is_string().then_some(value));
        let shown = first
            .and_then(|cmd| cmd.as_str().or_else(|| cmd.as_mapping_get("cmd")?.as_str()))
            .or(field("desc").and_then(Yaml::as_str));
        let mut task = TaskDef::new(name, format!("task {name}"));
        if let Some(shown) = shown {
            task.shown = shown.lines().next().unwrap_or_default().trim().to_string();
        }
        task.line = yaml_key_line(text, "tasks", name);
        tasks.push(task);
    }
    Ok(tasks)
}

/// One task per service: `docker compose up <service>`.
pub fn compose_tasks(text: &str) -> Result<Vec<TaskDef>, String> {
    let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
    Ok(yaml_entries(&docs, "services")
        .into_iter()
        .map(|(name, _)| {
            let mut task = TaskDef::new(name, format!("docker compose up {name}"));
            task.line = yaml_key_line(text, "services", name);
            task
        })
        .collect())
}

/// What a JSON script runs: its text, or the first of a list.
fn script_text(script: &Value) -> Option<&str> {
    match script {
        Value::String(text) => Some(text),
        Value::Array(list) => list.first()?.as_str(),
        Value::Object(map) => map.get("command")?.as_str(),
        _ => None,
    }
}

/// One task per entry of `scripts` that is not an event hook (`pre-…`,
/// `post-…`), then the dimmed `install`.
pub fn composer_tasks(composer_json: &str) -> Result<Vec<TaskDef>, String> {
    let package = json_object(composer_json)?;
    let mut tasks = Vec::new();
    let scripts = package.get("scripts").and_then(Value::as_object);
    for (name, script) in scripts.into_iter().flatten() {
        if name.starts_with("pre-") || name.starts_with("post-") {
            continue;
        }
        let mut task = TaskDef::new(name, format!("composer run-script {name}"));
        if let Some(text) = script_text(script) {
            task.shown = text.to_string();
        }
        task.line = json_key_line(composer_json, "scripts", name);
        tasks.push(task);
    }
    let mut install = TaskDef::new("install", "composer install");
    install.shown = "install dependencies".into();
    install.dimmed = true;
    tasks.push(install);
    Ok(tasks)
}

/// One task per entry of `tasks` of a `deno.json` or `deno.jsonc`.
pub fn deno_tasks(deno_json: &str) -> Result<Vec<TaskDef>, String> {
    let config = json_object(deno_json)?;
    let mut tasks = Vec::new();
    let entries = config.get("tasks").and_then(Value::as_object);
    for (name, script) in entries.into_iter().flatten() {
        let mut task = TaskDef::new(name, format!("deno task {name}"));
        if let Some(text) = script_text(script) {
            task.shown = text.to_string();
        }
        task.line = json_key_line(deno_json, "tasks", name);
        tasks.push(task);
    }
    Ok(tasks)
}

/// The scripts of a `pyproject.toml`: the entry points of `[project.scripts]`
/// and `[tool.poetry.scripts]`, and the scripts of PDM and Hatch. Entry
/// points run through `uv run` when the folder has a `uv.lock`; the others
/// through the tool whose table declares them. A name is listed once.
pub fn pyproject_tasks(text: &str, uv: bool) -> Result<Vec<TaskDef>, String> {
    let project: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let entry_points = |tool: &'static str| if uv { "uv run " } else { tool };
    let tables: [(&[&str], &str); 4] = [
        (&["project", "scripts"], entry_points("")),
        (&["tool", "pdm", "scripts"], "pdm run "),
        (&["tool", "poetry", "scripts"], entry_points("poetry run ")),
        (
            &["tool", "hatch", "envs", "default", "scripts"],
            "hatch run ",
        ),
    ];
    let mut tasks: Vec<TaskDef> = Vec::new();
    for (path, runner) in tables {
        let mut table = Some(&project);
        for key in path {
            table = table.and_then(|t| t.get(*key)).and_then(|v| v.as_table());
        }
        let header = format!("[{}]", path.join("."));
        for (name, value) in table.into_iter().flatten() {
            // PDM's own options, not a script.
            if name.starts_with('_') || tasks.iter().any(|t| &t.name == name) {
                continue;
            }
            let mut task = TaskDef::new(name, format!("{runner}{name}"));
            let shown = match value {
                toml::Value::String(text) => Some(text.as_str()),
                toml::Value::Array(list) => list.first().and_then(|v| v.as_str()),
                toml::Value::Table(script) => ["cmd", "shell", "call"]
                    .iter()
                    .find_map(|key| script.get(*key)?.as_str()),
                _ => None,
            };
            if let Some(shown) = shown {
                task.shown = shown.to_string();
            }
            task.line = line_after(
                text,
                |l| l.trim() == header,
                |l| {
                    let l = l.trim_start().trim_start_matches(['"', '\'']);
                    l.strip_prefix(name.as_str()).is_some_and(|rest| {
                        rest.trim_start_matches(['"', '\'', ' ']).starts_with('=')
                    })
                },
            );
            tasks.push(task);
        }
    }
    Ok(tasks)
}

/// The directories holding `.tf` files: the folder and what is up to three
/// levels under it, sorted, with ignored and hidden paths skipped.
pub fn terraform_dirs(root: &Path) -> Vec<PathBuf> {
    let walker = WalkBuilder::new(root)
        .max_depth(Some(TERRAFORM_DEPTH + 1))
        .follow_links(false)
        .parents(false)
        .require_git(false)
        .build();
    let dirs: BTreeSet<PathBuf> = walker
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "tf"))
        .filter_map(|entry| Some(entry.path().parent()?.to_path_buf()))
        .collect();
    dirs.into_iter().collect()
}

/// What every Terraform directory offers; `apply` is confirmed first.
pub fn terraform_tasks() -> Vec<TaskDef> {
    let mut apply = TaskDef::new("apply", "terraform apply");
    apply.shown = "terraform apply \u{b7} asks first".into();
    apply.asks_first = true;
    vec![
        TaskDef::new("validate", "terraform validate"),
        TaskDef::new("plan", "terraform plan"),
        apply,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::tests::write;

    fn rows(tasks: &[TaskDef]) -> Vec<(&str, &str, &str, u32)> {
        tasks
            .iter()
            .map(|t| {
                (
                    t.name.as_str(),
                    t.shown.as_str(),
                    t.command.as_str(),
                    t.line,
                )
            })
            .collect()
    }

    #[test]
    fn a_taskfile_lists_its_tasks_with_the_first_command_or_the_description() {
        let text = "version: '3'\n\ntasks:\n  build:\n    cmds:\n      - go build ./...\n      - echo done\n  lint:\n    desc: Lint the code\n    deps: [build]\n  short: go vet ./...\n  list:\n    - cmd: go list\n  helper:\n    internal: true\n    cmds:\n      - echo no\n";
        let tasks = taskfile_tasks(text).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("build", "go build ./...", "task build", 4),
                ("lint", "Lint the code", "task lint", 8),
                ("short", "go vet ./...", "task short", 11),
                ("list", "go list", "task list", 12),
            ]
        );
    }

    #[test]
    fn a_compose_file_lists_its_services() {
        let text =
            "services:\n  db:\n    image: postgres\n  web:\n    build: .\n    depends_on: [db]\n";
        let tasks = compose_tasks(text).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("db", "docker compose up db", "docker compose up db", 2),
                ("web", "docker compose up web", "docker compose up web", 4),
            ]
        );
    }

    #[test]
    fn yaml_that_does_not_parse_is_an_error_and_a_file_without_the_section_is_empty() {
        assert!(taskfile_tasks("tasks:\n  build: [unclosed\n").is_err());
        assert!(compose_tasks("services: {db: [}\n").is_err());
        assert!(taskfile_tasks("version: '3'\n").unwrap().is_empty());
        assert!(compose_tasks("").unwrap().is_empty());
    }

    #[test]
    fn composer_lists_scripts_but_not_event_hooks() {
        let text = "{\n  \"scripts\": {\n    \"post-install-cmd\": \"@php artisan optimize\",\n    \"test\": \"phpunit\",\n    \"check\": [\"phpcs\", \"phpstan\"]\n  }\n}\n";
        let tasks = composer_tasks(text).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("test", "phpunit", "composer run-script test", 4),
                ("check", "phpcs", "composer run-script check", 5),
                ("install", "install dependencies", "composer install", 1),
            ]
        );
        assert!(tasks[2].dimmed);
        assert!(composer_tasks("{ \"scripts\": ").is_err());
    }

    #[test]
    fn deno_lists_tasks_of_json_with_comments() {
        let text = "{\n  // the dev server\n  \"tasks\": {\n    \"dev\": \"deno run -A main.ts\",\n    \"build\": { \"command\": \"deno compile main.ts\" }\n  }\n}\n";
        let tasks = deno_tasks(text).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("dev", "deno run -A main.ts", "deno task dev", 4),
                ("build", "deno compile main.ts", "deno task build", 5),
            ]
        );
        assert!(deno_tasks("{ \"tasks\": [ }").is_err());
    }

    #[test]
    fn pyproject_lists_each_tables_scripts_with_its_runner() {
        let text = "[project]\nname = \"app\"\n\n[project.scripts]\napp = \"app.cli:main\"\n\n[tool.pdm.scripts]\n_.env_file = \".env\"\ntest = \"pytest\"\nlint = { cmd = \"ruff check\" }\n\n[tool.poetry.scripts]\napp = \"app.cli:main\"\nserve = \"app.web:run\"\n\n[tool.hatch.envs.default.scripts]\ncov = [\"coverage run\", \"coverage report\"]\n";
        let tasks = pyproject_tasks(text, false).unwrap();
        assert_eq!(
            rows(&tasks),
            [
                ("app", "app.cli:main", "app", 5),
                ("test", "pytest", "pdm run test", 9),
                ("lint", "ruff check", "pdm run lint", 10),
                ("serve", "app.web:run", "poetry run serve", 14),
                ("cov", "coverage run", "hatch run cov", 17),
            ]
        );
        let with_uv = pyproject_tasks(text, true).unwrap();
        let commands: Vec<_> = with_uv.iter().map(|t| t.command.as_str()).collect();
        assert_eq!(
            commands,
            [
                "uv run app",
                "pdm run test",
                "pdm run lint",
                "uv run serve",
                "hatch run cov"
            ]
        );
        assert!(pyproject_tasks("[project\n", false).is_err());
        assert!(
            pyproject_tasks("[project]\nname = \"x\"\n", false)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn terraform_directories_stop_at_three_levels_and_skip_ignored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "main.tf", "");
        write(root, "envs/dev/main.tf", "");
        write(root, "envs/dev/vars.tf", "");
        write(root, "a/b/c/main.tf", "");
        write(root, "a/b/c/d/main.tf", "");
        write(root, ".gitignore", "vendor/\n");
        write(root, "vendor/mod/main.tf", "");
        write(root, ".terraform/modules/x/main.tf", "");
        write(root, "docs/readme.md", "");
        assert_eq!(
            terraform_dirs(root),
            [
                root.to_path_buf(),
                root.join("a/b/c"),
                root.join("envs/dev")
            ]
        );
    }

    #[test]
    fn terraform_apply_asks_first() {
        let tasks = terraform_tasks();
        assert_eq!(
            rows(&tasks),
            [
                ("validate", "terraform validate", "terraform validate", 1),
                ("plan", "terraform plan", "terraform plan", 1),
                (
                    "apply",
                    "terraform apply \u{b7} asks first",
                    "terraform apply",
                    1
                ),
            ]
        );
        assert!(tasks[2].asks_first && !tasks[1].asks_first);
    }
}
