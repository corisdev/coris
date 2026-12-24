//! The tasks a folder already defines (`specs/033-tasks`): Cargo, npm
//! scripts, `justfile`, `Makefile` and the sources of [`more`]. Listing only
//! reads files; nothing from the folder is run here. The sources only their
//! tool can list come from a cache that [`tool`] fills on Refresh. Runs of a
//! task are tracked in [`runs`].

mod cargo;
mod chain;
pub(crate) mod fill;
mod just;
mod make;
mod more;
pub(crate) mod npm;
pub mod runs;
mod tool;
mod vscode;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub use cargo::cargo_tasks;
pub use chain::{Chain, Ended, Next, Step};
pub use fill::{Environment, Launch, OpenFile, Values};
pub use just::just_tasks;
pub use make::make_tasks;
pub use more::{
    compose_tasks, composer_tasks, deno_tasks, pyproject_tasks, taskfile_tasks, terraform_dirs,
    terraform_tasks,
};
pub use npm::{PackageManager, npm_tasks};
pub use runs::{NewRun, RunId, RunList, RunState, TaskRun, dir_in_worktree, duration_text};
pub use tool::{
    TOOL_LIMIT, ToolError, compose_running, gradle_output, list_with_tool, mix_output, rake_output,
};
pub use vscode::{Custom, Input, InputKind, TASKS_JSON, vscode_tasks};

/// Separates a folder root from a source file in a collapsed-row key.
pub const KEY_SEPARATOR: char = '\u{1f}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// `.vscode/tasks.json`.
    Vscode,
    Cargo,
    Npm,
    Just,
    Make,
    Taskfile,
    Compose,
    Deno,
    Pyproject,
    Composer,
    Gradle,
    Maven,
    Rake,
    Mix,
    Terraform,
}

impl SourceKind {
    /// The name on the source's row.
    pub fn label(self) -> &'static str {
        match self {
            Self::Vscode => "Tasks",
            Self::Cargo => "Cargo",
            Self::Npm => "npm scripts",
            Self::Just => "justfile",
            Self::Make => "Makefile",
            Self::Taskfile => "Taskfile",
            Self::Compose => "Compose",
            Self::Deno => "Deno",
            Self::Pyproject => "pyproject",
            Self::Composer => "Composer",
            Self::Gradle => "Gradle",
            Self::Maven => "Maven",
            Self::Rake => "Rake",
            Self::Mix => "Mix",
            Self::Terraform => "Terraform",
        }
    }

    /// Listed by running its tool, on Refresh only.
    pub fn tool_listed(self) -> bool {
        matches!(self, Self::Gradle | Self::Maven | Self::Rake | Self::Mix)
    }

    /// The program that runs the source's tasks.
    pub fn tool(self) -> &'static str {
        match self {
            Self::Vscode => "code",
            Self::Cargo => "cargo",
            Self::Npm => "npm",
            Self::Just => "just",
            Self::Make => "make",
            Self::Taskfile => "task",
            Self::Compose => "docker",
            Self::Deno => "deno",
            Self::Pyproject => "python",
            Self::Composer => "composer",
            Self::Gradle => "gradle",
            Self::Maven => "mvn",
            Self::Rake => "rake",
            Self::Mix => "mix",
            Self::Terraform => "terraform",
        }
    }
}

/// One task a source declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDef {
    pub name: String,
    /// The muted text after the name: the command, or what it stands for.
    pub shown: String,
    /// What the shell runs.
    pub command: String,
    /// The 1-based line of the source's file that declares it.
    pub line: u32,
    /// Offered by the tool rather than declared by the project.
    pub dimmed: bool,
    /// Confirmed in a dialog before it runs.
    pub asks_first: bool,
    /// What `tasks.json` says beyond this; `None` for the other sources.
    pub custom: Option<Box<Custom>>,
}

impl TaskDef {
    fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        let command = command.into();
        Self {
            name: name.into(),
            shown: command.clone(),
            command,
            line: 1,
            dimmed: false,
            asks_first: false,
            custom: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceState {
    Listed,
    /// The file does not parse; `reason` is for the tooltip.
    Unreadable {
        reason: String,
    },
    /// A tool-listed source that was never listed.
    NeedsRefresh,
    /// Listed from the cache, and the build file changed since.
    Stale,
    ToolMissing,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSource {
    pub kind: SourceKind,
    /// The defining file, absolute.
    pub file: PathBuf,
    /// Where its tasks run.
    pub dir: PathBuf,
    pub label: String,
    /// The muted text after the label.
    pub detail: String,
    pub state: SourceState,
    pub tasks: Vec<TaskDef>,
}

/// The sources of one workspace folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTasks {
    pub root: PathBuf,
    /// The main language, as a hint beside the folder's name.
    pub language: Option<&'static str>,
    pub sources: Vec<TaskSource>,
}

/// The tasks saved for a tool-listed source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedSource {
    pub kind: SourceKind,
    /// The build file's modification time when listed, in seconds.
    pub mtime: i64,
    pub tasks: Vec<TaskDef>,
}

/// Identifies a task across listings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TaskKey {
    pub folder: PathBuf,
    /// The source's file, relative to the folder.
    pub file: PathBuf,
    pub name: String,
}

impl TaskKey {
    pub fn of(folder: &Path, source: &TaskSource, task: &TaskDef) -> Self {
        Self {
            folder: folder.to_path_buf(),
            file: source
                .file
                .strip_prefix(folder)
                .unwrap_or(&source.file)
                .to_path_buf(),
            name: task.name.clone(),
        }
    }
}

/// The 1-based number of the first line `found` accepts at or after the
/// first line `anchor` accepts, else 1.
pub(crate) fn line_after(
    text: &str,
    anchor: impl Fn(&str) -> bool,
    found: impl Fn(&str) -> bool,
) -> u32 {
    let mut anchored = false;
    for (ix, line) in text.lines().enumerate() {
        anchored = anchored || anchor(line);
        if anchored && found(line) {
            return ix as u32 + 1;
        }
    }
    1
}

fn first_file(root: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().map(|n| root.join(n)).find(|p| p.is_file())
}

fn source(
    kind: SourceKind,
    file: PathBuf,
    root: &Path,
    tasks: Result<Vec<TaskDef>, String>,
) -> TaskSource {
    let detail = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (state, tasks) = match tasks {
        Ok(tasks) => (SourceState::Listed, tasks),
        Err(reason) => (SourceState::Unreadable { reason }, Vec::new()),
    };
    TaskSource {
        kind,
        file,
        dir: root.to_path_buf(),
        label: kind.label().to_string(),
        detail,
        state,
        tasks,
    }
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// A file's modification time in seconds, 0 when it cannot be read: what a
/// tool-listed source's cache is compared with.
pub fn file_mtime(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs() as i64)
}

/// The files Cargo builds as binaries without being told: `src/main.rs`,
/// `src/bin/*.rs` and `src/bin/*/main.rs`, relative to the folder.
fn cargo_bin_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    if root.join("src").join("main.rs").is_file() {
        files.push("src/main.rs".to_string());
    }
    let mut bins: Vec<String> = std::fs::read_dir(root.join("src").join("bin"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if path.is_dir() {
                path.join("main.rs")
                    .is_file()
                    .then(|| format!("src/bin/{name}/main.rs"))
            } else {
                name.ends_with(".rs").then(|| format!("src/bin/{name}"))
            }
        })
        .collect();
    bins.sort();
    files.extend(bins);
    files
}

/// Reads the folder's task sources. Only reads files and directories: never
/// starts a program. `cached` are the tool-listed tasks saved for the folder.
pub fn list_folder(root: &Path, cached: &[CachedSource]) -> FolderTasks {
    let mut sources = Vec::new();
    let mut language = None;
    let mut hint = |lang: &'static str| {
        language.get_or_insert(lang);
    };

    let file: PathBuf = [root]
        .into_iter()
        .chain(TASKS_JSON.map(Path::new))
        .collect();
    if file.is_file() {
        let tasks = read(&file).and_then(|text| vscode_tasks(&text, root));
        let mut listed = source(SourceKind::Vscode, file, root, tasks);
        listed.detail = TASKS_JSON.join("/");
        sources.push(listed);
    }
    if let Some(file) = first_file(root, &["Cargo.toml"]) {
        let config = first_file(&root.join(".cargo"), &["config.toml", "config"])
            .and_then(|p| std::fs::read_to_string(p).ok());
        let tasks = read(&file)
            .and_then(|text| cargo_tasks(&text, config.as_deref(), &cargo_bin_files(root)));
        sources.push(source(SourceKind::Cargo, file, root, tasks));
        hint("Rust");
    }
    if let Some(file) = first_file(root, &["package.json"]) {
        let manager = PackageManager::of(root);
        let tasks = read(&file).and_then(|text| npm_tasks(&text, manager));
        sources.push(source(SourceKind::Npm, file, root, tasks));
        hint(if root.join("tsconfig.json").is_file() {
            "TypeScript"
        } else {
            "JavaScript"
        });
    }
    if let Some(file) = first_file(root, &["justfile", "Justfile", ".justfile"]) {
        let tasks = read(&file).map(|text| just_tasks(&text));
        let mut just = source(SourceKind::Just, file, root, tasks);
        // The label already is the file's name.
        if just.detail == just.label {
            just.detail.clear();
        }
        sources.push(just);
    }
    if let Some(file) = first_file(root, &["Makefile", "makefile", "GNUmakefile"]) {
        let tasks = read(&file).map(|text| make_tasks(&text));
        let mut make = source(SourceKind::Make, file, root, tasks);
        if make.detail == make.label {
            make.detail.clear();
        }
        sources.push(make);
    }
    let taskfiles = [
        "Taskfile.yml",
        "Taskfile.yaml",
        "Taskfile.dist.yml",
        "Taskfile.dist.yaml",
    ];
    if let Some(file) = first_file(root, &taskfiles) {
        let tasks = read(&file).and_then(|text| taskfile_tasks(&text));
        sources.push(source(SourceKind::Taskfile, file, root, tasks));
    }
    let compose_files = [
        "compose.yaml",
        "compose.yml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ];
    if let Some(file) = first_file(root, &compose_files) {
        let tasks = read(&file).and_then(|text| compose_tasks(&text));
        sources.push(source(SourceKind::Compose, file, root, tasks));
    }
    if let Some(file) = first_file(root, &["deno.json", "deno.jsonc"]) {
        let tasks = read(&file).and_then(|text| deno_tasks(&text));
        sources.push(source(SourceKind::Deno, file, root, tasks));
        hint("TypeScript");
    }
    if let Some(file) = first_file(root, &["pyproject.toml"]) {
        let uv = root.join("uv.lock").is_file();
        let tasks = read(&file).and_then(|text| pyproject_tasks(&text, uv));
        sources.push(source(SourceKind::Pyproject, file, root, tasks));
        hint("Python");
    }
    if let Some(file) = first_file(root, &["composer.json"]) {
        let tasks = read(&file).and_then(|text| composer_tasks(&text));
        sources.push(source(SourceKind::Composer, file, root, tasks));
        hint("PHP");
    }
    // Only their tool can list these: what Refresh saved, or nothing yet.
    let tool_listed: [(SourceKind, &[&str]); 4] = [
        (SourceKind::Gradle, &["build.gradle", "build.gradle.kts"]),
        (SourceKind::Maven, &["pom.xml"]),
        (SourceKind::Rake, &["Rakefile"]),
        (SourceKind::Mix, &["mix.exs"]),
    ];
    for (kind, names) in tool_listed {
        let Some(file) = first_file(root, names) else {
            continue;
        };
        hint(match kind {
            SourceKind::Gradle if file.extension().is_some_and(|e| e == "kts") => "Kotlin",
            SourceKind::Rake => "Ruby",
            SourceKind::Mix => "Elixir",
            _ => "Java",
        });
        let mtime = file_mtime(&file);
        let mut listed = source(kind, file, root, Ok(Vec::new()));
        match cached.iter().find(|c| c.kind == kind) {
            Some(cache) => {
                listed.tasks = cache.tasks.clone();
                if cache.mtime != mtime {
                    listed.state = SourceState::Stale;
                }
            }
            None => listed.state = SourceState::NeedsRefresh,
        }
        sources.push(listed);
    }
    for dir in terraform_dirs(root) {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "tf"))
            .collect();
        files.sort();
        let Some(file) = files.into_iter().next() else {
            continue;
        };
        let mut terraform = source(SourceKind::Terraform, file, &dir, Ok(terraform_tasks()));
        // Named by its directory, in the folder's own separators.
        let place = dir.strip_prefix(root).unwrap_or(&dir).to_string_lossy();
        if !place.is_empty() {
            terraform.label = format!("Terraform {place}");
        }
        terraform.detail.clear();
        sources.push(terraform);
        hint("Terraform");
    }

    FolderTasks {
        root: root.to_path_buf(),
        language,
        sources,
    }
}

/// The key of a folder's row in the collapsed set.
pub fn folder_key(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

/// The key of a source's row in the collapsed set.
pub fn source_key(root: &Path, file: &Path) -> String {
    format!(
        "{}{KEY_SEPARATOR}{}",
        root.to_string_lossy(),
        file.to_string_lossy()
    )
}

/// A row of the tree; the numbers index `folders`, then its sources and
/// their tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskRow {
    Folder {
        folder: usize,
        expanded: bool,
    },
    Source {
        folder: usize,
        source: usize,
        expanded: bool,
    },
    Task {
        folder: usize,
        source: usize,
        task: usize,
    },
}

/// The rows to draw. With a filter, only tasks whose name or command holds
/// it (in any letter case) stay, with their folder and source expanded.
pub fn tree_rows(
    folders: &[FolderTasks],
    collapsed: &BTreeSet<String>,
    filter: &str,
) -> Vec<TaskRow> {
    let needle = filter.trim().to_lowercase();
    let filtering = !needle.is_empty();
    let keeps = |task: &TaskDef| {
        !task.is_hidden()
            && (!filtering
                || task.name.to_lowercase().contains(&needle)
                || task.shown.to_lowercase().contains(&needle))
    };
    let mut rows = Vec::new();
    for (f, folder) in folders.iter().enumerate() {
        if filtering && !folder.sources.iter().any(|s| s.tasks.iter().any(keeps)) {
            continue;
        }
        let expanded = filtering || !collapsed.contains(&folder_key(&folder.root));
        rows.push(TaskRow::Folder {
            folder: f,
            expanded,
        });
        if !expanded {
            continue;
        }
        for (s, source) in folder.sources.iter().enumerate() {
            if filtering && !source.tasks.iter().any(keeps) {
                continue;
            }
            let expanded =
                filtering || !collapsed.contains(&source_key(&folder.root, &source.file));
            rows.push(TaskRow::Source {
                folder: f,
                source: s,
                expanded,
            });
            if !expanded {
                continue;
            }
            for (t, task) in source.tasks.iter().enumerate() {
                if keeps(task) {
                    rows.push(TaskRow::Task {
                        folder: f,
                        source: s,
                        task: t,
                    });
                }
            }
        }
    }
    rows
}

/// The task a key names, if it is still listed.
pub fn find_task<'a>(
    folders: &'a [FolderTasks],
    key: &TaskKey,
) -> Option<(&'a TaskSource, &'a TaskDef)> {
    let folder = folders.iter().find(|f| f.root == key.folder)?;
    folder.sources.iter().find_map(|source| {
        (source.file.strip_prefix(&folder.root).ok()? == key.file).then_some(())?;
        let task = source.tasks.iter().find(|t| t.name == key.name)?;
        Some((source, task))
    })
}

/// A row above the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentRow {
    Run(RunId),
    /// A pinned task that has no run in the list.
    Pinned(TaskKey),
}

/// Runs, newest first, then the pinned tasks that are listed and have no run
/// among them.
pub fn recent_rows(runs: &RunList, pins: &[TaskKey], folders: &[FolderTasks]) -> Vec<RecentRow> {
    let mut rows: Vec<RecentRow> = runs.runs().iter().map(|r| RecentRow::Run(r.id)).collect();
    for pin in pins {
        let ran = runs.runs().iter().any(|r| &r.task == pin);
        if !ran && find_task(folders, pin).is_some() {
            rows.push(RecentRow::Pinned(pin.clone()));
        }
    }
    rows
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A Rust folder with two binaries, an alias and a justfile.
    pub(crate) fn rust_folder(root: &Path) {
        write(
            root,
            "Cargo.toml",
            "[package]\nname = \"api\"\nversion = \"0.1.0\"\n",
        );
        write(root, "src/main.rs", "fn main() {}\n");
        write(root, "src/bin/seed.rs", "fn main() {}\n");
        write(root, ".cargo/config.toml", "[alias]\nci = \"xtask ci\"\n");
        write(
            root,
            "justfile",
            "migrate:\n    sqlx migrate run\n\n_private:\n    echo no\n",
        );
    }

    /// A TypeScript folder with scripts and a Makefile.
    pub(crate) fn web_folder(root: &Path) {
        write(
            root,
            "package.json",
            "{\n  \"scripts\": {\n    \"dev\": \"vite\",\n    \"lint\": \"oxlint\"\n  }\n}\n",
        );
        write(root, "tsconfig.json", "{}\n");
        write(root, "pnpm-lock.yaml", "");
        write(root, "Makefile", "build:\n\techo build\n.PHONY: build\n");
    }

    fn names(source: &TaskSource) -> Vec<&str> {
        source.tasks.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn labels_and_tools() {
        assert_eq!(SourceKind::Npm.label(), "npm scripts");
        assert_eq!(SourceKind::Just.tool(), "just");
        assert!(!SourceKind::Cargo.tool_listed());
        assert!(SourceKind::Gradle.tool_listed());
        assert_eq!(SourceKind::Maven.tool(), "mvn");
    }

    #[test]
    fn tasks_json_comes_first_and_its_hidden_tasks_have_no_row() {
        let dir = tempfile::tempdir().unwrap();
        rust_folder(dir.path());
        write(
            dir.path(),
            ".vscode/tasks.json",
            r#"{ "tasks": [{ "label": "a", "command": "x", "hide": true }, { "label": "b", "command": "y" }] }"#,
        );
        let folders = [list_folder(dir.path(), &[])];
        let own = &folders[0].sources[0];
        assert_eq!(
            (own.label.as_str(), own.detail.as_str()),
            ("Tasks", ".vscode/tasks.json")
        );
        assert_eq!(names(own), ["a", "b"]);
        assert_eq!(folders[0].language, Some("Rust"));
        let shown = |filter: &str| {
            let rows = tree_rows(&folders, &BTreeSet::new(), filter);
            (rows.iter())
                .filter(|r| matches!(r, TaskRow::Task { source: 0, .. }))
                .count()
        };
        assert_eq!((shown(""), shown("a")), (1, 0));

        write(dir.path(), ".vscode/tasks.json", "{ \"tasks\": [");
        let broken = &list_folder(dir.path(), &[]).sources[0];
        assert!(matches!(broken.state, SourceState::Unreadable { .. }));
    }

    #[test]
    fn line_helpers_count_from_one_and_fall_back_to_one() {
        let text = "a\nb\nc\nb\n";
        assert_eq!(line_after(text, |_| true, |l| l == "b"), 2);
        assert_eq!(line_after(text, |l| l == "c", |l| l == "b"), 4);
        assert_eq!(line_after(text, |_| true, |l| l == "z"), 1);
    }

    #[test]
    fn a_rust_folder_lists_cargo_and_just() {
        let dir = tempfile::tempdir().unwrap();
        rust_folder(dir.path());
        let listed = list_folder(dir.path(), &[]);
        assert_eq!(listed.language, Some("Rust"));
        assert_eq!(listed.sources.len(), 2);
        let cargo = &listed.sources[0];
        assert_eq!(
            (cargo.label.as_str(), cargo.detail.as_str()),
            ("Cargo", "Cargo.toml")
        );
        assert_eq!(
            names(cargo),
            ["build", "test", "clippy", "run api", "run seed", "ci"]
        );
        assert_eq!(cargo.dir, dir.path());
        let just = &listed.sources[1];
        assert_eq!(
            (just.label.as_str(), just.detail.as_str()),
            ("justfile", "")
        );
        assert_eq!(names(just), ["migrate"]);
    }

    #[test]
    fn a_web_folder_lists_scripts_with_its_package_manager_and_make() {
        let dir = tempfile::tempdir().unwrap();
        web_folder(dir.path());
        let listed = list_folder(dir.path(), &[]);
        assert_eq!(listed.language, Some("TypeScript"));
        let npm = &listed.sources[0];
        assert_eq!(names(npm), ["dev", "lint", "install"]);
        assert_eq!(npm.tasks[0].command, "pnpm run dev");
        assert_eq!(names(&listed.sources[1]), ["build"]);
    }

    #[test]
    fn a_folder_without_sources_lists_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "README.md", "hi\n");
        let listed = list_folder(dir.path(), &[]);
        assert!(listed.sources.is_empty());
        assert_eq!(listed.language, None);
    }

    #[test]
    fn a_file_that_does_not_parse_leaves_the_other_sources_listed() {
        let dir = tempfile::tempdir().unwrap();
        web_folder(dir.path());
        write(dir.path(), "package.json", "{ \"scripts\": { \n");
        let listed = list_folder(dir.path(), &[]);
        assert!(matches!(
            listed.sources[0].state,
            SourceState::Unreadable { .. }
        ));
        assert!(listed.sources[0].tasks.is_empty());
        assert_eq!(listed.sources[1].state, SourceState::Listed);
        assert_eq!(names(&listed.sources[1]), ["build"]);
    }

    fn two_folders() -> (tempfile::TempDir, Vec<FolderTasks>) {
        let dir = tempfile::tempdir().unwrap();
        rust_folder(&dir.path().join("api"));
        web_folder(&dir.path().join("web"));
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        let folders = ["api", "web", "docs"]
            .iter()
            .map(|n| list_folder(&dir.path().join(n), &[]))
            .collect();
        (dir, folders)
    }

    #[test]
    fn the_tree_is_expanded_until_a_row_is_collapsed() {
        let (_dir, folders) = two_folders();
        let all = tree_rows(&folders, &BTreeSet::new(), "");
        // api: folder, Cargo + 6, justfile + 1; web: folder, npm + 3,
        // Makefile + 1; docs: folder.
        assert_eq!(all.len(), 1 + 7 + 2 + 1 + 4 + 2 + 1);
        assert_eq!(
            all.last(),
            Some(&TaskRow::Folder {
                folder: 2,
                expanded: true
            })
        );

        let mut collapsed = BTreeSet::new();
        collapsed.insert(folder_key(&folders[1].root));
        collapsed.insert(source_key(&folders[0].root, &folders[0].sources[0].file));
        let rows = tree_rows(&folders, &collapsed, "");
        assert_eq!(
            rows,
            [
                TaskRow::Folder {
                    folder: 0,
                    expanded: true
                },
                TaskRow::Source {
                    folder: 0,
                    source: 0,
                    expanded: false
                },
                TaskRow::Source {
                    folder: 0,
                    source: 1,
                    expanded: true
                },
                TaskRow::Task {
                    folder: 0,
                    source: 1,
                    task: 0
                },
                TaskRow::Folder {
                    folder: 1,
                    expanded: false
                },
                TaskRow::Folder {
                    folder: 2,
                    expanded: true
                },
            ]
        );
    }

    #[test]
    fn a_filter_keeps_matching_tasks_and_expands_their_parents() {
        let (_dir, folders) = two_folders();
        let mut collapsed = BTreeSet::new();
        collapsed.insert(folder_key(&folders[0].root));
        // "TEST" matches the task `test`; "vite" matches the command of `dev`.
        let rows = tree_rows(&folders, &collapsed, "TEST");
        assert_eq!(
            rows,
            [
                TaskRow::Folder {
                    folder: 0,
                    expanded: true
                },
                TaskRow::Source {
                    folder: 0,
                    source: 0,
                    expanded: true
                },
                TaskRow::Task {
                    folder: 0,
                    source: 0,
                    task: 1
                },
            ]
        );
        let rows = tree_rows(&folders, &collapsed, "vite");
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[2],
            TaskRow::Task {
                folder: 1,
                source: 0,
                task: 0
            }
        );
        assert!(tree_rows(&folders, &collapsed, "no such task").is_empty());
    }

    #[test]
    fn a_key_finds_its_task_again() {
        let (_dir, folders) = two_folders();
        let source = &folders[0].sources[0];
        let key = TaskKey::of(&folders[0].root, source, &source.tasks[1]);
        assert_eq!(key.file, Path::new("Cargo.toml"));
        let (found_source, found) = find_task(&folders, &key).unwrap();
        assert_eq!(found.command, "cargo test");
        assert_eq!(found_source.kind, SourceKind::Cargo);
        let gone = TaskKey {
            name: "nope".into(),
            ..key
        };
        assert!(find_task(&folders, &gone).is_none());
    }

    #[test]
    fn pinned_tasks_follow_the_runs_unless_they_ran() {
        let (_dir, folders) = two_folders();
        let source = &folders[0].sources[0];
        let build = TaskKey::of(&folders[0].root, source, &source.tasks[0]);
        let test = TaskKey::of(&folders[0].root, source, &source.tasks[1]);
        let gone = TaskKey {
            name: "gone".into(),
            ..build.clone()
        };
        let mut runs = RunList::default();
        let id = runs.start(NewRun {
            is_test: false,
            task: test.clone(),
            name: "test".into(),
            command: "cargo test".into(),
            place: "api".into(),
            dir: folders[0].root.clone(),
            root: folders[0].root.clone(),
            terminal: Some(1),
            send_to: None,
        });
        let rows = recent_rows(&runs, &[test, build.clone(), gone], &folders);
        assert_eq!(rows, [RecentRow::Run(id), RecentRow::Pinned(build)]);
    }

    /// A folder with every source of User Story 4.
    pub(crate) fn other_folder(root: &Path) {
        write(
            root,
            "Taskfile.yml",
            "tasks:\n  gen:\n    cmds: [go generate]\n",
        );
        write(root, "compose.yaml", "services:\n  db: {}\n  web: {}\n");
        write(
            root,
            "deno.json",
            "{ \"tasks\": { \"dev\": \"deno run main.ts\" } }\n",
        );
        write(
            root,
            "pyproject.toml",
            "[project.scripts]\napp = \"app:main\"\n",
        );
        write(
            root,
            "composer.json",
            "{ \"scripts\": { \"test\": \"phpunit\" } }\n",
        );
        write(root, "build.gradle", "plugins { id 'java' }\n");
        write(root, "pom.xml", "<project/>\n");
        write(root, "Rakefile", "task :spec\n");
        write(root, "mix.exs", "defmodule X do end\n");
        write(root, "envs/dev/main.tf", "");
        write(root, "envs/prod/main.tf", "");
    }

    #[test]
    fn the_other_sources_list_and_tool_listed_ones_wait_for_refresh() {
        let dir = tempfile::tempdir().unwrap();
        other_folder(dir.path());
        let listed = list_folder(dir.path(), &[]);
        assert_eq!(listed.language, Some("TypeScript"));
        let rows: Vec<_> = listed
            .sources
            .iter()
            .map(|s| (s.label.as_str(), s.detail.as_str(), names(s)))
            .collect();
        assert_eq!(
            rows,
            [
                ("Taskfile", "Taskfile.yml", vec!["gen"]),
                ("Compose", "compose.yaml", vec!["db", "web"]),
                ("Deno", "deno.json", vec!["dev"]),
                ("pyproject", "pyproject.toml", vec!["app"]),
                ("Composer", "composer.json", vec!["test", "install"]),
                ("Gradle", "build.gradle", vec![]),
                ("Maven", "pom.xml", vec![]),
                ("Rake", "Rakefile", vec![]),
                ("Mix", "mix.exs", vec![]),
                ("Terraform envs/dev", "", vec!["validate", "plan", "apply"]),
                ("Terraform envs/prod", "", vec!["validate", "plan", "apply"]),
            ]
        );
        for source in &listed.sources {
            let expected = if source.kind.tool_listed() {
                SourceState::NeedsRefresh
            } else {
                SourceState::Listed
            };
            assert_eq!(source.state, expected, "{}", source.label);
        }
        let terraform = &listed.sources[9];
        assert_eq!(terraform.dir, dir.path().join("envs/dev"));
        assert_eq!(terraform.file, dir.path().join("envs/dev/main.tf"));
    }

    #[test]
    fn a_tool_listed_source_lists_from_the_cache_and_is_stale_once_its_file_changed() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "build.gradle.kts", "plugins {}\n");
        let file = dir.path().join("build.gradle.kts");
        let cache = |mtime| CachedSource {
            kind: SourceKind::Gradle,
            mtime,
            tasks: vec![TaskDef::new("build", "./gradlew build")],
        };
        let listed = list_folder(dir.path(), &[cache(file_mtime(&file))]);
        assert_eq!(listed.language, Some("Kotlin"));
        assert_eq!(listed.sources[0].state, SourceState::Listed);
        assert_eq!(names(&listed.sources[0]), ["build"]);
        let listed = list_folder(dir.path(), &[cache(file_mtime(&file) - 5)]);
        assert_eq!(listed.sources[0].state, SourceState::Stale);
        assert_eq!(names(&listed.sources[0]), ["build"]);
        // Another kind's cache is not this source's.
        let other = CachedSource {
            kind: SourceKind::Maven,
            ..cache(0)
        };
        let listed = list_folder(dir.path(), &[other]);
        assert_eq!(listed.sources[0].state, SourceState::NeedsRefresh);
        assert!(file_mtime(&file) > 0);
        assert_eq!(file_mtime(&dir.path().join("missing")), 0);
    }
}
