//! Sources only their tool can list: Gradle, Maven, Rake and Mix. The tool
//! runs the folder's build scripts, so this is called on Refresh only, after
//! the folder is trusted (`specs/033-tasks` FR-004); listing a folder never
//! comes here.

use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{SourceKind, TaskDef};

/// How long a tool may take to list its tasks.
pub const TOOL_LIMIT: Duration = Duration::from_secs(60);

/// The phases of Maven's lifecycles a user runs.
const MAVEN_PHASES: [&str; 7] = [
    "clean", "validate", "compile", "test", "package", "verify", "install",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolError {
    #[error("the tool was not found")]
    Missing,
    #[error("the tool did not answer in time")]
    TimedOut,
    #[error("{0}")]
    Failed(String),
}

/// Runs `program` in `dir` with exactly `env`, no shell and no input, and
/// returns what it printed. It is killed when it has not ended after `limit`.
fn run(
    program: &OsStr,
    args: &[&str],
    dir: &Path,
    env: &[(OsString, OsString)],
    limit: Duration,
) -> Result<String, ToolError> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ToolError::Missing,
            _ => ToolError::Failed(e.to_string()),
        })?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = stdout.as_mut() {
            // Output that is not UTF-8 lists nothing.
            out.read_to_string(&mut text).ok();
        }
        text
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                child.kill().ok();
                child.wait().ok();
                return Err(ToolError::TimedOut);
            }
            Err(e) => return Err(ToolError::Failed(e.to_string())),
        }
    };
    let text = reader.join().unwrap_or_default();
    if status.success() {
        Ok(text)
    } else {
        Err(ToolError::Failed(format!("exited with {status}")))
    }
}

/// The program of a build: its wrapper script when that is a file of `dir`,
/// else the tool on the `PATH`. With how a task's command names it.
fn build_tool(dir: &Path, wrapper: &str, tool: &str) -> (OsString, String) {
    let (file, command) = if cfg!(windows) {
        let ext = if wrapper == "mvnw" { "cmd" } else { "bat" };
        (format!("{wrapper}.{ext}"), wrapper.to_string())
    } else {
        (wrapper.to_string(), format!("./{wrapper}"))
    };
    let path = dir.join(file);
    if path.is_file() {
        (path.into_os_string(), command)
    } else {
        (tool.into(), tool.to_string())
    }
}

/// The tasks a tool-listed source's tool reports, by running it in `dir`.
/// Other kinds list nothing here.
pub fn list_with_tool(
    kind: SourceKind,
    dir: &Path,
    env: &[(OsString, OsString)],
    limit: Duration,
) -> Result<Vec<TaskDef>, ToolError> {
    match kind {
        SourceKind::Gradle => {
            let (program, command) = build_tool(dir, "gradlew", "gradle");
            let args = ["tasks", "--all", "--console=plain", "-q"];
            let out = run(&program, &args, dir, env, limit)?;
            Ok(gradle_output(&out, &command))
        }
        SourceKind::Maven => {
            // Maven has no list of tasks: when it answers, its phases are
            // what there is to run.
            let (program, command) = build_tool(dir, "mvnw", "mvn");
            run(&program, &["-q", "--version"], dir, env, limit)?;
            Ok(MAVEN_PHASES
                .iter()
                .map(|phase| TaskDef::new(*phase, format!("{command} {phase}")))
                .collect())
        }
        SourceKind::Rake => {
            let out = run(OsStr::new("rake"), &["--all", "--tasks"], dir, env, limit)?;
            Ok(rake_output(&out))
        }
        SourceKind::Mix => {
            let out = run(OsStr::new("mix"), &["help", "--names"], dir, env, limit)?;
            Ok(mix_output(&out))
        }
        _ => Ok(Vec::new()),
    }
}

/// How many of a Compose file's services are running, asked of Docker;
/// `None` when Docker does not answer.
pub fn compose_running(dir: &Path, env: &[(OsString, OsString)], limit: Duration) -> Option<usize> {
    let args = ["compose", "ps", "--services", "--status", "running"];
    let out = run(OsStr::new("docker"), &args, dir, env, limit).ok()?;
    Some(out.lines().filter(|l| !l.trim().is_empty()).count())
}

/// The tasks of `gradle tasks --all`: the lines of each group, which is a
/// title ending in "tasks", a rule of dashes, then `name - description`
/// lines up to an empty one.
pub fn gradle_output(out: &str, command: &str) -> Vec<TaskDef> {
    let mut tasks: Vec<TaskDef> = Vec::new();
    let mut in_group = false;
    let mut previous = "";
    for line in out.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            in_group = false;
        } else if !line.is_empty() && line.chars().all(|c| c == '-') {
            in_group = previous.ends_with("tasks");
        } else if in_group {
            let (name, description) = match line.split_once(" - ") {
                Some((name, description)) => (name, Some(description)),
                None => (line, None),
            };
            if !name.contains(' ') && !tasks.iter().any(|t| t.name == name) {
                let mut task = TaskDef::new(name, format!("{command} {name}"));
                if let Some(description) = description {
                    task.shown = description.to_string();
                }
                tasks.push(task);
            }
        }
        previous = line;
    }
    tasks
}

/// The tasks of `rake --all --tasks`: `rake name[args]  # description`.
pub fn rake_output(out: &str) -> Vec<TaskDef> {
    out.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("rake ")?;
            let (name, description) = match rest.split_once('#') {
                Some((name, description)) => (name, description.trim()),
                None => (rest, ""),
            };
            // The arguments a task takes are not part of its name.
            let name = name.trim().split('[').next()?;
            if name.is_empty() {
                return None;
            }
            let mut task = TaskDef::new(name, format!("rake {name}"));
            if !description.is_empty() {
                task.shown = description.to_string();
            }
            Some(task)
        })
        .collect()
}

/// The tasks of `mix help --names`: one name on each line.
pub fn mix_output(out: &str) -> Vec<TaskDef> {
    out.lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains(' '))
        .map(|name| TaskDef::new(name, format!("mix {name}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(tasks: &[TaskDef]) -> Vec<(&str, &str, &str)> {
        tasks
            .iter()
            .map(|t| (t.name.as_str(), t.shown.as_str(), t.command.as_str()))
            .collect()
    }

    const GRADLE: &str = "
------------------------------------------------------------
Tasks runnable from root project 'demo'
------------------------------------------------------------

Application tasks
-----------------
run - Runs this project as a JVM application

Build tasks
-----------
assemble - Assembles the outputs of this project.
build - Assembles and tests this project.

Other tasks
-----------
compileJava - Compiles main Java source.
app:processResources

Rules
-----
Pattern: clean<TaskName>: Cleans the output files of a task.

To see all tasks and more detail, run gradle tasks --all
";

    #[test]
    fn gradle_groups_list_their_tasks_and_nothing_else() {
        assert_eq!(
            rows(&gradle_output(GRADLE, "./gradlew")),
            [
                (
                    "run",
                    "Runs this project as a JVM application",
                    "./gradlew run"
                ),
                (
                    "assemble",
                    "Assembles the outputs of this project.",
                    "./gradlew assemble"
                ),
                (
                    "build",
                    "Assembles and tests this project.",
                    "./gradlew build"
                ),
                (
                    "compileJava",
                    "Compiles main Java source.",
                    "./gradlew compileJava"
                ),
                (
                    "app:processResources",
                    "./gradlew app:processResources",
                    "./gradlew app:processResources"
                ),
            ]
        );
        assert!(gradle_output("", "gradle").is_empty());
    }

    #[test]
    fn rake_lines_give_names_without_arguments() {
        let out = "rake db:migrate          # Migrate the database\nrake db:seed[file,env]   # Load the seed data\nrake internal            # \n(in /tmp/x)\n";
        assert_eq!(
            rows(&rake_output(out)),
            [
                ("db:migrate", "Migrate the database", "rake db:migrate"),
                ("db:seed", "Load the seed data", "rake db:seed"),
                ("internal", "rake internal", "rake internal"),
            ]
        );
    }

    #[test]
    fn mix_names_are_one_per_line() {
        assert_eq!(
            rows(&mix_output("compile\ndeps.get\n\nphx.server\n")),
            [
                ("compile", "mix compile", "mix compile"),
                ("deps.get", "mix deps.get", "mix deps.get"),
                ("phx.server", "mix phx.server", "mix phx.server"),
            ]
        );
    }

    #[cfg(unix)]
    mod stubs {
        use std::os::unix::fs::PermissionsExt as _;
        use std::path::PathBuf;

        use super::super::*;

        /// The script is written by a child process: a file this process has
        /// open for writing is inherited by whatever another test starts at
        /// that moment, and Linux refuses to run it (`ETXTBSY`).
        fn stub(dir: &Path, name: &str, script: &str) -> PathBuf {
            let path = dir.join(name);
            let written = Command::new("/bin/sh")
                .args([
                    "-c",
                    "printf '#!/bin/sh\\n%s\\n' \"$1\" > \"$2\"",
                    "sh",
                    script,
                ])
                .arg(&path)
                .status()
                .unwrap();
            assert!(written.success());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        /// A `PATH` of the stubs' directory only: the machine's own tools
        /// are not found.
        fn env(bin: &Path) -> Vec<(OsString, OsString)> {
            vec![("PATH".into(), bin.into())]
        }

        const LIMIT: Duration = Duration::from_secs(10);

        #[test]
        fn a_tool_on_the_path_lists_its_tasks_in_the_directory() {
            let dir = tempfile::tempdir().unwrap();
            let (bin, proj) = (dir.path().join("bin"), dir.path().join("proj"));
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::create_dir_all(&proj).unwrap();
            stub(&bin, "mix", "echo \"$@\" > args; echo compile; echo test");
            stub(&bin, "rake", "echo 'rake spec  # Run the specs'");
            let tasks = list_with_tool(SourceKind::Mix, &proj, &env(&bin), LIMIT).unwrap();
            let names: Vec<_> = tasks.iter().map(|t| t.name.as_str()).collect();
            assert_eq!(names, ["compile", "test"]);
            let args = std::fs::read_to_string(proj.join("args")).unwrap();
            assert_eq!(args.trim(), "help --names");
            let tasks = list_with_tool(SourceKind::Rake, &proj, &env(&bin), LIMIT).unwrap();
            assert_eq!(tasks[0].command, "rake spec");
        }

        #[test]
        fn a_wrapper_in_the_directory_is_used_before_the_tool() {
            let dir = tempfile::tempdir().unwrap();
            let (bin, proj) = (dir.path().join("bin"), dir.path().join("proj"));
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::create_dir_all(&proj).unwrap();
            stub(&bin, "gradle", "echo 'Build tasks'; echo '---'; echo tool");
            let tasks = list_with_tool(SourceKind::Gradle, &proj, &env(&bin), LIMIT).unwrap();
            assert_eq!(tasks[0].command, "gradle tool");
            stub(
                &proj,
                "gradlew",
                "echo 'Build tasks'; echo '---'; echo wrapped",
            );
            let tasks = list_with_tool(SourceKind::Gradle, &proj, &env(&bin), LIMIT).unwrap();
            assert_eq!(tasks[0].command, "./gradlew wrapped");
        }

        #[test]
        fn maven_lists_its_phases_once_the_tool_answers() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let missing = list_with_tool(SourceKind::Maven, dir.path(), &env(&bin), LIMIT);
            assert_eq!(missing, Err(ToolError::Missing));
            stub(&bin, "mvn", "echo 'Apache Maven 3.9'");
            let tasks = list_with_tool(SourceKind::Maven, dir.path(), &env(&bin), LIMIT).unwrap();
            assert_eq!(tasks.len(), 7);
            assert_eq!(tasks[3].command, "mvn test");
        }

        #[test]
        fn a_missing_a_failing_and_a_slow_tool_are_told_apart() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let list = |limit| list_with_tool(SourceKind::Rake, dir.path(), &env(&bin), limit);
            assert_eq!(list(LIMIT), Err(ToolError::Missing));
            stub(&bin, "rake", "echo 'rake x'; exit 3");
            assert!(matches!(list(LIMIT), Err(ToolError::Failed(_))));
            stub(&bin, "rake", "exec /bin/sleep 30");
            let started = Instant::now();
            assert_eq!(list(Duration::from_millis(200)), Err(ToolError::TimedOut));
            assert!(started.elapsed() < Duration::from_secs(5));
        }

        #[test]
        fn docker_is_asked_which_services_run() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            assert_eq!(compose_running(dir.path(), &env(&bin), LIMIT), None);
            stub(&bin, "docker", "echo db");
            assert_eq!(compose_running(dir.path(), &env(&bin), LIMIT), Some(1));
        }

        #[test]
        fn a_parsed_kind_runs_nothing() {
            let dir = tempfile::tempdir().unwrap();
            let listed = list_with_tool(SourceKind::Cargo, dir.path(), &[], LIMIT);
            assert_eq!(listed, Ok(Vec::new()));
        }
    }
}
