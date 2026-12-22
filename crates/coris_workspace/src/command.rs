//! The `coris` command (`058`): what its arguments ask for, how it reaches
//! the running Coris, which window that opens them in, and the link that
//! puts it on `PATH`.
//!
//! The app's own program is the command unless it is told to be the app
//! (research R1). Nothing here runs anything from a folder.

pub mod args;
#[cfg(unix)]
pub mod channel;
pub mod link;
pub mod route;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The program of the Coris a terminal or an agent belongs to.
pub const EXE_VAR: &str = "CORIS_EXE";
/// `<process id>-<window>`: the window a terminal or an agent belongs to.
pub const WINDOW_VAR: &str = "CORIS_WINDOW";
/// Set for agents only: their tabs open without the focus.
pub const AGENT_VAR: &str = "CORIS_AGENT";

/// Starts the app as its icon does.
pub const APP_ARG: &str = "--app";
/// Starts the app with no window: the first request opens one.
pub const APP_FOR_COMMAND_ARG: &str = "--app-for-command";

/// What the arguments ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    Help,
    Version,
    Open(OpenRequest),
}

/// What a command asks the running Coris to open (data-model.md).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    /// Absolute and existing; empty asks Coris to come to the front.
    pub targets: Vec<Target>,
    #[serde(default)]
    pub window: WindowChoice,
    /// Compare the two files.
    #[serde(default)]
    pub diff: bool,
    /// Answer again once the tabs are closed.
    #[serde(default)]
    pub wait: bool,
    #[serde(default)]
    pub origin: Option<Origin>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowChoice {
    #[default]
    Auto,
    New,
    Reuse,
    Add,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Folder(#[serde(with = "wire_path")] PathBuf),
    WorkspaceFile(#[serde(with = "wire_path")] PathBuf),
    File(FileTarget),
}

/// A file, and where to put the cursor, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTarget {
    #[serde(with = "wire_path")]
    pub path: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// The window a command ran in, when it ran inside Coris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// Another Coris's windows are not this one's.
    pub process: u32,
    pub window: u64,
    pub agent: bool,
}

/// Paths travel as the system's own strings, so none is lost for not being
/// UTF-8.
mod wire_path {
    use super::*;

    pub fn serialize<S: serde::Serializer>(path: &Path, s: S) -> Result<S::Ok, S::Error> {
        path.as_os_str().serialize(s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
        OsString::deserialize(d).map(PathBuf::from)
    }
}

/// What Coris tells a command (contracts/channel.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// A question about quitting is up: the command keeps waiting.
    Held(bool),
    /// Done, or the user has been asked.
    Accepted {
        message: Option<String>,
    },
    /// The last waited tab closed, or Coris quit normally.
    Done(bool),
    Failed {
        reason: String,
    },
}

/// The way back to one command. Dropping it ends the connection, which a
/// command that has no answer yet takes as "Coris quit".
pub struct Reply(Box<dyn FnMut(Answer) + Send>);

impl Reply {
    pub fn new(send: impl FnMut(Answer) + Send + 'static) -> Self {
        Self(Box::new(send))
    }

    pub fn send(&mut self, answer: Answer) {
        (self.0)(answer)
    }
}

/// What arrives from the commands.
pub enum Incoming {
    Request {
        /// Names the connection for [`Incoming::Gone`].
        id: u64,
        request: OpenRequest,
        reply: Reply,
    },
    /// The command ended, or was interrupted.
    Gone(u64),
}

/// This program, links resolved: `coris` is started through one.
pub(crate) fn current_exe() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    crate::canonical(&exe)
}

/// The variables that make `coris` work in a terminal or for an agent of the
/// window `window`, with nothing installed (research R10). `path` is the
/// `PATH` they would have.
pub fn environment(window: u64, agent: bool, path: Option<OsString>) -> Vec<(OsString, OsString)> {
    environment_of(&current_exe(), std::process::id(), window, agent, path)
}

fn environment_of(
    exe: &Path,
    process: u32,
    window: u64,
    agent: bool,
    path: Option<OsString>,
) -> Vec<(OsString, OsString)> {
    let mut vars = vec![
        (EXE_VAR.into(), exe.into()),
        (WINDOW_VAR.into(), format!("{process}-{window}").into()),
        // Emptied for a terminal, should Coris itself have it.
        (AGENT_VAR.into(), if agent { "1" } else { "" }.into()),
    ];
    let mut folders: Vec<PathBuf> = path.iter().flat_map(std::env::split_paths).collect();
    if let Some(folder) = exe.parent()
        && !folders.iter().any(|f| f == folder)
    {
        folders.insert(0, folder.into());
        if let Ok(joined) = std::env::join_paths(folders) {
            vars.push(("PATH".into(), joined));
        }
    }
    vars
}

/// How the app starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// As from its icon.
    Normal,
    /// By the update helper (`045`).
    AfterUpdate,
    /// By a command, whose request opens the first window.
    ForCommand,
}

/// What is left to do after [`run`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Exit(u8),
    /// A source build with no Coris running becomes the app itself, so that
    /// `cargo run` keeps its output and Ctrl C (research R1).
    BecomeApp(Start),
}

/// Runs the command with the arguments after the program's name.
#[cfg(unix)]
pub fn run(args: Vec<OsString>, version: &str) -> Outcome {
    use crate::updates;

    let exe = current_exe();
    let source_build = updates::is_source_build(&exe, cfg!(debug_assertions));
    if let Some(other) = handover(&exe, source_build, std::env::var_os(EXE_VAR)) {
        use std::os::unix::process::CommandExt as _;
        // Without the variable: never handed on twice. It returns only when
        // it could not; this copy answers then.
        let _ = std::process::Command::new(other)
            .args(&args)
            .env_remove(EXE_VAR)
            .exec();
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let request = match args::parse(args, &cwd, |key| std::env::var_os(key)) {
        Ok(Invocation::Help) => {
            print(args::HELP);
            return Outcome::Exit(0);
        }
        Ok(Invocation::Version) => {
            print(&format!("coris {version}\n"));
            return Outcome::Exit(0);
        }
        Ok(Invocation::Open(request)) => request,
        Err(args::ArgsError::Failed(reason)) => {
            eprintln!("coris: {reason}");
            return Outcome::Exit(1);
        }
        Err(args::ArgsError::Usage(reason)) => {
            eprintln!("coris: {reason}\nTry 'coris --help'.");
            return Outcome::Exit(2);
        }
    };
    // With nothing to open it starts as from its icon, and the last windows
    // come back as Settings say (US1.7).
    let (start, flag) = if request.targets.is_empty() {
        (Start::Normal, APP_ARG)
    } else {
        (Start::ForCommand, APP_FOR_COMMAND_ARG)
    };
    let data = crate::user_data_dir();
    if source_build && !channel::running(&data) {
        std::thread::spawn(move || send(&data, &request, || Ok(None)));
        return Outcome::BecomeApp(start);
    }
    Outcome::Exit(send(&data, &request, || {
        // An update may be putting the new program in place.
        updates::wait_for_swap(&updates::UpdateDir::new(&data));
        channel::start_app(&exe, flag, updates::Os::current())
    }))
}

/// Sends the request and prints what comes of it; the exit code.
#[cfg(unix)]
fn send(
    data: &Path,
    request: &OpenRequest,
    start: impl FnMut() -> Result<Option<std::process::Child>, String>,
) -> u8 {
    match channel::send(data, request, channel::Limits::default(), start) {
        Ok(message) => {
            if let Some(message) = message {
                print(&format!("{message}\n"));
            }
            0
        }
        Err(reason) => {
            eprintln!("coris: {reason}");
            1
        }
    }
}

/// To the standard output, which may be closed (`coris --help | head -1`).
#[cfg(unix)]
fn print(text: &str) {
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

/// The program that answers instead of `exe`: the one of the Coris whose
/// terminal this is (FR-017). A source build is run to be tried, so it
/// always answers itself.
#[cfg(unix)]
fn handover(exe: &Path, source_build: bool, wanted: Option<OsString>) -> Option<PathBuf> {
    let wanted = crate::canonical(Path::new(&wanted?));
    (!source_build && wanted != exe && wanted.is_file()).then_some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_terminal_finds_its_own_coris() {
        let exe = Path::new("/apps/coris.app/bin/coris");
        let read = |vars: Vec<(OsString, OsString)>| {
            move |key: &str| {
                let found = vars.iter().find(|(k, _)| k == key);
                found.map(|(_, v)| v.clone())
            }
        };
        for agent in [false, true] {
            let vars = environment_of(exe, 12, 34, agent, Some("/usr/bin:/bin".into()));
            let env = read(vars);
            assert_eq!(env(EXE_VAR).unwrap(), exe);
            assert_eq!(env("PATH").unwrap(), "/apps/coris.app/bin:/usr/bin:/bin");
            let Ok(Invocation::Open(request)) = args::parse([], Path::new("/"), env) else {
                panic!("not read");
            };
            assert_eq!(
                request.origin,
                Some(Origin {
                    process: 12,
                    window: 34,
                    agent
                })
            );
        }
        // Once only.
        let there = Some("/usr/bin:/apps/coris.app/bin".into());
        let env = read(environment_of(exe, 12, 34, false, there));
        assert_eq!(env("PATH"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_terminals_own_coris_answers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (mine, other) = (root.join("mine"), root.join("other"));
        std::fs::write(&mine, "").unwrap();
        std::fs::write(&other, "").unwrap();
        let var = |path: &Path| Some(path.as_os_str().to_owned());
        assert_eq!(handover(&mine, false, var(&other)), Some(other.clone()));
        assert_eq!(handover(&mine, true, var(&other)), None);
        assert_eq!(handover(&mine, false, var(&mine)), None);
        assert_eq!(handover(&mine, false, var(&root.join("gone"))), None);
        assert_eq!(handover(&mine, false, None), None);
        let link = root.join("link");
        std::os::unix::fs::symlink(&mine, &link).unwrap();
        assert_eq!(handover(&mine, false, var(&link)), None);
    }

    #[test]
    fn a_request_survives_the_wire() {
        #[cfg(unix)]
        let odd = {
            use std::os::unix::ffi::OsStringExt as _;
            PathBuf::from(OsString::from_vec(b"/a/\xff b".to_vec()))
        };
        #[cfg(not(unix))]
        let odd = PathBuf::from("/a/b");
        let request = OpenRequest {
            targets: vec![
                Target::Folder(odd.clone()),
                Target::WorkspaceFile("/w.coris-workspace".into()),
                Target::File(FileTarget {
                    path: odd,
                    line: Some(42),
                    column: None,
                }),
            ],
            window: WindowChoice::Reuse,
            diff: false,
            wait: true,
            origin: Some(Origin {
                process: 7,
                window: 1 << 40,
                agent: true,
            }),
        };
        let line = serde_json::to_string(&request).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<OpenRequest>(&line).unwrap(), request);
    }

    #[test]
    fn answers_read_as_the_contract_writes_them() {
        for (answer, text) in [
            (Answer::Held(true), r#"{"held":true}"#),
            (
                Answer::Accepted { message: None },
                r#"{"accepted":{"message":null}}"#,
            ),
            (Answer::Done(true), r#"{"done":true}"#),
            (
                Answer::Failed { reason: "x".into() },
                r#"{"failed":{"reason":"x"}}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&answer).unwrap(), text);
            assert_eq!(serde_json::from_str::<Answer>(text).unwrap(), answer);
        }
    }
}
