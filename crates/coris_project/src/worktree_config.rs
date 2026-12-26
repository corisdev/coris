//! A folder's `.coris/worktree.toml` (`065`): the ignored files a new
//! worktree needs, the commands that set it up, and the commands that run
//! the project. Reading and copying run nothing; the commands run in
//! [`crate::worktree_setup`] and in terminals, only once the user trusted
//! the folder and approved them.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Where the file lives in a folder's main checkout.
pub const CONFIG_PATH: &str = ".coris/worktree.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeConfig {
    /// `[setup].copy`: paths relative to the folder.
    pub copy: Vec<String>,
    /// `[setup].run`: commands run in order in a new worktree.
    pub setup: Vec<String>,
    /// `[run]`: name and command, in file order.
    pub run: Vec<(String, String)>,
}

/// Why the file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{CONFIG_PATH}{}: {message}", line.map(|l| format!(" line {l}")).unwrap_or_default())]
pub struct ConfigError {
    pub line: Option<usize>,
    pub message: String,
}

impl WorktreeConfig {
    /// The folder's config; `None` when it has no file.
    pub fn read(folder: &Path) -> Result<Option<Self>, ConfigError> {
        match std::fs::read_to_string(folder.join(CONFIG_PATH)) {
            Ok(text) => Self::parse(&text).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ConfigError {
                line: None,
                message: e.to_string(),
            }),
        }
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| ConfigError {
            line: e
                .span()
                .map(|span| text[..span.start.min(text.len())].lines().count().max(1)),
            message: e.message().to_owned(),
        })?;
        let fail = |message: String| ConfigError {
            line: None,
            message,
        };
        let strings = |value: &toml::Value, name: &str| -> Result<Vec<String>, ConfigError> {
            value
                .as_array()
                .ok_or_else(|| fail(format!("{name} must be a list of strings")))?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| fail(format!("{name} must be a list of strings")))
                })
                .collect()
        };
        let mut config = Self::default();
        if let Some(setup) = table.get("setup") {
            let setup = setup
                .as_table()
                .ok_or_else(|| fail("[setup] must be a table".into()))?;
            if let Some(copy) = setup.get("copy") {
                config.copy = strings(copy, "setup.copy")?;
            }
            if let Some(run) = setup.get("run") {
                config.setup = strings(run, "setup.run")?;
            }
        }
        if let Some(run) = table.get("run") {
            let run = run
                .as_table()
                .ok_or_else(|| fail("[run] must be a table".into()))?;
            for (name, command) in run {
                let command = command
                    .as_str()
                    .ok_or_else(|| fail(format!("run.{name} must be a string")))?;
                config.run.push((name.clone(), command.to_owned()));
            }
        }
        Ok(config)
    }

    /// Whether a new worktree has anything to set up.
    pub fn has_setup(&self) -> bool {
        !self.copy.is_empty() || !self.setup.is_empty()
    }

    /// The exact commands the user approves at once (research R2): the
    /// setup commands, then each run command as `name=command`.
    pub fn commands_key(&self) -> String {
        self.setup
            .iter()
            .cloned()
            .chain(self.run.iter().map(|(n, c)| format!("{n}={c}")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn has_commands(&self) -> bool {
        !self.setup.is_empty() || !self.run.is_empty()
    }
}

/// Copies `rel` from the folder's main checkout `main` to the same place in
/// `worktree` (research R3). Refuses a path that leaves the folder:
/// absolute, with `..`, or through a link.
pub fn copy_path(main: &Path, worktree: &Path, rel: &str) -> Result<(), String> {
    let path = Path::new(rel);
    if path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("{rel}: outside the folder"));
    }
    let root = main.canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    let from = main.join(path);
    let real = from.canonicalize().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("{rel}: not found"),
        _ => format!("{rel}: {e}"),
    })?;
    if !real.starts_with(&root) {
        return Err(format!("{rel}: leads outside the folder"));
    }
    copy_inside(&real, &worktree.join(path), &root).map_err(|e| format!("{rel}: {e}"))
}

fn copy_inside(from: &Path, to: &Path, root: &Path) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let child = entry.path();
            let real = child.canonicalize().map_err(|e| e.to_string())?;
            if !real.starts_with(root) {
                return Err(format!(
                    "{} leads outside the folder",
                    child.strip_prefix(root).unwrap_or(&child).display()
                ));
            }
            copy_inside(&real, &to.join(entry.file_name()), root)?;
        }
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The ports Coris gave to running commands (research R6).
#[derive(Debug, Default)]
pub struct Ports {
    given: BTreeMap<(PathBuf, String), u16>,
}

/// The first port tried.
pub const FIRST_PORT: u16 = 8080;

impl Ports {
    /// The port of `command` in the working copy `workdir`: the one given
    /// before, else the first from [`FIRST_PORT`] that `free` accepts and
    /// no other command has.
    pub fn pick(&mut self, workdir: &Path, command: &str, free: impl Fn(u16) -> bool) -> u16 {
        let key = (workdir.to_path_buf(), command.to_owned());
        if let Some(port) = self.given.get(&key) {
            return *port;
        }
        let taken: Vec<u16> = self.given.values().copied().collect();
        let port = (FIRST_PORT..u16::MAX)
            .find(|p| !taken.contains(p) && free(*p))
            .unwrap_or(FIRST_PORT);
        self.given.insert(key, port);
        port
    }

    /// The command of the working copy `workdir` that was given `port`.
    pub fn command_of(&self, workdir: &Path, port: u16) -> Option<&str> {
        (self.given.iter())
            .find(|((w, _), p)| w == workdir && **p == port)
            .map(|((_, command), _)| command.as_str())
    }

    /// The working copy's ports are given back (its session ended).
    pub fn release(&mut self, workdir: &Path) {
        self.given.retain(|(w, _), _| w != workdir);
    }
}

/// Whether nothing listens on `port` on this machine now.
pub fn port_free(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// How long an address of this machine may take to answer.
const ANSWER: Duration = Duration::from_millis(200);

/// Whether something listens on `port` on this machine, on either of the
/// addresses `localhost` has (`088` R8). The connection is closed at once and
/// nothing is written to it.
pub fn port_answers(port: u16) -> bool {
    [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ]
    .into_iter()
    .any(|ip| TcpStream::connect_timeout(&(ip, port).into(), ANSWER).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_answers_on_either_address_and_is_sent_nothing() {
        use std::io::Read as _;
        use std::net::TcpListener;
        for ip in ["127.0.0.1", "::1"] {
            // A machine may have no second address.
            let Ok(listener) = TcpListener::bind((ip, 0)) else {
                continue;
            };
            let port = listener.local_addr().unwrap().port();
            assert!(port_answers(port), "{ip}");
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            stream.read_to_end(&mut got).unwrap();
            assert_eq!(got, b"");
            drop(listener);
            assert!(!port_answers(port), "{ip}");
        }
    }

    #[test]
    fn a_port_names_its_command_in_its_working_copy() {
        let mut ports = Ports::default();
        let web = ports.pick(Path::new("/a"), "web", |_| true);
        let api = ports.pick(Path::new("/b"), "api", |_| true);
        assert_eq!(ports.command_of(Path::new("/a"), web), Some("web"));
        assert_eq!(ports.command_of(Path::new("/a"), api), None);
    }

    #[test]
    fn the_file_reads_copy_setup_and_run_in_order() {
        let config = WorktreeConfig::parse(
            r#"
[setup]
copy = [".env", "web/.env.local"]
run = ["pnpm install --frozen-lockfile"]

[run]
web = "pnpm --dir web dev --port $PORT"
api = "cargo run -p api -- --port $PORT"
"#,
        )
        .unwrap();
        assert_eq!(config.copy, [".env", "web/.env.local"]);
        assert_eq!(config.setup, ["pnpm install --frozen-lockfile"]);
        let names: Vec<&str> = config.run.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["web", "api"]);
        assert!(config.has_setup());
        assert_eq!(
            config.commands_key(),
            "pnpm install --frozen-lockfile\nweb=pnpm --dir web dev --port $PORT\napi=cargo run -p api -- --port $PORT"
        );
    }

    #[test]
    fn a_bad_file_names_its_line() {
        let error = WorktreeConfig::parse("[setup]\ncopy = [\".env\"\n").unwrap_err();
        assert!(error.line.is_some_and(|l| l >= 2), "{error:?}");
        let error = WorktreeConfig::parse("[setup]\nrun = \"one\"\n").unwrap_err();
        assert!(error.message.contains("setup.run"), "{error:?}");
        assert!(error.to_string().starts_with(CONFIG_PATH));
    }

    #[test]
    fn no_file_is_no_config_and_an_empty_one_sets_up_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(WorktreeConfig::read(dir.path()).unwrap(), None);
        std::fs::create_dir_all(dir.path().join(".coris")).unwrap();
        std::fs::write(dir.path().join(CONFIG_PATH), "[run]\napi = \"x\"\n").unwrap();
        let config = WorktreeConfig::read(dir.path()).unwrap().unwrap();
        assert!(!config.has_setup());
        assert!(config.has_commands());
    }

    #[test]
    fn copy_takes_files_and_folders_and_refuses_paths_outside() {
        let dir = tempfile::tempdir().unwrap();
        let (main, tree) = (dir.path().join("main"), dir.path().join("tree"));
        std::fs::create_dir_all(main.join("web/conf")).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(main.join(".env"), "A=1\n").unwrap();
        std::fs::write(main.join("web/conf/x.json"), "{}").unwrap();
        std::fs::write(dir.path().join("secret"), "no").unwrap();
        copy_path(&main, &tree, ".env").unwrap();
        copy_path(&main, &tree, "web/conf").unwrap();
        assert_eq!(std::fs::read_to_string(tree.join(".env")).unwrap(), "A=1\n");
        assert!(tree.join("web/conf/x.json").is_file());
        assert!(
            copy_path(&main, &tree, "../secret")
                .unwrap_err()
                .contains("outside")
        );
        let absolute = dir.path().join("secret").display().to_string();
        assert!(
            copy_path(&main, &tree, &absolute)
                .unwrap_err()
                .contains("outside")
        );
        assert!(
            copy_path(&main, &tree, "gone")
                .unwrap_err()
                .contains("not found")
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret"), main.join("link")).unwrap();
            assert!(
                copy_path(&main, &tree, "link")
                    .unwrap_err()
                    .contains("outside")
            );
            assert!(!tree.join("link").exists());
        }
    }

    #[test]
    fn ports_stay_per_working_copy_and_command_and_never_clash() {
        let mut ports = Ports::default();
        let (a, b) = (Path::new("/w/a"), Path::new("/w/b"));
        let busy = |p: u16| p != FIRST_PORT;
        let first = ports.pick(a, "api", busy);
        assert_eq!(first, FIRST_PORT + 1);
        assert_eq!(ports.pick(a, "api", |_| true), first);
        let second = ports.pick(b, "api", |_| true);
        assert_ne!(second, first);
        let third = ports.pick(a, "web", |_| true);
        assert!(third != first && third != second);
        ports.release(a);
        assert_eq!(ports.pick(b, "api", |_| true), second);
        // a's ports are free again: the first one not b's.
        assert_eq!(second, FIRST_PORT);
        assert_eq!(ports.pick(a, "api", |_| true), FIRST_PORT + 1);
    }
}
