//! The adapter's operating-system process: spawn, pipes, stderr and the stop
//! sequence (research R1, R9), and the redacted traffic log (R16).
//!
//! The pipes are bridged to line channels with three plain threads, so no
//! async runtime is needed: a stdin writer, a stdout line reader and a stderr
//! line reader.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::path::PathBuf;
use std::process::{Child, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::channel::mpsc;

use crate::{AgentDefinition, ResolvedCommand};

/// What starts an agent's process.
#[derive(Debug, Clone)]
pub struct Spawn {
    pub agent: AgentDefinition,
    pub command: ResolvedCommand,
    /// The login environment (R13); `NO_BROWSER`, the Claude override and
    /// then the entry's `env` are laid over it.
    pub env: Vec<(OsString, OsString)>,
    /// The first session's directory.
    pub cwd: PathBuf,
    /// Declare that suggested next messages are taken (`059` R2).
    pub suggestions: bool,
}

impl Spawn {
    /// The environment the process gets, in R13's order.
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        let mut env = self.env.clone();
        let mut set = |key: &str, value: &str| {
            env.retain(|(k, _)| k != key);
            env.push((key.into(), value.into()));
        };
        set("NO_BROWSER", "1");
        if self.agent.id == "claude-code" {
            // Use the `claude` CLI's login, not a key that happens to be set.
            set("ANTHROPIC_API_KEY", "");
        }
        for (key, value) in &self.agent.env {
            set(key, value);
        }
        env
    }
}

const TRAFFIC_LINES: usize = 2_000;
const STDERR_LINES: usize = 200;

/// The last lines in and out of one process, plus its stderr, redacted;
/// kept in memory only (R16).
#[derive(Debug, Clone, Default)]
pub struct TrafficLog {
    lines: Arc<Mutex<VecDeque<String>>>,
    secrets: Arc<Vec<String>>,
}

impl TrafficLog {
    /// A log that also redacts these values (the entry's `env`).
    pub fn new(secrets: Vec<String>) -> Self {
        TrafficLog {
            lines: Arc::default(),
            secrets: Arc::new(secrets),
        }
    }

    pub fn push(&self, direction: &str, line: &str) {
        let line = format!("{direction} {}", redact(line, &self.secrets));
        let mut lines = self.lines.lock().expect("traffic log lock");
        if lines.len() == TRAFFIC_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .expect("traffic log lock")
            .iter()
            .cloned()
            .collect()
    }
}

const REDACTED: &str = "‹redacted›";

/// `line` with the given values and anything that looks like a token
/// replaced: `sk-…`, `Bearer …`, and long hex or base64 runs.
pub fn redact(line: &str, secrets: &[String]) -> String {
    let mut out = line.to_owned();
    for secret in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(secret.as_str(), REDACTED);
    }
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("Bearer ") {
            let end = after
                .find(|c: char| c.is_whitespace() || c == '"')
                .unwrap_or(after.len());
            result.push_str("Bearer ");
            result.push_str(REDACTED);
            rest = &after[end..];
            continue;
        }
        let token_end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/')))
            .unwrap_or(rest.len());
        if token_end == 0 {
            let c = rest.chars().next().expect("rest is not empty");
            result.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let token = &rest[..token_end];
        if looks_secret(token) {
            result.push_str(REDACTED);
        } else {
            result.push_str(token);
        }
        rest = &rest[token_end..];
    }
    result
}

fn looks_secret(token: &str) -> bool {
    if token.starts_with("sk-") && token.len() > 8 {
        return true;
    }
    let hex = token.len() >= 32 && token.chars().all(|c| c.is_ascii_hexdigit());
    let base64 = token.len() >= 40
        && token.chars().any(|c| c.is_ascii_digit())
        && token.chars().any(|c| c.is_ascii_uppercase())
        && token.chars().any(|c| c.is_ascii_lowercase());
    hex || base64
}

/// The line of stderr that names an error or a failed login, else the last
/// 20 lines (Athas `relevant_stderr`).
pub(crate) fn stderr_hint(lines: &[String]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let named = lines.iter().rev().find(|l| {
        let l = l.to_lowercase();
        l.contains("error") || l.contains("login") || l.contains("auth") || l.contains("not found")
    });
    Some(match named {
        Some(line) => line.clone(),
        None => lines[lines.len().saturating_sub(20)..].join("\n"),
    })
}

/// The two line channels a connection reads and writes.
pub(crate) struct Pipes {
    pub outgoing: mpsc::UnboundedSender<String>,
    pub incoming: mpsc::UnboundedReceiver<std::io::Result<String>>,
}

/// A running adapter process.
pub(crate) struct AgentChild {
    child: Child,
    stderr: Arc<Mutex<VecDeque<String>>>,
    /// Ends when stderr closes, after its last line is kept.
    stderr_reader: JoinHandle<()>,
}

impl AgentChild {
    pub fn stderr_lines(&self) -> Vec<String> {
        self.stderr
            .lock()
            .expect("stderr lock")
            .iter()
            .cloned()
            .collect()
    }

    pub fn stderr_hint(&self) -> Option<String> {
        stderr_hint(&self.stderr_lines())
    }

    /// Waits up to `limit` for stderr to close, so the lines a process wrote
    /// just before it exited are kept. A child of the process that still
    /// holds stderr open only costs the wait.
    pub fn wait_for_stderr(&self, limit: Duration) {
        let start = Instant::now();
        while !self.stderr_reader.is_finished() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Waits up to `limit` for the process to exit.
    pub fn wait_for(&mut self, limit: Duration) -> Option<ExitStatus> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.try_wait() {
                return Some(status);
            }
            if start.elapsed() >= limit {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The stop sequence (Athas process.rs:121-149): stdin is already closed
    /// by the caller dropping its sender; SIGTERM to the process group, 2 s,
    /// then SIGKILL. Elsewhere, `kill()`.
    pub fn stop(mut self) {
        if self.try_wait().is_some() {
            return;
        }
        #[cfg(unix)]
        {
            use nix::sys::signal::{Signal, killpg};
            use nix::unistd::Pid;
            let group = Pid::from_raw(self.child.id() as i32);
            let _ = killpg(group, Signal::SIGTERM);
            if self.wait_for(Duration::from_secs(2)).is_none() {
                let _ = killpg(group, Signal::SIGKILL);
                let _ = self.child.wait();
            } else {
                // The leader is gone; children it left in the group go too.
                let _ = killpg(group, Signal::SIGKILL);
            }
        }
        #[cfg(not(unix))]
        {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// Spawns the adapter in its own process group, with the pipes bridged to
/// line channels and every line copied to `traffic`.
pub(crate) fn spawn(spawn: &Spawn, traffic: &TrafficLog) -> std::io::Result<(AgentChild, Pipes)> {
    let mut command = std::process::Command::new(&spawn.command.program);
    command
        .args(&spawn.command.args)
        .current_dir(&spawn.cwd)
        .env_clear()
        .envs(spawn.environment())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let name = &spawn.agent.id;

    let (outgoing, to_stdin) = mpsc::unbounded::<String>();
    let log = traffic.clone();
    thread(format!("coris-acp-{name}-in"), move || {
        let mut stdin = stdin;
        for line in futures::executor::block_on_stream(to_stdin) {
            log.push("→", &line);
            if stdin
                .write_all(line.as_bytes())
                .and_then(|()| stdin.write_all(b"\n"))
                .and_then(|()| stdin.flush())
                .is_err()
            {
                break;
            }
        }
        // Dropping stdin closes it: the first step of the stop sequence.
    });

    let (from_stdout, incoming) = mpsc::unbounded();
    let log = traffic.clone();
    thread(format!("coris-acp-{name}-out"), move || {
        read_lines(stdout, |line| {
            log.push("←", &line);
            from_stdout.unbounded_send(Ok(line)).is_ok()
        });
    });

    let ring = Arc::new(Mutex::new(VecDeque::new()));
    let (lines, log) = (ring.clone(), traffic.clone());
    let stderr_reader = thread(format!("coris-acp-{name}-err"), move || {
        read_lines(stderr, |line| {
            log.push("!", &line);
            let mut lines = lines.lock().expect("stderr lock");
            if lines.len() == STDERR_LINES {
                lines.pop_front();
            }
            lines.push_back(line);
            true
        });
    });

    Ok((
        AgentChild {
            child,
            stderr: ring,
            stderr_reader,
        },
        Pipes { outgoing, incoming },
    ))
}

fn thread(name: String, f: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name(name)
        .spawn(f)
        .expect("spawn a pipe thread")
}

/// Reads `reader` line by line, decoding invalid UTF-8 lossily, until EOF or
/// until `each` returns false.
fn read_lines(reader: impl Read, mut each: impl FnMut(String) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        while matches!(buf.last(), Some(b'\n' | b'\r')) {
            buf.pop();
        }
        if !each(String::from_utf8_lossy(&buf).into_owned()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redaction_hides_secrets_and_tokens() {
        let secrets = vec!["hunter2-secret".to_owned()];
        let line = r#"{"key":"hunter2-secret","auth":"Bearer abc.def","k":"sk-ant-12345678","h":"0123456789abcdef0123456789abcdef"}"#;
        let out = redact(line, &secrets);
        assert!(!out.contains("hunter2"));
        assert!(!out.contains("abc.def"));
        assert!(!out.contains("sk-ant"));
        assert!(!out.contains("0123456789abcdef0123"));
        assert!(out.contains("\"key\""));
    }

    #[test]
    fn redaction_keeps_ordinary_text() {
        let line = r#"{"jsonrpc":"2.0","method":"session/update","path":"/Users/me/src/main.rs"}"#;
        assert_eq!(redact(line, &[]), line);
        assert_eq!(redact("héllo wörld", &[]), "héllo wörld");
    }

    #[test]
    fn redaction_hides_long_base64() {
        let token = "QWxhZGRpbjpvcGVuIHNlc2FtZQ9aZXJvU2VjcmV0VG9rZW5Gb3JUZXN0cw==";
        assert!(redact(&format!("t={token}"), &[]).starts_with("t=‹redacted›"));
    }

    #[test]
    fn the_log_keeps_the_last_lines() {
        let log = TrafficLog::new(vec![]);
        for i in 0..TRAFFIC_LINES + 5 {
            log.push("→", &i.to_string());
        }
        let lines = log.lines();
        assert_eq!(lines.len(), TRAFFIC_LINES);
        assert_eq!(lines[0], "→ 5");
    }

    #[test]
    fn the_stderr_hint_prefers_an_error_line() {
        let lines: Vec<String> = ["starting", "Error: not logged in", "bye"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(stderr_hint(&lines).unwrap(), "Error: not logged in");
        let plain: Vec<String> = (0..30).map(|i| i.to_string()).collect();
        assert_eq!(stderr_hint(&plain).unwrap().lines().count(), 20);
        assert_eq!(stderr_hint(&[]), None);
    }

    #[test]
    fn the_environment_is_layered() {
        let spawn = Spawn {
            agent: AgentDefinition {
                id: "claude-code".into(),
                name: "Claude Code".into(),
                acp: None,
                cli: None,
                env: [("NO_BROWSER".to_owned(), "0".to_owned())].into(),
                install: None,
            },
            command: ResolvedCommand {
                program: "x".into(),
                args: vec![],
                via: crate::Via::Path,
            },
            env: vec![
                ("PATH".into(), "/bin".into()),
                ("ANTHROPIC_API_KEY".into(), "sk-from-env".into()),
            ],
            cwd: PathBuf::from("/"),
            suggestions: true,
        };
        let env = spawn.environment();
        let get = |k: &str| env.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        assert_eq!(get("PATH").unwrap(), "/bin");
        assert_eq!(get("ANTHROPIC_API_KEY").unwrap(), "");
        // The entry's env wins.
        assert_eq!(get("NO_BROWSER").unwrap(), "0");
    }
}
