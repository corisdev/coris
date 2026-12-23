//! Which program a new terminal runs, and the environment it gets.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Where `resolve_shell` looks. Real values come from `ShellProbe::system()`;
/// tests fill in fakes.
pub struct ShellProbe {
    pub env_shell: Option<PathBuf>,
    pub account_shell: Option<PathBuf>,
    pub etc_shells: Vec<PathBuf>,
    pub path_dirs: Vec<PathBuf>,
    pub is_executable: Box<dyn Fn(&Path) -> bool>,
}

impl ShellProbe {
    pub fn system() -> Self {
        let mut path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        if cfg!(target_os = "macos") {
            // A program started from the Dock does not have Homebrew on PATH.
            for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
                path_dirs.push(PathBuf::from(dir));
            }
        }
        Self {
            env_shell: std::env::var_os("SHELL")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            account_shell: account_shell(),
            etc_shells: std::fs::read_to_string("/etc/shells")
                .map(|text| parse_etc_shells(&text))
                .unwrap_or_default(),
            path_dirs,
            is_executable: Box::new(is_executable),
        }
    }
}

fn account_shell() -> Option<PathBuf> {
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::current())
        .ok()
        .flatten()?;
    (!user.shell.as_os_str().is_empty()).then_some(user.shell)
}

pub(crate) fn parse_etc_shells(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from)
        .collect()
}

/// Whether the system may run `path`: a file with an execute bit.
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The program and arguments for a new terminal.
///
/// A configured program wins (a bare name is looked up on `PATH`). Otherwise
/// the first executable of: `$SHELL`, the account's login shell, zsh, bash or
/// fish (from `/etc/shells`, then `PATH`), `/bin/sh`; run as a login shell.
///
/// Only absolute `PATH` entries are searched: `.` or an empty entry would
/// resolve inside whatever folder Coris was started in, and a repository
/// could plant a `zsh` there.
pub fn resolve_shell(
    configured: Option<&str>,
    args: &[String],
    probe: &ShellProbe,
) -> (PathBuf, Vec<String>) {
    let on_path = |name: &str| {
        probe
            .path_dirs
            .iter()
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| (probe.is_executable)(p))
    };
    if let Some(configured) = configured.filter(|c| !c.is_empty()) {
        let program = if configured.contains('/') {
            PathBuf::from(configured)
        } else {
            on_path(configured).unwrap_or_else(|| PathBuf::from(configured))
        };
        return (program, args.to_vec());
    }
    let login = vec!["-l".to_string()];
    let direct = [&probe.env_shell, &probe.account_shell]
        .into_iter()
        .flatten()
        .find(|p| p.is_absolute() && (probe.is_executable)(p));
    if let Some(shell) = direct {
        return (shell.clone(), login);
    }
    for name in ["zsh", "bash", "fish"] {
        let listed = probe
            .etc_shells
            .iter()
            .find(|p| p.file_name().is_some_and(|f| f == name) && (probe.is_executable)(p));
        if let Some(shell) = listed.cloned().or_else(|| on_path(name)) {
            return (shell, login);
        }
    }
    (PathBuf::from("/bin/sh"), login)
}

/// The variables every terminal gets on top of Coris's own environment.
pub fn terminal_env() -> BTreeMap<String, String> {
    terminal_env_from(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

pub(crate) fn terminal_env_from(get: impl Fn(&str) -> Option<String>) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env.insert("TERM_PROGRAM".into(), "Coris".into());
    env.insert(
        "TERM_PROGRAM_VERSION".into(),
        env!("CARGO_PKG_VERSION").into(),
    );
    // A program started from the Dock has no locale, and CLIs then print `?`
    // for non-ASCII text.
    if ["LANG", "LC_ALL", "LC_CTYPE"]
        .iter()
        .all(|k| get(k).is_none())
    {
        env.insert("LANG".into(), "en_US.UTF-8".into());
    }
    env
}

/// The environment agents start with (027 research R13): Coris's own, with
/// `PATH` and the locale taken from the user's login shell, plus the usual
/// user bin directories that exist. A program started from the Dock would
/// otherwise miss `node` and the agents' CLIs.
///
/// The shell runs once, in the home directory (never in a workspace folder,
/// so no folder hook runs), as `<shell> -l -c 'env -0'` with no terminal and
/// a 2 s limit; on failure Coris's own environment is used. Cached for the
/// process.
pub fn login_environment() -> &'static [(OsString, OsString)] {
    static ENV: OnceLock<Vec<(OsString, OsString)>> = OnceLock::new();
    ENV.get_or_init(|| {
        login_environment_from(login_shell(), &home(), std::env::vars_os().collect())
    })
}

/// The folders of the login shell's own `PATH`, which a new terminal has:
/// without the user bin directories [`login_environment`] adds. Coris's own
/// `PATH` when the shell fails. Slow the first time, as it runs the shell.
pub fn login_path() -> Vec<PathBuf> {
    let found = login_shell()
        .iter()
        .flatten()
        .find(|(key, _)| key == "PATH")
        .map(|(_, path)| path.clone());
    let path = found.or_else(|| std::env::var_os("PATH"));
    path.iter().flat_map(std::env::split_paths).collect()
}

/// What the login shell answered, asked once.
fn login_shell() -> &'static Option<Vec<(OsString, OsString)>> {
    static FOUND: OnceLock<Option<Vec<(OsString, OsString)>>> = OnceLock::new();
    FOUND.get_or_init(|| {
        let (shell, _) = resolve_shell(None, &[], &ShellProbe::system());
        run_login_shell(&shell, &home(), Duration::from_secs(2))
    })
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The user bin directories appended to `PATH` when they exist (Athas's
/// list, without `~/.cargo/bin`).
const USER_BIN_DIRS: &[&str] = &[
    "~/.local/bin",
    "~/.volta/bin",
    "~/.bun/bin",
    "~/.npm-global/bin",
    "/opt/homebrew/bin",
    "/usr/local/bin",
];

pub(crate) fn login_environment_from(
    found: &Option<Vec<(OsString, OsString)>>,
    home: &Path,
    base: Vec<(OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let mut env = base;
    let set = |env: &mut Vec<(OsString, OsString)>, key: OsString, value: OsString| {
        env.retain(|(k, _)| *k != key);
        env.push((key, value));
    };
    for (key, value) in found.iter().flatten() {
        let name = key.to_string_lossy();
        if name == "PATH" || name == "LANG" || name.starts_with("LC_") {
            set(&mut env, key.clone(), value.clone());
        }
    }
    let mut path: Vec<PathBuf> = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| std::env::split_paths(v).collect())
        .unwrap_or_default();
    for dir in USER_BIN_DIRS {
        let dir = match dir.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(dir),
        };
        if dir.is_dir() && !path.contains(&dir) {
            path.push(dir);
        }
    }
    if let Ok(joined) = std::env::join_paths(&path) {
        set(&mut env, "PATH".into(), joined);
    }
    env
}

/// `env -0` from a login shell, or `None` when it fails or takes too long.
fn run_login_shell(
    shell: &Path,
    home: &Path,
    timeout: Duration,
) -> Option<Vec<(OsString, OsString)>> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new(shell)
        .args(["-l", "-c", "env -0"])
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    Some(parse_env0(&reader.join().ok()?))
}

/// `KEY=value` entries separated by NUL bytes.
pub(crate) fn parse_env0(bytes: &[u8]) -> Vec<(OsString, OsString)> {
    use std::os::unix::ffi::OsStrExt as _;
    bytes
        .split(|b| *b == 0)
        .filter_map(|entry| {
            let eq = entry.iter().position(|b| *b == b'=')?;
            (eq > 0).then(|| {
                (
                    std::ffi::OsStr::from_bytes(&entry[..eq]).to_owned(),
                    std::ffi::OsStr::from_bytes(&entry[eq + 1..]).to_owned(),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn fake_shell(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join("fake-shell");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn env0_parses_values_with_equals_and_newlines() {
        let env = parse_env0(b"A=1\0B=x=y\0C=line\nnext\0=bad\0");
        let keys: Vec<_> = env
            .iter()
            .map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap()))
            .collect();
        assert_eq!(keys, [("A", "1"), ("B", "x=y"), ("C", "line\nnext")]);
    }

    #[test]
    fn the_login_path_and_locale_are_merged_over_the_process_env() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        std::fs::create_dir_all(home.join(".local/bin")).unwrap();
        let seen = tmp.path().join("cwd");
        let shell = fake_shell(
            tmp.path(),
            &format!(
                "pwd > '{}'\nprintf 'PATH=/login/bin\\000LANG=fr_FR.UTF-8\\000SECRET=no\\000'",
                seen.display()
            ),
        );
        let base = vec![
            ("PATH".into(), "/usr/bin".into()),
            ("HOME".into(), home.clone().into_os_string()),
        ];
        let env = login_environment_from(
            &run_login_shell(&shell, &home, Duration::from_secs(2)),
            &home,
            base,
        );
        let get = |k: &str| env.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        let path: Vec<PathBuf> = std::env::split_paths(&get("PATH").unwrap()).collect();
        assert_eq!(path[0], PathBuf::from("/login/bin"));
        assert!(path.contains(&home.join(".local/bin")));
        assert_eq!(get("LANG").unwrap(), "fr_FR.UTF-8");
        assert_eq!(get("SECRET"), None);
        assert!(get("HOME").is_some());
        // The shell ran in the home directory, not a workspace folder.
        let cwd = std::fs::read_to_string(&seen).unwrap();
        assert_eq!(
            std::fs::canonicalize(cwd.trim()).unwrap(),
            std::fs::canonicalize(&home).unwrap()
        );
    }

    fn first_path(env: &[(OsString, OsString)]) -> PathBuf {
        let path = &env.iter().find(|(k, _)| k == "PATH").unwrap().1;
        std::env::split_paths(path).next().unwrap()
    }

    #[test]
    fn a_slow_or_failing_shell_falls_back_to_the_process_env() {
        let tmp = tempfile::tempdir().unwrap();
        let base = vec![("PATH".into(), "/usr/bin".into())];
        let slow = fake_shell(tmp.path(), "sleep 5");
        let start = Instant::now();
        let env = login_environment_from(
            &run_login_shell(&slow, tmp.path(), Duration::from_millis(200)),
            tmp.path(),
            base.clone(),
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(first_path(&env), PathBuf::from("/usr/bin"));
        let failing = fake_shell(tmp.path(), "exit 1");
        let env = login_environment_from(
            &run_login_shell(&failing, tmp.path(), Duration::from_secs(2)),
            tmp.path(),
            base,
        );
        assert_eq!(first_path(&env), PathBuf::from("/usr/bin"));
    }

    fn probe(
        env: Option<&str>,
        account: Option<&str>,
        etc: &[&str],
        path: &[&str],
        existing: &[&str],
    ) -> ShellProbe {
        let existing: BTreeSet<PathBuf> = existing.iter().map(PathBuf::from).collect();
        ShellProbe {
            env_shell: env.map(PathBuf::from),
            account_shell: account.map(PathBuf::from),
            etc_shells: etc.iter().map(PathBuf::from).collect(),
            path_dirs: path.iter().map(PathBuf::from).collect(),
            is_executable: Box::new(move |p| existing.contains(p)),
        }
    }

    fn login() -> Vec<String> {
        vec!["-l".to_string()]
    }

    #[test]
    fn env_shell_wins_and_runs_as_a_login_shell() {
        let p = probe(
            Some("/bin/zsh"),
            Some("/bin/bash"),
            &[],
            &[],
            &["/bin/zsh", "/bin/bash"],
        );
        assert_eq!(resolve_shell(None, &[], &p), ("/bin/zsh".into(), login()));
    }

    #[test]
    fn account_shell_is_used_when_shell_is_unset() {
        let p = probe(None, Some("/bin/zsh"), &[], &[], &["/bin/zsh"]);
        assert_eq!(resolve_shell(None, &[], &p), ("/bin/zsh".into(), login()));
    }

    #[test]
    fn a_stale_env_shell_falls_through_to_the_account_shell() {
        let p = probe(
            Some("/opt/homebrew/bin/fish"),
            Some("/bin/zsh"),
            &[],
            &[],
            &["/bin/zsh"],
        );
        assert_eq!(resolve_shell(None, &[], &p).0, PathBuf::from("/bin/zsh"));
    }

    #[test]
    fn etc_shells_supply_the_first_installed_of_zsh_bash_fish() {
        let p = probe(
            None,
            None,
            &["/bin/sh", "/bin/bash", "/bin/zsh"],
            &[],
            &["/bin/bash", "/bin/zsh"],
        );
        assert_eq!(resolve_shell(None, &[], &p).0, PathBuf::from("/bin/zsh"));
        let p = probe(None, None, &["/bin/bash"], &[], &["/bin/bash"]);
        assert_eq!(resolve_shell(None, &[], &p).0, PathBuf::from("/bin/bash"));
    }

    #[test]
    fn path_is_searched_when_etc_shells_has_nothing() {
        let p = probe(
            None,
            None,
            &[],
            &["/usr/bin", "/opt/homebrew/bin"],
            &["/opt/homebrew/bin/fish"],
        );
        assert_eq!(
            resolve_shell(None, &[], &p),
            ("/opt/homebrew/bin/fish".into(), login())
        );
    }

    #[test]
    fn nothing_found_is_bin_sh() {
        let p = probe(None, None, &[], &["/usr/bin"], &[]);
        assert_eq!(resolve_shell(None, &[], &p), ("/bin/sh".into(), login()));
    }

    #[test]
    fn a_configured_bare_name_is_found_on_path_and_keeps_its_args() {
        let p = probe(
            Some("/bin/zsh"),
            None,
            &[],
            &["/usr/local/bin"],
            &["/usr/local/bin/fish", "/bin/zsh"],
        );
        let args = vec!["--private".to_string()];
        assert_eq!(
            resolve_shell(Some("fish"), &args, &p),
            ("/usr/local/bin/fish".into(), args.clone())
        );
        assert_eq!(
            resolve_shell(Some("/bin/bash"), &[], &p),
            ("/bin/bash".into(), vec![])
        );
        assert_eq!(
            resolve_shell(Some("missing"), &[], &p).0,
            PathBuf::from("missing")
        );
    }

    #[test]
    fn relative_path_entries_are_never_searched() {
        let p = probe(
            None,
            None,
            &[],
            &[".", "", "bin", "/usr/bin"],
            &["./zsh", "zsh", "bin/zsh", "/usr/bin/bash"],
        );
        assert_eq!(
            resolve_shell(None, &[], &p).0,
            PathBuf::from("/usr/bin/bash")
        );
        let p = probe(None, None, &[], &[".", ""], &["./zsh", "zsh"]);
        assert_eq!(resolve_shell(None, &[], &p).0, PathBuf::from("/bin/sh"));
    }

    #[test]
    fn etc_shells_ignores_comments_and_blanks() {
        let text = "# list\n/bin/sh\n\n  /bin/zsh  \n#/bin/fish\n";
        assert_eq!(
            parse_etc_shells(text),
            vec![PathBuf::from("/bin/sh"), PathBuf::from("/bin/zsh")]
        );
    }

    #[test]
    fn env_has_the_terminal_variables() {
        let env = terminal_env_from(|k| (k == "LANG").then(|| "vi_VN.UTF-8".to_string()));
        assert_eq!(env["TERM"], "xterm-256color");
        assert_eq!(env["COLORTERM"], "truecolor");
        assert_eq!(env["TERM_PROGRAM"], "Coris");
        assert_eq!(env["TERM_PROGRAM_VERSION"], env!("CARGO_PKG_VERSION"));
        assert!(!env.contains_key("LANG"), "an existing locale is kept");
    }

    #[test]
    fn lang_is_set_only_without_any_locale() {
        let none = terminal_env_from(|_| None);
        assert_eq!(none["LANG"], "en_US.UTF-8");
        let lc = terminal_env_from(|k| (k == "LC_ALL").then(|| "C".to_string()));
        assert!(!lc.contains_key("LANG"));
    }
}
