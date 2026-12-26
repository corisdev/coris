//! The adapter's operating-system process: spawn, pipes, stderr and the stop
//! sequence (research R1, R9), and the redacted traffic log (R16).
//!
//! The pipes are bridged to line channels with three plain threads, so no
//! async runtime is needed: a stdin writer, a stdout line reader and a stderr
//! line reader.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::path::PathBuf;
use std::process::{Child, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use serde_json::Value;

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
    /// Whether the settings of each folder count (`015` FR-017, `091` R8).
    /// Codex learns it when it starts, the others with each session.
    pub trust: BTreeMap<PathBuf, bool>,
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
            // `/code-review` then hands its findings over as data, not as
            // text (`087` R1).
            set("CLAUDE_CODE_REPORT_FINDINGS", "1");
        }
        for (key, value) in &self.agent.env {
            set(key, value);
        }
        if self.agent.id == "codex" && !self.trust.is_empty() {
            let own = env.iter().find(|(k, _)| k == CODEX_CONFIG);
            let own = own.map(|(_, v)| v.to_string_lossy().into_owned());
            if let Some(config) = codex_config(own.as_deref(), &self.trust) {
                env.retain(|(k, _)| k != CODEX_CONFIG);
                env.push((CODEX_CONFIG.into(), config.into()));
            }
        }
        env
    }
}

const CODEX_CONFIG: &str = "CODEX_CONFIG";

/// `CODEX_CONFIG` with a word on each of `folders`. Codex's adapter trusts every folder Codex has no word on, and Codex then starts
/// the MCP servers of its `.codex/config.toml`; this wins over a word in the
/// user's own Codex settings too. `None` when `own` does not read: the
/// adapter then refuses to start and says so.
fn codex_config(own: Option<&str>, folders: &BTreeMap<PathBuf, bool>) -> Option<String> {
    let mut config: Value = match own {
        Some(own) if !own.is_empty() => serde_json::from_str(own).ok()?,
        _ => serde_json::json!({}),
    };
    let projects = config
        .as_object_mut()?
        .entry("projects")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()?;
    for (folder, trusted) in folders {
        let level = if *trusted { "trusted" } else { "untrusted" };
        projects.insert(
            folder.to_string_lossy().into_owned(),
            serde_json::json!({ "trust_level": level }),
        );
    }
    Some(config.to_string())
}

const TRAFFIC_LINES: usize = 2_000;
const STDERR_LINES: usize = 200;

/// The last lines in and out of one process, plus its stderr, redacted;
/// kept in memory only (R16).
#[derive(Debug, Clone, Default)]
pub struct TrafficLog {
    lines: Arc<Mutex<VecDeque<String>>>,
    secrets: Arc<Vec<String>>,
    /// Tool calls and terminals that are background tasks (`073` FR-010),
    /// and the calls of Coris's own tools (`089` FR-016).
    tasks: Arc<Mutex<HashSet<String>>>,
    /// The requests to Coris's own server not answered yet.
    own: Arc<Mutex<HashSet<String>>>,
    /// The prompts of parts of a split (`090` FR-018).
    prompts: Arc<Mutex<HashSet<String>>>,
}

impl TrafficLog {
    /// A log that also redacts these values (the entry's `env`).
    pub fn new(secrets: Vec<String>) -> Self {
        TrafficLog {
            lines: Arc::default(),
            secrets: Arc::new(secrets),
            tasks: Arc::default(),
            own: Arc::default(),
            prompts: Arc::default(),
        }
    }

    /// Logs this text by its length wherever it stands by itself.
    pub fn hide_prompt(&self, text: &str) {
        let mut prompts = self.prompts.lock().expect("traffic log lock");
        prompts.insert(text.to_owned());
    }

    pub fn push(&self, direction: &str, line: &str) {
        let mut tasks = self.tasks.lock().expect("traffic log lock");
        let new = new_tasks(line, &tasks);
        tasks.extend(new.iter().cloned());
        let line = without_tasks(line, &tasks);
        let line = without_account(line);
        let line = {
            let mut own = self.own.lock().expect("traffic log lock");
            without_sessions(direction, line, &mut own)
        };
        let line = without_prompts(line, &self.prompts.lock().expect("traffic log lock"));
        let line = format!("{direction} {}", redact(&line, &self.secrets));
        let mut lines = self.lines.lock().expect("traffic log lock");
        // A task is listed only after its call was logged.
        for old in lines.iter_mut().filter(|_| !new.is_empty()) {
            if let Some((direction, line)) = old.split_once(' ')
                && let Cow::Owned(line) = without_tasks(line, &tasks)
            {
                *old = format!("{direction} {line}");
            }
        }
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

/// The background tasks this line of the agent is the first to name.
fn new_tasks(line: &str, known: &HashSet<String>) -> Vec<String> {
    let listed = ["\"background\"", "run_in_background", MCP_MESSAGE, OWN_TOOL]
        .iter()
        .any(|word| line.contains(word));
    let Some(json) = listed.then(|| serde_json::from_str(line).ok()).flatten() else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    find_tasks(&json, &mut ids);
    ids.retain(|id| !known.contains(id));
    ids
}

fn find_tasks(json: &Value, ids: &mut Vec<String>) {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    match json {
        Value::Array(list) => list.iter().for_each(|v| find_tasks(v, ids)),
        Value::Object(map) => {
            for item in map
                .get("background")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                ids.extend(item.get("terminalId").and_then(text));
                ids.extend(item.get("toolCallId").and_then(text));
            }
            // A call of one of Coris's own tools: its request, and the
            // agent's reports of it.
            let own = ["name", "title"]
                .iter()
                .any(|key| json[*key].as_str().is_some_and(|t| t.contains(OWN_TOOL)));
            if own {
                ids.extend(map.get("toolCallId").and_then(text));
            }
            if json["method"] == MCP_MESSAGE {
                ids.extend(json["params"].get("toolCallId").and_then(text));
            }
            // Version 1 has no list.
            if json["rawInput"]["run_in_background"] == true {
                ids.extend(map.get("toolCallId").and_then(text));
            }
            map.values().for_each(|v| find_tasks(v, ids));
        }
        _ => {}
    }
}

/// `line` with the output of every terminal, and what a task's call says,
/// replaced by their length.
fn without_tasks<'a>(line: &'a str, tasks: &HashSet<String>) -> Cow<'a, str> {
    let concerned = line.contains("\"terminal_") || tasks.iter().any(|id| line.contains(id));
    let json = concerned.then(|| serde_json::from_str::<Value>(line).ok());
    let Some(mut json) = json.flatten() else {
        return Cow::Borrowed(line);
    };
    hide_tasks(&mut json, tasks);
    Cow::Owned(json.to_string())
}

fn hide_tasks(json: &mut Value, tasks: &HashSet<String>) {
    let is_task = |v: &Value| {
        let id = ["toolCallId", "terminalId"].map(|key| v.get(key).and_then(Value::as_str));
        id.iter().flatten().any(|id| tasks.contains(*id))
    };
    match json {
        Value::Array(list) => list.iter_mut().for_each(|v| hide_tasks(v, tasks)),
        Value::Object(_) => {
            let hidden: &[&str] = if is_task(json) {
                &[
                    "title",
                    "command",
                    "rawInput",
                    "rawOutput",
                    "content",
                    "output",
                    "data",
                    "_meta",
                ]
            } else if json.get("terminalId").is_some() {
                &["output", "data"]
            } else if json
                .get("subject")
                .is_some_and(|s| is_task(s) || s.get("toolCall").is_some_and(is_task))
            {
                &["title"]
            } else {
                &[]
            };
            let map = json.as_object_mut().expect("an object");
            for (key, value) in map {
                let version_1 = key == "terminal_output" || key == "terminal_output_delta";
                if version_1 || hidden.contains(&key.as_str()) {
                    hide(value);
                } else {
                    hide_tasks(value, tasks);
                }
            }
        }
        _ => {}
    }
}

/// `line` with who is logged in replaced by its length (`085` FR-010).
fn without_account(line: Cow<'_, str>) -> Cow<'_, str> {
    let concerned = ACCOUNT_KEYS
        .iter()
        .any(|key| line.contains(&format!("\"{key}\"")));
    let json = concerned.then(|| serde_json::from_str::<Value>(&line).ok());
    let Some(mut json) = json.flatten() else {
        return line;
    };
    hide_account(&mut json);
    Cow::Owned(json.to_string())
}

/// The accounts of `auth/status` and its update, and the adapters' own
/// older update.
const ACCOUNT_KEYS: [&str; 2] = ["accounts", "authStatus"];

fn hide_account(json: &mut Value) {
    match json {
        Value::Array(list) => list.iter_mut().for_each(hide_account),
        Value::Object(map) => {
            for (key, value) in map {
                if ACCOUNT_KEYS.contains(&key.as_str()) {
                    hide(value);
                } else {
                    hide_account(value);
                }
            }
        }
        _ => {}
    }
}

const MCP_MESSAGE: &str = "mcp/message";
/// How agents name a tool of Coris's own server.
const OWN_TOOL: &str = "mcp__coris__";

/// `line` without what goes between sessions (`089` FR-016): the id of
/// Coris's own server, what is asked of it and answered, and the messages
/// of a session, each replaced by its length. `asked` holds its requests
/// not answered yet, whose ids the other side uses for its own too.
fn without_sessions<'a>(
    direction: &str,
    line: Cow<'a, str>,
    asked: &mut HashSet<String>,
) -> Cow<'a, str> {
    let concerned = !asked.is_empty()
        || [MCP_MESSAGE, "\"serverId\"", crate::between::SOURCE_PREFIX]
            .iter()
            .any(|word| line.contains(word));
    let json = concerned.then(|| serde_json::from_str::<Value>(&line).ok());
    let Some(mut json) = json.flatten() else {
        return line;
    };
    if json["method"] == MCP_MESSAGE {
        if !json["id"].is_null() {
            asked.insert(format!("{direction}{}", json["id"]));
        }
        for key in ["params", "requestId"] {
            hide(&mut json["params"][key]);
        }
    } else if json["method"].is_null() {
        let other = if direction == "\u{2192}" {
            "\u{2190}"
        } else {
            "\u{2192}"
        };
        if asked.remove(&format!("{other}{}", json["id"])) {
            hide(&mut json["result"]);
        }
    }
    hide_sessions(&mut json);
    Cow::Owned(json.to_string())
}

fn hide_sessions(json: &mut Value) {
    match json {
        Value::String(text) if text.starts_with(crate::between::SOURCE_PREFIX) => hide(json),
        Value::Array(list) => list.iter_mut().for_each(hide_sessions),
        Value::Object(map) => {
            for (key, value) in map {
                match key.as_str() {
                    "serverId" => hide(value),
                    _ => hide_sessions(value),
                }
            }
        }
        _ => {}
    }
}

/// `line` without the prompts an agent wrote for other sessions (`090`).
fn without_prompts<'a>(line: Cow<'a, str>, prompts: &HashSet<String>) -> Cow<'a, str> {
    if prompts.is_empty() {
        return line;
    }
    let Ok(mut json) = serde_json::from_str::<Value>(&line) else {
        return line;
    };
    hide_prompts(&mut json, prompts);
    Cow::Owned(json.to_string())
}

fn hide_prompts(json: &mut Value, prompts: &HashSet<String>) {
    match json {
        Value::String(text) if prompts.contains(text) => hide(json),
        Value::Array(list) => list.iter_mut().for_each(|v| hide_prompts(v, prompts)),
        Value::Object(map) => map.values_mut().for_each(|v| hide_prompts(v, prompts)),
        _ => {}
    }
}

fn hide(value: &mut Value) {
    let length = match &*value {
        Value::Null => return,
        // Hidden before.
        Value::String(text) if text.starts_with('‹') && text.ends_with(" bytes›") => return,
        Value::String(text) => text.len(),
        value => value.to_string().len(),
    };
    *value = format!("‹{length} bytes›").into();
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
    use serde_json::json;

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
        // The pictures of a tool too (`088` FR-009).
        let png = crate::testing::png(30, 20);
        assert_eq!(
            redact(&format!(r#"{{"data":"{png}"}}"#), &[]).trim_end_matches('='),
            r#"{"data":"‹redacted›"}"#
        );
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

    /// The log after these updates of session `s`.
    fn logged(updates: &[Value]) -> Vec<String> {
        let log = TrafficLog::new(vec![]);
        for update in updates {
            let params = json!({ "sessionId": "s", "update": update });
            let line = json!({ "method": "session/update", "params": params });
            log.push("←", &line.to_string());
        }
        log.lines()
    }

    fn command(id: &str, input: Value) -> Value {
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "kind": "execute",
                "title": "`deploy hunter2`", "rawInput": input,
                "_meta": { "claudeCode": { "toolResponse": "hunter2" } } })
    }

    #[test]
    fn a_tasks_command_and_output_are_logged_by_their_length() {
        let work = json!([{ "type": "terminal", "terminalId": "t1" }]);
        let lines = logged(&[
            command("t1", json!({ "command": "deploy hunter2" })),
            command("t2", json!({ "command": "ls /srv" })),
            json!({ "sessionUpdate": "state_update", "state": "running", "background": work }),
            json!({ "sessionUpdate": "terminal_update", "terminalId": "t1",
                    "command": "deploy hunter2", "output": { "data": "aHVudGVyMg==" } }),
            // The output of any terminal: this one may be listed later.
            json!({ "sessionUpdate": "terminal_output_chunk", "terminalId": "t2",
                    "data": "aHVudGVyMg==" }),
        ]);
        let task: Vec<&String> = lines.iter().filter(|l| l.contains("t1")).collect();
        assert_eq!(task.len(), 3);
        for line in &task {
            assert!(!line.contains("hunter2"), "{line}");
        }
        assert!(task[0].contains(r#""title":"‹16 bytes›""#), "{}", task[0]);
        assert!(task[0].starts_with("← {"));
        assert!(task[1].contains("running"));
        assert!(!lines.iter().any(|l| l.contains("aHVudGVyMg")));
        // A command that is no task stays.
        assert!(lines[1].contains("ls /srv"));
    }

    #[test]
    fn version_1_names_a_task_by_its_input() {
        let lines = logged(&[
            command("t1", json!({ "command": "x", "run_in_background": true })),
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1",
                    "content": [{ "type": "content",
                                  "content": { "type": "text", "text": "hunter2" } }] }),
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t3",
                    "_meta": { "terminal_output": { "data": "hunter2" } } }),
        ]);
        assert!(lines.iter().all(|l| !l.contains("hunter2")), "{lines:?}");
    }

    #[test]
    fn a_request_about_a_task_does_not_name_it() {
        let log = TrafficLog::new(vec![]);
        let listed = json!({ "background": [{ "type": "tool_call", "toolCallId": "t1" }] });
        log.push("←", &listed.to_string());
        let asks = json!({ "title": "Run hunter2?", "subject": {
            "type": "tool_call", "toolCall": command("t1", json!({ "command": "hunter2" })) } });
        log.push("←", &asks.to_string());
        assert!(!log.lines()[1].contains("hunter2"));
    }

    #[test]
    fn the_account_is_logged_by_its_length() {
        let accounts = json!([{ "label": "Claude Max", "name": "Ada", "active": true,
                                "email": "ada@example.com", "organization": "Example Ltd" }]);
        let log = TrafficLog::new(vec![]);
        for direction in ["→", "←"] {
            for line in [
                json!({ "id": 7, "method": "auth/status", "params": {} }),
                json!({ "id": 7, "result": { "state": "authenticated", "accounts": accounts } }),
                json!({ "method": "auth/status_update",
                        "params": { "state": "authenticated", "accounts": accounts } }),
                json!({ "method": "_auth/status_update",
                        "params": { "authStatus": { "account": accounts[0] } } }),
            ] {
                log.push(direction, &line.to_string());
            }
        }
        let lines = log.lines();
        assert_eq!(lines.len(), 8);
        for line in &lines {
            for word in ["Claude Max", "Ada", "ada@", "Example"] {
                assert!(!line.contains(word), "{line}");
            }
        }
        // What was asked, and whether one is logged in, stays.
        assert!(lines[0].contains("auth/status"));
        assert!(lines[1].contains("authenticated") && lines[1].contains(" bytes›"));
    }

    /// `089` FR-005, FR-016: whose server it is and what goes between two
    /// sessions, line by line.
    #[test]
    fn what_goes_between_sessions_is_logged_by_its_length() {
        let log = TrafficLog::new(vec![]);
        let push = |direction, line: Value| {
            log.push(direction, &line.to_string());
            log.lines().last().cloned().unwrap()
        };
        let servers = json!([{ "type": "acp", "name": "coris", "serverId": "srv-9" }]);
        push(
            "→",
            json!({ "id": 1, "method": "session/new", "params": { "mcpServers": servers } }),
        );
        push("←", json!({ "id": 1, "result": { "sessionId": "s" } }));
        let report = |fields: Value| {
            let mut update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1" });
            update
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            json!({ "method": "session/update", "params": { "sessionId": "s", "update": update } })
        };
        // An agent that names the call otherwise is known by its request.
        push("←", report(json!({ "title": "send_message hunter2" })));
        let call = push(
            "←",
            json!({ "id": 1, "method": "mcp/message", "params": {
                "serverId": "srv-9", "requestId": "t1", "toolCallId": "t1",
                "method": "tools/call",
                "params": { "name": "send_message", "arguments": { "text": "hunter2" } } } }),
        );
        assert!(
            call.contains("tools/call") && call.contains(" bytes›"),
            "{call}"
        );
        push(
            "→",
            json!({ "method": "mcp/message", "params": { "serverId": "srv-9",
                "requestId": "t1", "method": "notifications/message", "params": {} } }),
        );
        // The agent answers a request of Coris with the same id meanwhile.
        let other = push("←", json!({ "id": 1, "result": { "text": "stays" } }));
        assert!(other.contains("stays"));
        let told = json!({ "content": [{ "type": "text", "text": "hunter2" }] });
        let answer = push("→", json!({ "id": 1, "result": { "result": told } }));
        assert!(answer.contains(r#""id":1"#), "{answer}");
        push(
            "←",
            report(json!({ "status": "completed", "content": told["content"] })),
        );
        push(
            "←",
            json!({ "method": "session/update", "params": { "update": {
                "toolCallId": "t2", "title": "mcp__coris__read_session",
                "rawInput": { "session": "hunter2" } } } }),
        );
        let text = format!(
            "{} Session: \u{201c}A\u{201d}.\n\nhunter2",
            crate::between::SOURCE_PREFIX
        );
        push(
            "→",
            json!({ "id": 2, "method": "session/prompt",
                "params": { "sessionId": "s", "prompt": [{ "type": "text", "text": text }] } }),
        );
        for line in log.lines() {
            assert!(
                !line.contains("srv-9") && !line.contains("hunter2"),
                "{line}"
            );
        }
        // The next answer with that id is another request's.
        let other = push("→", json!({ "id": 1, "result": { "text": "stays" } }));
        assert!(other.contains("stays"));
    }

    /// `090` FR-018: the prompt of a part, as it goes out and comes back.
    #[test]
    fn the_prompt_of_a_part_is_logged_by_its_length() {
        let log = TrafficLog::new(vec![]);
        let prompt = "deploy\n\"hunter2\"";
        log.hide_prompt(prompt);
        let text = json!({ "type": "text", "text": prompt });
        let update = json!({ "sessionUpdate": "user_message_chunk", "content": text });
        for line in [
            json!({ "id": 2, "method": "session/prompt", "params": { "prompt": [text] } }),
            json!({ "method": "session/update", "params": { "update": update } }),
        ] {
            log.push("→", &line.to_string());
        }
        for line in log.lines() {
            assert!(
                line.contains(" bytes›") && !line.contains("hunter2"),
                "{line}"
            );
        }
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

    fn spawn(id: &str, env: &[(&str, &str)]) -> Spawn {
        Spawn {
            agent: AgentDefinition {
                id: id.into(),
                name: id.into(),
                acp: None,
                cli: None,
                env: env
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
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
            trust: BTreeMap::new(),
        }
    }

    /// `087` R1: only Claude Code is asked for its findings, and the entry's
    /// `env` can turn it off.
    #[test]
    fn claude_code_is_asked_for_its_findings() {
        let asked = |spawn: Spawn| {
            let env = spawn.environment();
            let found = env
                .into_iter()
                .find(|(k, _)| k == "CLAUDE_CODE_REPORT_FINDINGS");
            found.map(|(_, v)| v)
        };
        assert_eq!(asked(spawn("claude-code", &[])).unwrap(), "1");
        assert_eq!(asked(spawn("codex", &[])), None);
        assert_eq!(asked(spawn("mine", &[])), None);
        let off = [("CLAUDE_CODE_REPORT_FINDINGS", "0")];
        assert_eq!(asked(spawn("claude-code", &off)).unwrap(), "0");
    }

    /// `015` FR-017: only Codex is told, beside what `CODEX_CONFIG` holds.
    #[test]
    fn codex_is_told_which_folders_are_trusted() {
        let config = |id: &str, own: &[(&str, &str)], folders: &[&str]| {
            let mut spawn = spawn(id, own);
            // `+` before a trusted one.
            let word = |f: &&str| (f.trim_start_matches('+').into(), f.starts_with('+'));
            spawn.trust = folders.iter().map(word).collect();
            let found = (spawn.environment().into_iter()).filter(|(k, _)| k == CODEX_CONFIG);
            let found: Vec<_> = found.map(|(_, v)| v.into_string().unwrap()).collect();
            assert!(found.len() <= 1, "{found:?}");
            found.first().cloned()
        };
        let json = |text: Option<String>| serde_json::from_str::<Value>(&text.unwrap()).unwrap();
        let no = serde_json::json!({ "trust_level": "untrusted" });
        assert_eq!(config("codex", &[], &[]), None);
        assert_eq!(config("claude-code", &[], &["/w"]), None);
        assert_eq!(
            json(config("codex", &[], &["/w", "/x y"])),
            serde_json::json!({ "projects": { "/w": no, "/x y": no } })
        );
        // A worktree has a word of its own (`091` R8).
        let yes = serde_json::json!({ "trust_level": "trusted" });
        assert_eq!(
            json(config("codex", &[], &["+/w", "/tree"])),
            serde_json::json!({ "projects": { "/w": yes, "/tree": no } })
        );
        let own = r#"{"model":"m","projects":{"/w":{"trust_level":"trusted"},"/z":{}}}"#;
        assert_eq!(
            json(config("codex", &[(CODEX_CONFIG, own)], &["/w"])),
            serde_json::json!({ "model": "m", "projects": { "/w": no, "/z": {} } })
        );
        let broken = config("codex", &[(CODEX_CONFIG, "{")], &["/w"]);
        assert_eq!(broken.unwrap(), "{", "the adapter reports it");
    }

    #[test]
    fn the_environment_is_layered() {
        let env = spawn("claude-code", &[("NO_BROWSER", "0")]).environment();
        let get = |k: &str| env.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        assert_eq!(get("PATH").unwrap(), "/bin");
        assert_eq!(get("ANTHROPIC_API_KEY").unwrap(), "");
        // The entry's env wins.
        assert_eq!(get("NO_BROWSER").unwrap(), "0");
    }
}
