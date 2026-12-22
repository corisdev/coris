//! The arguments of `coris` (contracts/cli.md): seven options and paths,
//! read by hand (research R13).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::{
    AGENT_VAR, FileTarget, Invocation, OpenRequest, Origin, Target, WINDOW_VAR, WindowChoice,
};
use crate::WORKSPACE_FILE_EXTENSION;

pub const HELP: &str = "\
Usage: coris [options] [paths...]

  coris .                     Open the current folder
  coris src/main.rs:42        Open a file at a line (file:line[:column])
  coris api web               Open two folders in one workspace

Options:
  -n, --new-window            Open in a new window
  -r, --reuse-window          Open in the last active window
  -a, --add <folder>          Add a folder to the last active window
  -d, --diff <file> <file>    Compare two files
  -w, --wait                  Wait until the files are closed
  -v, --version               Print the version
  -h, --help                  Print this help
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgsError {
    /// Wrong options: exit 2.
    Usage(String),
    /// Options that are right but cannot be done: exit 1.
    Failed(String),
}

fn usage<T>(text: impl Into<String>) -> Result<T, ArgsError> {
    Err(ArgsError::Usage(text.into()))
}

/// Reads the arguments after the program's name. `cwd` is where the command
/// ran; `env` reads its environment.
pub fn parse(
    args: impl IntoIterator<Item = OsString>,
    cwd: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<Invocation, ArgsError> {
    let mut window: Option<(WindowChoice, &str)> = None;
    let (mut diff, mut wait) = (false, false);
    let mut paths = Vec::new();
    let mut options = true;
    for arg in args {
        if !options || !arg.as_encoded_bytes().starts_with(b"-") {
            paths.push(arg);
            continue;
        }
        let choice = match arg.to_str() {
            Some("--") => {
                options = false;
                continue;
            }
            Some("-h" | "--help") => return Ok(Invocation::Help),
            Some("-v" | "--version") => return Ok(Invocation::Version),
            Some("-d" | "--diff") => {
                diff = true;
                continue;
            }
            Some("-w" | "--wait") => {
                wait = true;
                continue;
            }
            Some("-n" | "--new-window") => (WindowChoice::New, "--new-window"),
            Some("-r" | "--reuse-window") => (WindowChoice::Reuse, "--reuse-window"),
            Some("-a" | "--add") => (WindowChoice::Add, "--add"),
            _ => return usage(format!("unknown option '{}'", arg.to_string_lossy())),
        };
        match window {
            Some((other, name)) if other != choice.0 => {
                return usage(format!("{name} and {} cannot be used together", choice.1));
            }
            _ => window = Some(choice),
        }
    }
    if let (true, Some((_, name))) = (diff, window) {
        return usage(format!("{name} and --diff cannot be used together"));
    }
    let targets = paths
        .iter()
        .map(|path| target(path, cwd))
        .collect::<Result<Vec<_>, _>>()?;
    let window = window.map_or(WindowChoice::Auto, |(choice, _)| choice);

    let files = targets
        .iter()
        .filter(|t| matches!(t, Target::File(_)))
        .count();
    let workspaces = targets
        .iter()
        .filter(|t| matches!(t, Target::WorkspaceFile(_)))
        .count();
    let folders = targets.len() - files - workspaces;
    if diff && (files != 2 || targets.len() != 2) {
        return usage("--diff needs two files");
    }
    if window == WindowChoice::Add && (folders != 1 || targets.len() != 1) {
        return usage("--add needs one folder");
    }
    if workspaces > 1 || (workspaces == 1 && folders > 0) {
        return usage("a workspace file opens alone");
    }
    if wait && files == 0 {
        return usage("--wait needs a file");
    }
    Ok(Invocation::Open(OpenRequest {
        targets,
        window,
        diff,
        wait,
        origin: origin(env),
    }))
}

/// What `typed` names. The whole name comes first: `:42` is a line only
/// when no file is really called that.
fn target(typed: &OsStr, cwd: &Path) -> Result<Target, ArgsError> {
    let missing = || {
        ArgsError::Failed(format!(
            "{}: no such file or folder",
            typed.to_string_lossy()
        ))
    };
    if typed.is_empty() {
        return Err(missing());
    }
    let path = cwd.join(typed);
    if path.is_dir() {
        return Ok(Target::Folder(crate::canonical(&path)));
    }
    if path.exists() {
        let path = in_real_folder(&path);
        return Ok(
            if path.extension() == Some(OsStr::new(WORKSPACE_FILE_EXTENSION)) {
                Target::WorkspaceFile(path)
            } else {
                Target::File(FileTarget {
                    path,
                    line: None,
                    column: None,
                })
            },
        );
    }
    let (name, last) = number_suffix(typed).ok_or_else(missing)?;
    let at = |name: &OsStr, line, column| {
        let path = cwd.join(name);
        path.is_file().then(|| {
            Target::File(FileTarget {
                path: in_real_folder(&path),
                line: Some(line),
                column,
            })
        })
    };
    at(&name, last, None)
        .or_else(|| {
            let (name, line) = number_suffix(&name)?;
            at(&name, line, Some(last))
        })
        .ok_or_else(missing)
}

/// `path` with the links of its folder resolved, so that it is found under
/// the workspace folder that holds it; a link to a file stays one, as when
/// it is opened from the Explorer.
fn in_real_folder(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => crate::canonical(parent).join(name),
        _ => path.to_path_buf(),
    }
}

/// `name:42` as `name` and 42.
fn number_suffix(text: &OsStr) -> Option<(OsString, u32)> {
    let bytes = text.as_encoded_bytes();
    let colon = bytes.iter().rposition(|b| *b == b':')?;
    let digits = std::str::from_utf8(&bytes[colon + 1..]).ok()?;
    if colon == 0 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    #[cfg(unix)]
    let name = {
        use std::os::unix::ffi::OsStrExt as _;
        OsStr::from_bytes(&bytes[..colon]).to_owned()
    };
    #[cfg(not(unix))]
    let name = OsString::from(&text.to_str()?[..colon]);
    Some((name, number.max(1)))
}

fn origin(env: impl Fn(&str) -> Option<OsString>) -> Option<Origin> {
    let value = env(WINDOW_VAR)?;
    let (process, window) = value.to_str()?.split_once('-')?;
    Some(Origin {
        process: process.parse().ok()?,
        window: window.parse().ok()?,
        agent: env(AGENT_VAR).is_some_and(|v| v == "1"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(tempfile::TempDir);

    impl Place {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["api", "web", "with space"] {
                std::fs::create_dir(dir.path().join(folder)).unwrap();
            }
            for file in [
                "a.rs",
                "b.rs",
                "x:42",
                "-dash",
                "shop.coris-workspace",
                "two.coris-workspace",
                "with space/c d.txt",
            ] {
                std::fs::write(dir.path().join(file), "").unwrap();
            }
            Self(dir)
        }

        fn root(&self) -> PathBuf {
            self.0.path().canonicalize().unwrap()
        }

        fn parse(&self, args: &[&str]) -> Result<Invocation, ArgsError> {
            parse(args.iter().map(OsString::from), self.0.path(), |_| None)
        }

        fn open(&self, args: &[&str]) -> OpenRequest {
            match self.parse(args) {
                Ok(Invocation::Open(request)) => request,
                other => panic!("{args:?}: {other:?}"),
            }
        }

        fn folder(&self, name: &str) -> Target {
            Target::Folder(self.root().join(name))
        }

        fn file(&self, name: &str, line: Option<u32>, column: Option<u32>) -> Target {
            Target::File(FileTarget {
                path: self.root().join(name),
                line,
                column,
            })
        }
    }

    #[test]
    fn paths_become_absolute_targets() {
        let p = Place::new();
        for (args, targets) in [
            (vec![], vec![]),
            (vec!["."], vec![Target::Folder(p.root())]),
            (vec!["api/.."], vec![Target::Folder(p.root())]),
            (vec!["api", "web"], vec![p.folder("api"), p.folder("web")]),
            (vec!["a.rs"], vec![p.file("a.rs", None, None)]),
            (vec!["a.rs:42"], vec![p.file("a.rs", Some(42), None)]),
            (vec!["a.rs:42:7"], vec![p.file("a.rs", Some(42), Some(7))]),
            (vec!["a.rs:0"], vec![p.file("a.rs", Some(1), None)]),
            // A file really called `x:42`.
            (vec!["x:42"], vec![p.file("x:42", None, None)]),
            (vec!["x:42:7"], vec![p.file("x:42", Some(7), None)]),
            (
                vec!["with space/../with space/c d.txt"],
                vec![p.file("with space/c d.txt", None, None)],
            ),
            (vec!["--", "-dash"], vec![p.file("-dash", None, None)]),
            (
                vec!["shop.coris-workspace", "a.rs"],
                vec![
                    Target::WorkspaceFile(p.root().join("shop.coris-workspace")),
                    p.file("a.rs", None, None),
                ],
            ),
        ] {
            assert_eq!(p.open(&args).targets, targets, "{args:?}");
        }
        let absolute = p.root().join("api");
        assert_eq!(
            p.open(&[absolute.to_str().unwrap()]).targets,
            [p.folder("api")]
        );
    }

    #[test]
    fn options_long_and_short() {
        let p = Place::new();
        for (short, long, window) in [
            ("-n", "--new-window", WindowChoice::New),
            ("-r", "--reuse-window", WindowChoice::Reuse),
            ("-a", "--add", WindowChoice::Add),
        ] {
            assert_eq!(p.open(&[short, "api"]).window, window);
            assert_eq!(p.open(&["api", long, long]).window, window);
        }
        for d in ["-d", "--diff"] {
            assert!(p.open(&[d, "a.rs", "b.rs"]).diff);
        }
        for w in ["-w", "--wait"] {
            assert!(p.open(&[w, "a.rs"]).wait);
        }
        assert!(p.open(&["-d", "-w", "a.rs", "b.rs"]).wait);
        for (args, wanted) in [
            (["-h"], Invocation::Help),
            (["--help"], Invocation::Help),
            (["-v"], Invocation::Version),
            (["--version"], Invocation::Version),
        ] {
            assert_eq!(p.parse(&args), Ok(wanted));
        }
    }

    #[test]
    fn wrong_options_are_named() {
        let p = Place::new();
        for (args, text) in [
            (vec!["-x"], "unknown option '-x'"),
            (vec!["-nw", "a.rs"], "unknown option '-nw'"),
            (vec!["-"], "unknown option '-'"),
            (
                vec!["-n", "-r", "api"],
                "--new-window and --reuse-window cannot be used together",
            ),
            (
                vec!["-a", "-n", "api"],
                "--add and --new-window cannot be used together",
            ),
            (
                vec!["-d", "-n", "a.rs", "b.rs"],
                "--new-window and --diff cannot be used together",
            ),
            (vec!["-w"], "--wait needs a file"),
            (vec!["-w", "api"], "--wait needs a file"),
            (vec!["-d", "a.rs"], "--diff needs two files"),
            (vec!["-d", "a.rs", "api"], "--diff needs two files"),
            (vec!["-a"], "--add needs one folder"),
            (vec!["-a", "api", "web"], "--add needs one folder"),
            (vec!["-a", "a.rs"], "--add needs one folder"),
            (
                vec!["shop.coris-workspace", "api"],
                "a workspace file opens alone",
            ),
            (
                vec!["shop.coris-workspace", "two.coris-workspace"],
                "a workspace file opens alone",
            ),
        ] {
            assert_eq!(
                p.parse(&args),
                Err(ArgsError::Usage(text.into())),
                "{args:?}"
            );
        }
    }

    #[test]
    fn a_missing_path_is_named_as_typed() {
        let p = Place::new();
        for name in [
            "nowhere",
            "nowhere:42",
            "api:42",
            "a.rs:",
            "a.rs:x",
            ":42",
            "",
        ] {
            assert_eq!(
                p.parse(&[name]),
                Err(ArgsError::Failed(format!("{name}: no such file or folder"))),
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_and_names_that_are_not_utf8() {
        use std::os::unix::ffi::OsStringExt as _;
        let p = Place::new();
        let link = p.root().join("link");
        std::os::unix::fs::symlink(p.root().join("api"), &link).unwrap();
        std::fs::write(p.root().join("api/in.rs"), "").unwrap();
        assert_eq!(p.open(&["link"]).targets, [p.folder("api")]);
        assert_eq!(
            p.open(&["link/in.rs"]).targets,
            [p.file("api/in.rs", None, None)]
        );

        // macOS refuses such names; there is nothing to open there.
        let odd = OsString::from_vec(b"odd\xff".to_vec());
        if std::fs::write(p.root().join(&odd), "").is_ok() {
            let mut typed = odd.clone();
            typed.push(":3");
            let Ok(Invocation::Open(request)) = parse([typed], p.0.path(), |_| None) else {
                panic!("not opened");
            };
            assert_eq!(
                request.targets,
                [Target::File(FileTarget {
                    path: p.root().join(odd),
                    line: Some(3),
                    column: None,
                })]
            );
        }
    }

    #[test]
    fn the_window_it_ran_in_comes_from_the_environment() {
        let p = Place::new();
        let origin = |window: &'static str, agent: Option<&'static str>| {
            let env = move |key: &str| match key {
                WINDOW_VAR => Some(window.into()),
                AGENT_VAR => agent.map(Into::into),
                _ => None,
            };
            match parse([], p.0.path(), env) {
                Ok(Invocation::Open(request)) => request.origin,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            origin("12-34", None),
            Some(Origin {
                process: 12,
                window: 34,
                agent: false
            })
        );
        assert!(origin("12-34", Some("1")).unwrap().agent);
        for bad in ["", "12", "12-", "a-b", "-1-2"] {
            assert_eq!(origin(bad, None), None, "{bad}");
        }
    }
}
