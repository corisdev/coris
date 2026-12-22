//! How a command reaches the running Coris (contracts/channel.md): a lock
//! that keeps it to one Coris per data folder, a Unix socket beside it, and
//! both ends of the conversation. Only this file knows the JSON on it.

use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{AGENT_VAR, Answer, EXE_VAR, Incoming, OpenRequest, Reply, WINDOW_VAR};
use crate::updates::Os;

const PROTOCOL: u32 = 1;
const MAX_LINE: usize = 1 << 20;
const POLL: Duration = Duration::from_millis(20);

/// How long each side waits; tests shorten them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// For a Coris that is starting to open its socket.
    pub start: Duration,
    /// For an answer once connected.
    pub answer: Duration,
    /// For the request, on Coris's side.
    pub request: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(30),
            answer: Duration::from_secs(10),
            request: Duration::from_secs(5),
        }
    }
}

fn run_dir(data: &Path) -> PathBuf {
    data.join("run")
}

fn socket_path(data: &Path) -> PathBuf {
    run_dir(data).join("coris.sock")
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    protocol: u32,
    #[serde(flatten)]
    request: OpenRequest,
}

/// The one Coris of a data folder: it holds the lock until it ends, however
/// it ends.
pub struct Owner {
    lock: File,
    /// `None` when the socket cannot be made (the folder's path is too
    /// long): Coris works, commands say why they do not.
    listener: Option<UnixListener>,
}

impl Owner {
    /// Takes the lock of `data`, trying for `wait` while another Coris may
    /// be quitting; `None` when it stays taken.
    pub fn take(data: &Path, wait: Duration) -> std::io::Result<Option<Self>> {
        let dir = run_dir(data);
        std::fs::create_dir_all(data)?;
        // Private before the socket exists, so there is no moment when
        // another user could connect (FR-008).
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
            }
            made => made?,
        }
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("lock"))?;
        let end = Instant::now() + wait;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(POLL),
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
        // Left by a Coris that ended: nobody else holds the lock.
        let socket = socket_path(data);
        let _ = std::fs::remove_file(&socket);
        Ok(Some(Self {
            lock,
            listener: UnixListener::bind(&socket).ok(),
        }))
    }

    /// Hands every request to `on`, from threads of its own, until the
    /// process ends.
    pub fn serve(self, limits: Limits, on: impl Fn(Incoming) + Send + Sync + 'static) {
        let on = Arc::new(on);
        std::thread::spawn(move || {
            let _lock = self.lock;
            let Some(listener) = self.listener else {
                loop {
                    std::thread::park();
                }
            };
            for (id, stream) in (0..).zip(listener.incoming()) {
                let Ok(stream) = stream else {
                    // Out of file descriptors, say: not in a busy loop.
                    std::thread::sleep(POLL);
                    continue;
                };
                let on = on.clone();
                std::thread::spawn(move || attend(id, stream, limits, &*on));
            }
        });
    }
}

/// One command, from its request until it goes away.
fn attend(id: u64, stream: UnixStream, limits: Limits, on: &(dyn Fn(Incoming) + Send + Sync)) {
    let Ok(out) = stream.try_clone() else { return };
    let mut out = Out(out);
    let mut lines = Lines::new(stream);
    let Ok(line) = lines.next(Some(Instant::now() + limits.request)) else {
        return;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&line) else {
        return;
    };
    // Looked at first: another protocol may have another request.
    let protocol = value.get("protocol").and_then(|p| p.as_u64());
    if protocol.is_some_and(|p| p != u64::from(PROTOCOL)) {
        out.write(&Answer::Failed {
            reason: "Coris was updated; restart it to use this command".into(),
        });
        return;
    }
    let Ok(envelope) = serde_json::from_value::<Envelope>(value) else {
        return;
    };
    on(Incoming::Request {
        id,
        request: envelope.request,
        reply: Reply::new(move |answer| out.write(&answer)),
    });
    lines.until_closed();
    on(Incoming::Gone(id));
}

/// Coris's end; the connection ends with it.
struct Out(UnixStream);

impl Out {
    fn write(&mut self, answer: &Answer) {
        // A command that is gone needs no answer.
        let _ = write_line(&mut self.0, answer);
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

fn write_line(stream: &mut UnixStream, value: &impl Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// Why no line came.
#[derive(Debug, PartialEq, Eq)]
enum NoLine {
    Closed,
    TimedOut,
    TooLong,
}

struct Lines {
    stream: UnixStream,
    read: Vec<u8>,
}

impl Lines {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            read: Vec::new(),
        }
    }

    fn next(&mut self, deadline: Option<Instant>) -> Result<Vec<u8>, NoLine> {
        let mut chunk = [0; 8192];
        loop {
            if let Some(end) = self.read.iter().position(|b| *b == b'\n') {
                let rest = self.read.split_off(end + 1);
                return Ok(std::mem::replace(&mut self.read, rest));
            }
            if self.read.len() > MAX_LINE {
                return Err(NoLine::TooLong);
            }
            let left = match deadline.map(|d| d.saturating_duration_since(Instant::now())) {
                Some(Duration::ZERO) => return Err(NoLine::TimedOut),
                left => left,
            };
            if self.stream.set_read_timeout(left).is_err() {
                return Err(NoLine::Closed);
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err(NoLine::Closed),
                Ok(n) => self.read.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Err(NoLine::Closed),
            }
        }
    }

    fn until_closed(mut self) {
        let _ = self.stream.set_read_timeout(None);
        let _ = std::io::copy(&mut self.stream, &mut std::io::sink());
    }
}

/// A Coris of `data` answers its socket.
pub fn running(data: &Path) -> bool {
    UnixStream::connect(socket_path(data)).is_ok()
}

/// Sends `request` to the Coris of `data`, calling `start` when none runs,
/// and waits for its answer: the text to print, or why it could not be done.
pub fn send(
    data: &Path,
    request: &OpenRequest,
    limits: Limits,
    mut start: impl FnMut() -> Result<Option<Child>, String>,
) -> Result<Option<String>, String> {
    for _ in 0..2 {
        let stream = match UnixStream::connect(socket_path(data)) {
            Ok(stream) => stream,
            Err(e) if e.kind() == ErrorKind::InvalidInput => {
                return Err(format!(
                    "the data folder's path is too long: {}",
                    data.display()
                ));
            }
            Err(_) => started(data, limits.start, start()?)?,
        };
        if let Some(result) = converse(stream, request, limits.answer) {
            return result;
        }
        // It quit before it answered: once more, with a new one.
    }
    Err("Coris closed unexpectedly".into())
}

/// The connection to the Coris that is starting.
fn started(data: &Path, wait: Duration, mut child: Option<Child>) -> Result<UnixStream, String> {
    let end = Instant::now() + wait;
    loop {
        if let Ok(stream) = UnixStream::connect(socket_path(data)) {
            return Ok(stream);
        }
        // One that lost to another start ends well, and the other answers.
        let failed = child
            .as_mut()
            .and_then(|c| c.try_wait().ok().flatten())
            .is_some_and(|status| !status.success());
        if failed || Instant::now() >= end {
            return Err("Coris did not start".into());
        }
        std::thread::sleep(POLL);
    }
}

/// `None` when Coris ended before it took the request.
fn converse(
    mut stream: UnixStream,
    request: &OpenRequest,
    wait: Duration,
) -> Option<Result<Option<String>, String>> {
    let envelope = Envelope {
        protocol: PROTOCOL,
        request: request.clone(),
    };
    write_line(&mut stream, &envelope).ok()?;
    let mut lines = Lines::new(stream);
    let mut deadline = Some(Instant::now() + wait);
    let mut accepted = false;
    loop {
        let answer = match lines.next(deadline) {
            Ok(line) => serde_json::from_slice(&line).ok(),
            Err(NoLine::Closed) if accepted => {
                return Some(Err("Coris closed unexpectedly".into()));
            }
            Err(NoLine::Closed) => return None,
            Err(_) => None,
        };
        match answer {
            Some(Answer::Held(_)) => deadline = None,
            Some(Answer::Accepted { .. }) if request.wait => {
                accepted = true;
                deadline = None;
            }
            Some(Answer::Accepted { message }) => return Some(Ok(message)),
            Some(Answer::Done(_)) => return Some(Ok(None)),
            Some(Answer::Failed { reason }) => return Some(Err(reason)),
            None => return Some(Err("Coris is not answering".into())),
        }
    }
}

/// Starts `exe` as the app, free of the terminal (research R2). `flag` is
/// `--app` or `--app-for-command`.
pub fn start_app(exe: &Path, flag: &str, os: Os) -> Result<Option<Child>, String> {
    let desktop = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
    let no_desktop = || "Coris needs a desktop session".to_owned();
    if os != Os::MacOs && !desktop {
        return Err(no_desktop());
    }
    let (mut command, opener) = app_command(exe, flag, os);
    if opener {
        // `open` returns once macOS has started it.
        return match command.status() {
            Ok(status) if status.success() => Ok(None),
            _ => Err(no_desktop()),
        };
    }
    command
        .spawn()
        .map(Some)
        .map_err(|e| format!("Coris did not start: {e}"))
}

/// The command that starts the app, and whether it is macOS's `open`.
fn app_command(exe: &Path, flag: &str, os: Os) -> (Command, bool) {
    let bundle = (os == Os::MacOs)
        .then(|| crate::updates::bundle_of(exe))
        .flatten();
    let mut command = match &bundle {
        Some(bundle) => {
            // As from Finder, so that permissions are asked for Coris and
            // not for the terminal. Whether one runs is the lock's to say.
            let mut open = Command::new("/usr/bin/open");
            open.args(["-n", "-a"]).arg(bundle).arg("--args");
            open
        }
        None => Command::new(exe),
    };
    command
        .arg(flag)
        // A Coris started from an agent's shell is not the agent's.
        .env_remove(EXE_VAR)
        .env_remove(WINDOW_VAR)
        .env_remove(AGENT_VAR)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Closing the terminal ends the programs of its groups.
        .process_group(0);
    (command, bundle.is_some())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::super::{FileTarget, Target};
    use super::*;

    const SHORT: Limits = Limits {
        start: Duration::from_millis(400),
        answer: Duration::from_millis(300),
        request: Duration::from_millis(200),
    };

    fn request(wait: bool) -> OpenRequest {
        OpenRequest {
            targets: vec![Target::File(FileTarget {
                path: "/a".into(),
                line: None,
                column: None,
            })],
            wait,
            ..OpenRequest::default()
        }
    }

    fn own(data: &Path) -> Owner {
        Owner::take(data, Duration::ZERO).unwrap().unwrap()
    }

    fn serve(data: &Path) -> Receiver<Incoming> {
        let (tx, rx) = channel();
        own(data).serve(SHORT, move |incoming| {
            let _ = tx.send(incoming);
        });
        rx
    }

    fn never_started() -> Result<Option<Child>, String> {
        panic!("a Coris runs already")
    }

    /// A Coris that gives each request the next of `answers`, then lets go.
    fn answering(data: &Path, answers: Vec<Vec<Answer>>) {
        let rx = serve(data);
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for incoming in rx {
                if let Incoming::Request { mut reply, .. } = incoming {
                    for answer in answers.next().unwrap_or_default() {
                        reply.send(answer);
                    }
                }
            }
        });
    }

    fn accepted(message: Option<&str>) -> Answer {
        Answer::Accepted {
            message: message.map(Into::into),
        }
    }

    #[test]
    fn one_owner_until_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let first = own(dir.path());
        assert!(
            Owner::take(dir.path(), Duration::from_millis(50))
                .unwrap()
                .is_none()
        );
        let mode = std::fs::metadata(run_dir(dir.path()))
            .unwrap()
            .permissions();
        assert_eq!(mode.mode() & 0o777, 0o700);
        // Taken over as the first one ends, its socket replaced.
        let data = dir.path().to_path_buf();
        let second =
            std::thread::spawn(move || Owner::take(&data, Duration::from_secs(5)).unwrap());
        std::thread::sleep(Duration::from_millis(60));
        drop(first);
        assert!(second.join().unwrap().is_some_and(|o| o.listener.is_some()));
    }

    #[test]
    fn a_folder_open_to_others_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let run = run_dir(dir.path());
        std::fs::create_dir(&run).unwrap();
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _owner = own(dir.path());
        assert_eq!(
            std::fs::metadata(&run).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }

    #[test]
    fn answers_become_results() {
        let dir = tempfile::tempdir().unwrap();
        let failed = Answer::Failed {
            reason: "no".into(),
        };
        answering(
            dir.path(),
            vec![
                vec![accepted(None)],
                vec![accepted(Some("Added."))],
                vec![failed.clone()],
                vec![Answer::Held(true), accepted(None)],
            ],
        );
        let ask = || send(dir.path(), &request(false), SHORT, never_started);
        assert_eq!(ask(), Ok(None));
        assert_eq!(ask(), Ok(Some("Added.".into())));
        assert_eq!(ask(), Err("no".into()));
        assert_eq!(ask(), Ok(None));
    }

    #[test]
    fn a_held_command_outlives_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let rx = serve(dir.path());
        std::thread::spawn(move || {
            let Ok(Incoming::Request { mut reply, .. }) = rx.recv() else {
                return;
            };
            reply.send(Answer::Held(true));
            std::thread::sleep(SHORT.answer * 2);
            reply.send(accepted(None));
        });
        assert_eq!(
            send(dir.path(), &request(false), SHORT, never_started),
            Ok(None)
        );
    }

    #[test]
    fn a_coris_that_quits_before_it_answers_is_asked_once_more() {
        let dir = tempfile::tempdir().unwrap();
        answering(
            dir.path(),
            vec![vec![Answer::Held(true)], vec![accepted(None)]],
        );
        assert_eq!(
            send(dir.path(), &request(false), SHORT, never_started),
            Ok(None)
        );
        assert_eq!(
            send(dir.path(), &request(false), SHORT, never_started),
            Err("Coris closed unexpectedly".into())
        );
    }

    #[test]
    fn a_hung_coris_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let _rx = serve(dir.path());
        assert_eq!(
            send(dir.path(), &request(false), SHORT, never_started),
            Err("Coris is not answering".into())
        );
    }

    #[test]
    fn waiting_ends_with_done_or_with_coris() {
        let dir = tempfile::tempdir().unwrap();
        answering(
            dir.path(),
            vec![
                vec![accepted(None), Answer::Done(true)],
                vec![accepted(None)],
            ],
        );
        let ask = || send(dir.path(), &request(true), SHORT, never_started);
        assert_eq!(ask(), Ok(None));
        assert_eq!(ask(), Err("Coris closed unexpectedly".into()));
    }

    #[test]
    fn coris_sees_a_command_go_away() {
        let dir = tempfile::tempdir().unwrap();
        let rx = serve(dir.path());
        let mut stream = UnixStream::connect(socket_path(dir.path())).unwrap();
        write_line(
            &mut stream,
            &Envelope {
                protocol: PROTOCOL,
                request: request(true),
            },
        )
        .unwrap();
        let Ok(Incoming::Request { id, reply, .. }) = rx.recv() else {
            panic!("no request");
        };
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(stream);
        assert!(matches!(rx.recv(), Ok(Incoming::Gone(gone)) if gone == id));
        drop(reply);
    }

    #[test]
    fn what_is_not_a_request_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let rx = serve(dir.path());
        let talk = |bytes: &[u8]| {
            let mut stream = UnixStream::connect(socket_path(dir.path())).unwrap();
            let _ = stream.write_all(bytes);
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            answer
        };
        assert_eq!(talk(b"nonsense\n"), "");
        assert_eq!(talk(b"{\"protocol\":1}\n"), "");
        // Nothing within the limit.
        assert_eq!(talk(b""), "");
        assert_eq!(talk(&vec![b'x'; MAX_LINE + 10_000]), "");
        assert!(talk(b"{\"protocol\":2,\"new\":[]}\n").contains("restart it"));
        assert!(rx.try_recv().is_err());
        // Fields of a later version are left alone.
        let mut stream = UnixStream::connect(socket_path(dir.path())).unwrap();
        stream
            .write_all(b"{\"protocol\":1,\"targets\":[],\"later\":1}\n")
            .unwrap();
        assert!(matches!(rx.recv(), Ok(Incoming::Request { .. })));
    }

    #[test]
    fn a_coris_is_started_when_none_runs() {
        let dir = tempfile::tempdir().unwrap();
        // Left by one that crashed.
        std::fs::create_dir(run_dir(dir.path())).unwrap();
        drop(UnixListener::bind(socket_path(dir.path())).unwrap());
        assert!(!running(dir.path()));
        let mut starts = 0;
        let sent = send(dir.path(), &request(false), SHORT, || {
            starts += 1;
            answering(dir.path(), vec![vec![accepted(None)]]);
            Ok(None)
        });
        assert_eq!((sent, starts), (Ok(None), 1));
        assert!(running(dir.path()));
    }

    #[test]
    fn a_start_that_fails_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |start: &mut dyn FnMut() -> Result<Option<Child>, String>| {
            send(dir.path(), &request(false), SHORT, start)
        };
        let did_not = Err("Coris did not start".to_owned());
        assert_eq!(ask(&mut || Ok(None)), did_not);
        assert_eq!(
            ask(&mut || Err("no desktop".into())),
            Err("no desktop".into())
        );
        // Not after the whole limit when the program ended with a failure.
        let began = Instant::now();
        let long = Limits {
            start: Duration::from_secs(20),
            ..SHORT
        };
        let sent = send(dir.path(), &request(false), long, || {
            Ok(Command::new("false").spawn().ok())
        });
        assert_eq!(sent, did_not);
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_data_folder_with_a_long_path_works_without_commands() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("d".repeat(120));
        let owner = own(&data);
        assert!(owner.listener.is_none());
        let error = send(&data, &request(false), SHORT, never_started).unwrap_err();
        assert!(error.starts_with("the data folder's path is too long: "));
    }

    #[test]
    fn the_app_starts_free_of_the_terminal() {
        let args = |c: &Command| -> Vec<String> {
            c.get_args().map(|a| a.to_string_lossy().into()).collect()
        };
        let exe = Path::new("/h/.local/coris.app/bin/coris");
        let (linux, opener) = app_command(exe, "--app", Os::Linux);
        assert!(!opener);
        assert_eq!(linux.get_program(), exe);
        assert_eq!(args(&linux), ["--app"]);
        for var in [EXE_VAR, WINDOW_VAR, AGENT_VAR] {
            assert!(linux.get_envs().any(|(k, v)| k == var && v.is_none()));
        }
        let exe = Path::new("/My Apps/Coris.app/Contents/MacOS/coris");
        let (mac, opener) = app_command(exe, "--app-for-command", Os::MacOs);
        assert!(opener);
        assert_eq!(mac.get_program(), "/usr/bin/open");
        assert_eq!(
            args(&mac),
            [
                "-n",
                "-a",
                "/My Apps/Coris.app",
                "--args",
                "--app-for-command"
            ]
        );
    }
}
