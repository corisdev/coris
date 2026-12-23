//! Lists an MCP server's tools by starting it once (`051` research R4):
//! `initialize`, `notifications/initialized`, then `tools/list` until no
//! cursor is left. Stdio speaks newline-delimited JSON-RPC with the child;
//! HTTP and SSE go through the `curl` CLI, its configuration on stdin so no
//! header shows in the process list. The caller runs it off the UI thread.

use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Resolved, Server, Transport, find_command, resolve_entry};
use crate::CommandLookup;

/// How long a probe may take in all (FR-006).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const LOG_LINES: usize = 500;
const PROTOCOL_VERSION: &str = "2025-06-18";

/// A tool a server answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub description: String,
}

/// What a probe found (data-model.md `Probe`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeState {
    Starting,
    /// `at`: Unix milliseconds.
    Running {
        tools: Vec<Tool>,
        at: u64,
    },
    NeedsSignIn,
    Failed {
        reason: String,
        at: u64,
    },
}

/// The state and the log: the server's error output and protocol errors,
/// resolved values masked, the last 500 lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub state: ProbeState,
    pub log: Vec<String>,
}

/// Starts `server` in `cwd` with the login environment `env`, lists its
/// tools and stops it, within `timeout`. Blocks.
pub fn probe(
    server: &Server,
    cwd: &Path,
    env: &[(OsString, OsString)],
    lookup: &CommandLookup,
    timeout: Duration,
) -> ProbeResult {
    let log = Log::default();
    let state = run(server, cwd, env, lookup, timeout, &log).unwrap_or_else(|reason| {
        log.push(&reason);
        ProbeState::Failed {
            reason,
            at: crate::now_millis(),
        }
    });
    ProbeResult {
        state,
        log: log.lines(),
    }
}

fn run(
    server: &Server,
    cwd: &Path,
    env: &[(OsString, OsString)],
    lookup: &CommandLookup,
    timeout: Duration,
    log: &Log,
) -> Result<ProbeState, String> {
    if let Some(problem) = &server.problem {
        return Err(problem.clone());
    }
    let entry = &server.entry;
    let resolved = resolve_entry(entry, env).map_err(|e| e.to_string())?;
    log.set_secrets(resolved.secrets.clone());
    let deadline = Instant::now() + timeout;
    let mut peer = match (&entry.command, &entry.url) {
        (Some(command), _) => {
            let path = find_command(command, cwd, lookup)
                .ok_or_else(|| format!("{command} was not found."))?;
            Peer::Stdio(Local::start(
                command,
                &path,
                &entry.args,
                cwd,
                env,
                &resolved,
                log,
            )?)
        }
        (None, Some(url)) => {
            let curl = lookup.find("curl").ok_or("curl was not found.")?;
            let http = Http {
                curl,
                cwd: cwd.to_path_buf(),
                env: env.to_vec(),
                headers: resolved.headers.clone(),
                session: None,
                log: log.clone(),
            };
            match entry.transport.unwrap_or_default() {
                Transport::Http => Peer::Http {
                    http,
                    url: url.clone(),
                },
                Transport::Sse => match Sse::open(http, url, deadline, timeout) {
                    Ok(sse) => Peer::Sse(sse),
                    Err(Failure::SignIn) => return Ok(ProbeState::NeedsSignIn),
                    Err(Failure::Reason(reason)) => return Err(reason),
                },
            }
        }
        (None, None) => return Err("Needs a command or a url.".into()),
    };
    let result = (|| {
        peer.request(
            1,
            "initialize",
            serde_json::json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "coris", "version": env!("CARGO_PKG_VERSION") },
            }),
            deadline,
            timeout,
        )?;
        peer.notify("notifications/initialized", deadline, timeout)?;
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for id in 2.. {
            let params = match &cursor {
                Some(c) => serde_json::json!({ "cursor": c }),
                None => serde_json::json!({}),
            };
            let page = peer.request(id, "tools/list", params, deadline, timeout)?;
            tools.extend(
                page["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| {
                        Some(Tool {
                            name: t["name"].as_str()?.to_owned(),
                            description: t["description"].as_str().unwrap_or_default().to_owned(),
                        })
                    }),
            );
            cursor = page["nextCursor"]
                .as_str()
                .filter(|c| !c.is_empty())
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    })();
    peer.stop();
    match result {
        Ok(tools) => Ok(ProbeState::Running {
            tools,
            at: crate::now_millis(),
        }),
        Err(Failure::SignIn) => Ok(ProbeState::NeedsSignIn),
        Err(Failure::Reason(reason)) => Err(reason),
    }
}

enum Failure {
    SignIn,
    Reason(String),
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Failure::Reason(reason)
    }
}

fn timed_out(timeout: Duration) -> Failure {
    Failure::Reason(format!("Did not answer in {} s.", timeout.as_secs().max(1)))
}

/// The log, masked, kept to its last lines; shared with reader threads.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<(Vec<String>, Vec<String>)>>);

impl Log {
    fn set_secrets(&self, secrets: Vec<String>) {
        self.0.lock().expect("probe log").1 = secrets;
    }

    fn push(&self, line: &str) {
        let mut log = self.0.lock().expect("probe log");
        let line = super::mask(line, &log.1);
        log.0.push(line);
        let over = log.0.len().saturating_sub(LOG_LINES);
        log.0.drain(..over);
    }

    fn last(&self) -> Option<String> {
        self.0.lock().expect("probe log").0.last().cloned()
    }

    fn lines(&self) -> Vec<String> {
        self.0.lock().expect("probe log").0.clone()
    }
}

enum Peer {
    Stdio(Local),
    Http { http: Http, url: String },
    Sse(Sse),
}

impl Peer {
    fn request(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
        deadline: Instant,
        timeout: Duration,
    ) -> Result<Value, Failure> {
        let message =
            serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match self {
            Peer::Stdio(s) => {
                s.send(&message)?;
                s.answer(id, deadline, timeout)?
            }
            Peer::Http { http, url } => {
                let reply = http.post(url, &message, deadline, timeout)?;
                answer_in(&reply.body, reply.event_stream, id).ok_or_else(|| {
                    Failure::Reason(format!("{method}: no answer in the response."))
                })?
            }
            Peer::Sse(s) => {
                let endpoint = s.endpoint.clone();
                s.http.post(&endpoint, &message, deadline, timeout)?;
                s.answer(id, deadline, timeout)?
            }
        };
        if let Some(error) = answer.get("error") {
            let text = error["message"].as_str().unwrap_or("error");
            return Err(Failure::Reason(format!("{method} failed: {text}")));
        }
        Ok(answer["result"].clone())
    }

    fn notify(
        &mut self,
        method: &str,
        deadline: Instant,
        timeout: Duration,
    ) -> Result<(), Failure> {
        let message = serde_json::json!({ "jsonrpc": "2.0", "method": method });
        match self {
            Peer::Stdio(s) => s.send(&message),
            Peer::Http { http, url } => http.post(url, &message, deadline, timeout).map(|_| ()),
            Peer::Sse(s) => {
                let endpoint = s.endpoint.clone();
                s.http
                    .post(&endpoint, &message, deadline, timeout)
                    .map(|_| ())
            }
        }
    }

    fn stop(self) {
        match self {
            Peer::Stdio(s) => {
                kill(s.child);
                // What it wrote before it was stopped still belongs in the log.
                let _ = s.stderr_done.recv_timeout(Duration::from_millis(500));
            }
            Peer::Http { .. } => {}
            Peer::Sse(s) => kill(s.stream),
        }
    }
}

/// Starts `program` in its own process group, so stopping it stops what it
/// started (`npx`, `uvx` run another process).
fn spawn(mut command: Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    command.spawn()
}

fn kill(mut child: Child) {
    #[cfg(unix)]
    {
        use nix::sys::signal::{Signal, killpg};
        use nix::unistd::Pid;
        let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A reader thread sending each line of `from`; the channel closes at its
/// end.
fn lines_of(from: impl std::io::Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// A stdio server.
struct Local {
    program: String,
    child: Child,
    stdin: std::process::ChildStdin,
    stdout: Receiver<String>,
    stderr_done: Receiver<()>,
    log: Log,
}

impl Local {
    fn start(
        program: &str,
        path: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(OsString, OsString)],
        resolved: &Resolved,
        log: &Log,
    ) -> Result<Self, String> {
        let mut command = Command::new(path);
        command
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .envs(resolved.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn(command).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} was not found."),
            _ => format!("Could not start {program}: {e}"),
        })?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = lines_of(child.stdout.take().expect("piped stdout"));
        let stderr = child.stderr.take().expect("piped stderr");
        let (done, stderr_done) = mpsc::channel();
        let stderr_log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                stderr_log.push(&line);
            }
            let _ = done.send(());
        });
        Ok(Local {
            program: program.to_owned(),
            child,
            stdin,
            stdout,
            stderr_done,
            log: log.clone(),
        })
    }

    fn send(&mut self, message: &Value) -> Result<(), Failure> {
        writeln!(self.stdin, "{message}")
            .and_then(|()| self.stdin.flush())
            .map_err(|_| self.exited())
    }

    fn answer(&mut self, id: u64, deadline: Instant, timeout: Duration) -> Result<Value, Failure> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.stdout.recv_timeout(left) {
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        let line = self.log.masked(&line);
                        return Err(Failure::Reason(format!("Not an MCP server: {line}")));
                    };
                    if message.get("id").and_then(Value::as_u64) == Some(id)
                        && message.get("method").is_none()
                    {
                        return Ok(message);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err(timed_out(timeout)),
                Err(RecvTimeoutError::Disconnected) => return Err(self.exited()),
            }
        }
    }

    /// How it ended: its exit code and the last line it wrote on stderr.
    fn exited(&mut self) -> Failure {
        let until = Instant::now() + Duration::from_secs(1);
        let mut status = None;
        while Instant::now() < until {
            if let Ok(Some(s)) = self.child.try_wait() {
                status = Some(s);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.stderr_done.recv_timeout(Duration::from_millis(500));
        let last = self.log.last();
        let code = status.and_then(|s| s.code());
        Failure::Reason(match (code, last) {
            (Some(code), Some(line)) => format!("Exited with code {code}: {line}"),
            (Some(code), None) => format!("Exited with code {code}."),
            (None, _) => format!("{} stopped.", self.program),
        })
    }
}

impl Log {
    fn masked(&self, line: &str) -> String {
        super::mask(line, &self.0.lock().expect("probe log").1)
    }
}

/// `curl` calls for an HTTP or SSE server.
struct Http {
    curl: PathBuf,
    cwd: PathBuf,
    env: Vec<(OsString, OsString)>,
    headers: Vec<(String, String)>,
    /// `Mcp-Session-Id` the server gave.
    session: Option<String>,
    log: Log,
}

struct Reply {
    body: String,
    event_stream: bool,
}

impl Http {
    /// curl's configuration: everything, headers included, goes on stdin.
    fn config(&self, url: &str, body: Option<&str>, accept: &str, max: Duration) -> String {
        let mut lines = vec![
            format!("url = {}", quote(url)),
            "silent".into(),
            "show-error".into(),
            "include".into(),
            format!("max-time = {}", max.as_secs().max(1)),
            format!("header = {}", quote(&format!("Accept: {accept}"))),
        ];
        if let Some(body) = body {
            lines.push(format!(
                "header = {}",
                quote("Content-Type: application/json")
            ));
            lines.push(format!("data-binary = {}", quote(body)));
        } else {
            lines.push("no-buffer".into());
        }
        if let Some(id) = &self.session {
            lines.push(format!(
                "header = {}",
                quote(&format!("Mcp-Session-Id: {id}"))
            ));
        }
        for (name, value) in &self.headers {
            lines.push(format!("header = {}", quote(&format!("{name}: {value}"))));
        }
        lines.join("\n") + "\n"
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.curl);
        command
            .args(["-K", "-"])
            .current_dir(&self.cwd)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn post(
        &mut self,
        url: &str,
        message: &Value,
        deadline: Instant,
        timeout: Duration,
    ) -> Result<Reply, Failure> {
        let left = deadline.saturating_duration_since(Instant::now());
        let config = self.config(
            url,
            Some(&message.to_string()),
            "application/json, text/event-stream",
            left,
        );
        let mut child = spawn(self.command())
            .map_err(|e| Failure::Reason(format!("Could not run curl: {e}")))?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let _ = stdin.write_all(config.as_bytes());
        drop(stdin);
        let mut stdout = child.stdout.take().expect("piped stdout");
        let stderr = lines_of(child.stderr.take().expect("piped stderr"));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut out = String::new();
            let _ = stdout.read_to_string(&mut out);
            let _ = tx.send(out);
        });
        let out = rx.recv_timeout(left);
        let status = child.wait();
        for line in stderr.try_iter() {
            self.log.push(&line);
        }
        let Ok(out) = out else {
            kill(child);
            return Err(timed_out(timeout));
        };
        if !status.is_ok_and(|s| s.success()) && out.is_empty() {
            return Err(Failure::Reason(
                self.log.last().unwrap_or_else(|| "curl failed.".into()),
            ));
        }
        let (code, headers, body) = split_response(&out);
        let header = |name: &str| {
            headers
                .iter()
                .find_map(|(k, v)| k.eq_ignore_ascii_case(name).then(|| v.clone()))
        };
        if code == 401 || (code == 403 && header("WWW-Authenticate").is_some()) {
            return Err(Failure::SignIn);
        }
        if !(200..300).contains(&code) {
            self.log.push(&format!("HTTP {code}: {}", body.trim()));
            return Err(Failure::Reason(format!("HTTP {code}.")));
        }
        if let Some(id) = header("Mcp-Session-Id") {
            self.session = Some(id);
        }
        let event_stream = header("Content-Type").is_some_and(|t| t.contains("text/event-stream"));
        Ok(Reply {
            body: body.to_owned(),
            event_stream,
        })
    }
}

/// A server on the older SSE transport: a stream that names where to post,
/// then carries the answers.
struct Sse {
    http: Http,
    endpoint: String,
    stream: Child,
    events: Receiver<String>,
}

impl Sse {
    fn open(http: Http, url: &str, deadline: Instant, timeout: Duration) -> Result<Sse, Failure> {
        let left = deadline.saturating_duration_since(Instant::now());
        let config = http.config(url, None, "text/event-stream", left);
        let mut stream = spawn(http.command())
            .map_err(|e| Failure::Reason(format!("Could not run curl: {e}")))?;
        let mut stdin = stream.stdin.take().expect("piped stdin");
        let _ = stdin.write_all(config.as_bytes());
        drop(stdin);
        let events = lines_of(stream.stdout.take().expect("piped stdout"));
        let stderr = lines_of(stream.stderr.take().expect("piped stderr"));
        let mut sse = Sse {
            endpoint: String::new(),
            http,
            stream,
            events,
        };
        // The status line and headers, then the `endpoint` event.
        let mut code = None;
        let result = (|| loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = match sse.events.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => return Err(timed_out(timeout)),
                Err(RecvTimeoutError::Disconnected) => {
                    for line in stderr.try_iter() {
                        sse.http.log.push(&line);
                    }
                    return Err(Failure::Reason(
                        sse.http
                            .log
                            .last()
                            .unwrap_or_else(|| "The stream closed.".into()),
                    ));
                }
            };
            let line = line.trim_end_matches('\r');
            if code.is_none() && line.starts_with("HTTP/") {
                let status = line.split_whitespace().nth(1).and_then(|c| c.parse().ok());
                if status == Some(100) {
                    continue;
                }
                code = status;
                match code {
                    Some(401 | 403) => return Err(Failure::SignIn),
                    Some(c) if !(200..300).contains(&c) => {
                        return Err(Failure::Reason(format!("HTTP {c}.")));
                    }
                    _ => {}
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                return Ok(join_url(url, data.trim()));
            }
        })();
        match result {
            Ok(endpoint) => {
                sse.endpoint = endpoint;
                Ok(sse)
            }
            Err(e) => {
                kill(sse.stream);
                Err(e)
            }
        }
    }

    fn answer(&mut self, id: u64, deadline: Instant, timeout: Duration) -> Result<Value, Failure> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(line) => {
                    let Some(data) = line.trim_end_matches('\r').strip_prefix("data:") else {
                        continue;
                    };
                    if let Ok(message) = serde_json::from_str::<Value>(data.trim())
                        && message.get("id").and_then(Value::as_u64) == Some(id)
                    {
                        return Ok(message);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err(timed_out(timeout)),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Failure::Reason("The stream closed.".into()));
                }
            }
        }
    }
}

/// curl's double-quoted string, with `\\`, `\"`, `\n`, `\r`, `\t`.
fn quote(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The final status code, its headers and the body of curl's `--include`
/// output; `100 Continue` blocks are skipped.
fn split_response(out: &str) -> (u16, Vec<(String, String)>, &str) {
    let mut rest = out;
    loop {
        let (head, body) = match (rest.find("\r\n\r\n"), rest.find("\n\n")) {
            (Some(a), Some(b)) if b < a => (&rest[..b], &rest[b + 2..]),
            (Some(a), _) => (&rest[..a], &rest[a + 4..]),
            (None, Some(b)) => (&rest[..b], &rest[b + 2..]),
            (None, None) => (rest, ""),
        };
        let mut lines = head.lines();
        let code = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        if code == 100 && body.starts_with("HTTP/") {
            rest = body;
            continue;
        }
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .collect();
        return (code, headers, body);
    }
}

/// The JSON-RPC answer with `id` in a body: plain JSON, or the `data:`
/// lines of an event stream.
fn answer_in(body: &str, event_stream: bool, id: u64) -> Option<Value> {
    let matches = |v: &Value| v.get("id").and_then(Value::as_u64) == Some(id);
    if !event_stream {
        return serde_json::from_str::<Value>(body.trim())
            .ok()
            .filter(matches);
    }
    body.lines()
        .filter_map(|l| l.trim_end_matches('\r').strip_prefix("data:"))
        .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
        .find(matches)
}

/// The `endpoint` an SSE stream names, against the stream's URL.
fn join_url(base: &str, endpoint: &str) -> String {
    if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        return endpoint.to_owned();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    let host = rest.split('/').next().unwrap_or(rest);
    if endpoint.starts_with('/') {
        return format!("{scheme}://{host}{endpoint}");
    }
    let dir = base.rsplit_once('/').map_or(base, |(d, _)| d);
    format!("{dir}/{endpoint}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_escapes_what_curl_reads() {
        assert_eq!(quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(quote("x\ny"), r#""x\ny""#);
    }

    #[test]
    fn split_response_skips_continue_and_reads_headers() {
        let out =
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nMcp-Session-Id: s1\r\n\r\n{\"a\":1}";
        let (code, headers, body) = split_response(out);
        assert_eq!(code, 200);
        assert_eq!(headers, [("Mcp-Session-Id".into(), "s1".into())]);
        assert_eq!(body, "{\"a\":1}");
    }

    #[test]
    fn answer_in_reads_json_and_event_streams() {
        let json = r#"{"jsonrpc":"2.0","id":2,"result":{}}"#;
        assert!(answer_in(json, false, 2).is_some());
        assert!(answer_in(json, false, 3).is_none());
        let stream = format!(
            "event: message\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"x\"}}\n\ndata: {json}\n\n"
        );
        assert!(answer_in(&stream, true, 2).is_some());
    }

    /// A `curl` that answers from its configuration on stdin: Streamable
    /// HTTP at `/mcp`, the SSE stream at `/sse` and its posts at
    /// `/messages`, or 401 with `FAKE_MODE=auth`. It keeps its arguments
    /// and configurations in `FAKE_DIR`.
    #[cfg(unix)]
    const FAKE_CURL: &str = r#"#!/bin/sh
cfg=$(cat)
echo "$@" >> "$FAKE_DIR/argv"
printf '%s\n' "$cfg" >> "$FAKE_DIR/configs"
id=$(printf '%s' "$cfg" | sed -n 's/.*\\"id\\":\([0-9]*\).*/\1/p' | head -n 1)
if [ "$FAKE_MODE" = auth ]; then
  printf 'HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer\r\n\r\n'
  exit 0
fi
case "$cfg" in
  *notifications/initialized*) result='' ;;
  *tools/list*) result='{"tools":[{"name":"search","description":"Search"}]}' ;;
  *initialize*) result='{}' ;;
  *) result='' ;;
esac
case "$cfg" in
  *'/sse"'*)
    printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
    printf 'event: endpoint\ndata: /messages?s=1\n\n'
    i=0
    while [ $i -lt 200 ]; do
      for f in "$FAKE_DIR"/out-*; do
        [ -f "$f" ] && cat "$f" && rm "$f"
      done
      sleep 0.05
      i=$((i+1))
    done
    exit 0 ;;
  *'/messages'*)
    if [ -n "$id" ]; then
      printf 'event: message\ndata: {"jsonrpc":"2.0","id":%s,"result":%s}\n\n' "$id" "$result" > "$FAKE_DIR/tmp-$id"
      mv "$FAKE_DIR/tmp-$id" "$FAKE_DIR/out-$id"
    fi
    printf 'HTTP/1.1 202 Accepted\r\n\r\n'
    exit 0 ;;
esac
if [ -z "$id" ]; then
  printf 'HTTP/1.1 202 Accepted\r\n\r\n'
elif [ "$result" = '{}' ]; then
  printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: s1\r\n\r\n{"jsonrpc":"2.0","id":%s,"result":{}}' "$id"
else
  case "$cfg" in
    *'Mcp-Session-Id: s1'*) ;;
    *) printf 'HTTP/1.1 400 Bad Request\r\n\r\nno session'; exit 0 ;;
  esac
  printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: message\ndata: {"jsonrpc":"2.0","id":%s,"result":%s}\n\n' "$id" "$result"
fi
"#;

    #[cfg(unix)]
    fn http_probe(
        url: &str,
        transport: &str,
        mode: &str,
    ) -> (ProbeResult, std::path::PathBuf, tempfile::TempDir) {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let curl = bin.join("curl");
        std::fs::write(&curl, FAKE_CURL).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        let list = serde_json::json!([{
            "name": "remote", "url": url, "transport": transport,
            "headers": { "Authorization": "Bearer ${env:TOKEN}" }
        }]);
        let server = super::super::merge(&[super::super::Layer {
            level: super::super::Level::User,
            file: None,
            servers: Some(&list),
        }])
        .remove(0);
        let env: Vec<(OsString, OsString)> = vec![
            (
                "PATH".into(),
                format!("{}:/usr/bin:/bin", bin.display()).into(),
            ),
            ("TOKEN".into(), "tok-abcdef".into()),
            ("FAKE_DIR".into(), dir.path().into()),
            ("FAKE_MODE".into(), mode.into()),
        ];
        let lookup = CommandLookup::new(&env, dir.path().join("agents"));
        let result = probe(&server, dir.path(), &env, &lookup, Duration::from_secs(10));
        (result, dir.path().to_path_buf(), dir)
    }

    /// T010: Streamable HTTP through `curl`, the session id carried, the
    /// headers on stdin only.
    #[cfg(unix)]
    #[test]
    fn http_servers_are_listed_through_curl() {
        let (result, dir, _keep) = http_probe("http://h/mcp", "http", "");
        let ProbeState::Running { tools, .. } = &result.state else {
            panic!("{result:?}");
        };
        assert_eq!(tools[0].name, "search");
        let argv = std::fs::read_to_string(dir.join("argv")).unwrap();
        assert!(!argv.contains("tok-abcdef") && argv.lines().all(|l| l == "-K -"));
        let configs = std::fs::read_to_string(dir.join("configs")).unwrap();
        assert!(configs.contains("Authorization: Bearer tok-abcdef"));
        assert!(!result.log.iter().any(|l| l.contains("tok-abcdef")));
    }

    #[cfg(unix)]
    #[test]
    fn a_401_needs_sign_in() {
        let (result, _, _keep) = http_probe("http://h/mcp", "http", "auth");
        assert_eq!(result.state, ProbeState::NeedsSignIn);
        let (result, _, _keep) = http_probe("http://h/sse", "sse", "auth");
        assert_eq!(result.state, ProbeState::NeedsSignIn);
    }

    /// T010: the older SSE transport: the stream names where to post and
    /// carries the answers.
    #[cfg(unix)]
    #[test]
    fn sse_servers_are_listed_through_curl() {
        let (result, _, _keep) = http_probe("http://h/sse", "sse", "");
        let ProbeState::Running { tools, .. } = &result.state else {
            panic!("{result:?}");
        };
        assert_eq!(tools[0].name, "search");
    }

    #[test]
    fn join_url_resolves_the_endpoint() {
        assert_eq!(
            join_url("http://h:1/sse", "/messages?s=1"),
            "http://h:1/messages?s=1"
        );
        assert_eq!(
            join_url("http://h/a/sse", "messages"),
            "http://h/a/messages"
        );
        assert_eq!(join_url("http://h/sse", "https://o/m"), "https://o/m");
    }
}
