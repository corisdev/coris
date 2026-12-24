//! One running language server: its process (or an in-process fake), the
//! writer, reader and stderr threads, pending requests with deadlines, the
//! startup gate, and document sync (research R3, R4,
//! `contracts/language-server-protocol.md`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use lsp_types::{
    PublishDiagnosticsParams, ServerCapabilities, TextDocumentContentChangeEvent,
    TextDocumentSyncCapability, TextDocumentSyncKind,
};
use serde_json::{Value, json};

use crate::change::{ApplyReply, Snapshot};
use crate::convert::{self, path_to_uri, uri_to_path};
use crate::document::Document;
use crate::registry::{Docs, LspEvent};
use crate::rpc::{self, Incoming};
use crate::{ServerKey, ServerState};

/// Stderr lines kept for the failure reason (Athas keeps 40).
const STDERR_LINES: usize = 40;
/// Entries kept for View Logs (Zed caps its log at 2,000).
const LOG_LINES: usize = 2_000;
/// Progress reaches the views at most this often (Zed).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// Time a stopping server gets for `shutdown`, and again to exit.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How often the writer looks for requests past their deadline.
const TICK: Duration = Duration::from_millis(100);
/// Files bigger than this are not read to place their diagnostics.
const MAX_FILE: u64 = 5 << 20;

/// The pipes of a server, from a process or from the in-process fake.
pub(crate) struct Transport {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub stderr: Option<Box<dyn Read + Send>>,
    pub child: Option<Child>,
    /// Sent as `initializationOptions`.
    pub init_options: Option<Value>,
}

/// Starts `program` in `cwd` with exactly `env`, no shell.
pub(crate) fn spawn_process(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> std::io::Result<Transport> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    Ok(Transport {
        writer: Box::new(child.stdin.take().expect("piped stdin")),
        reader: Box::new(child.stdout.take().expect("piped stdout")),
        stderr: child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn Read + Send>),
        child: Some(child),
        init_options: None,
    })
}

struct Pending {
    tx: oneshot::Sender<Result<Value, String>>,
    deadline: Option<Instant>,
    /// Sent again when the server drops it over files that changed; not once
    /// a text it was made for changed.
    again: Option<Again>,
}

struct Again {
    body: Vec<u8>,
    changes: u64,
    left: u8,
}

/// How many times a request is sent again.
const TRIES: u8 = 10;

/// A running `workspace/executeCommand`.
struct RunningCommand {
    request: i64,
    asked: Snapshot,
    docs: Docs,
}

struct Served {
    doc: Arc<Mutex<Document>>,
    language_id: String,
    /// The version the server has; `None` before `didOpen`.
    sent: Option<i32>,
}

pub(crate) struct Shared {
    key: ServerKey,
    generation: u64,
    next_id: i64,
    init_id: i64,
    pending: HashMap<i64, Pending>,
    /// How many changes of texts were sent.
    changes: u64,
    /// `None` until `initialize` answers: the startup gate.
    caps: Option<ServerCapabilities>,
    docs: BTreeMap<PathBuf, Served>,
    log: VecDeque<String>,
    stderr: VecDeque<String>,
    progress: BTreeMap<String, String>,
    progress_sent: Option<Instant>,
    since: Option<Instant>,
    stopping: bool,
    /// The command of the user's that runs: the server may ask for changes
    /// only meanwhile (`075` R4).
    command: Option<RunningCommand>,
    events: UnboundedSender<LspEvent>,
    out: mpsc::Sender<Vec<u8>>,
}

impl Shared {
    fn send(&mut self, body: Vec<u8>) {
        if let Ok(text) = std::str::from_utf8(&body) {
            let line = format!("→ {}", shorten(text));
            log(self, line);
        }
        let _ = self.out.send(body);
    }

    fn sync_kind(&self) -> TextDocumentSyncKind {
        match self
            .caps
            .as_ref()
            .and_then(|c| c.text_document_sync.as_ref())
        {
            Some(TextDocumentSyncCapability::Kind(k)) => *k,
            Some(TextDocumentSyncCapability::Options(o)) => {
                o.change.unwrap_or(TextDocumentSyncKind::NONE)
            }
            None => TextDocumentSyncKind::NONE,
        }
    }

    fn did_open(&mut self, path: &Path) {
        let Some(served) = self.docs.get(path) else {
            return;
        };
        let (text, version) = {
            let doc = served.doc.lock().expect("document lock");
            (doc.text().to_owned(), doc.version())
        };
        let body = rpc::notification(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": path_to_uri(path), "languageId": served.language_id,
                "version": version, "text": text } }),
        );
        self.send(body);
        if let Some(served) = self.docs.get_mut(path) {
            served.sent = Some(version);
        }
    }

    fn state(&self) -> ServerState {
        let progress = self.progress.values().last().cloned();
        match (self.caps.is_some(), self.since) {
            (true, Some(since)) => ServerState::Running { since, progress },
            _ => ServerState::Starting { progress },
        }
    }

    fn emit_state(&mut self) {
        self.progress_sent = Some(Instant::now());
        let _ = self.events.unbounded_send(LspEvent::State {
            server: self.key.clone(),
            generation: self.generation,
            state: self.state(),
        });
    }
}

fn shorten(text: &str) -> String {
    const MAX: usize = 2_000;
    if text.len() <= MAX {
        return text.to_owned();
    }
    let mut end = MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// A running server. Dropping it stops the process.
pub(crate) struct Server {
    shared: Arc<Mutex<Shared>>,
    child: Arc<Mutex<Option<Child>>>,
}

/// A request in flight; dropping it before the answer cancels it.
pub(crate) struct Request {
    rx: oneshot::Receiver<Result<Value, String>>,
    id: i64,
    done: bool,
    shared: Weak<Mutex<Shared>>,
}

impl Future for Request {
    type Output = Result<Value, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match Pin::new(&mut self.rx).poll(cx) {
            Poll::Ready(result) => {
                self.done = true;
                Poll::Ready(result.unwrap_or_else(|_| Err("the server stopped".into())))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if let Some(shared) = self.shared.upgrade() {
            let mut s = shared.lock().expect("server lock");
            if s.pending.remove(&self.id).is_some() {
                if s.command.as_ref().is_some_and(|c| c.request == self.id) {
                    s.command = None;
                }
                s.send(rpc::notification(
                    "$/cancelRequest",
                    json!({ "id": self.id }),
                ));
            }
        }
    }
}

fn request(
    shared: &Arc<Mutex<Shared>>,
    method: &str,
    params: Value,
    timeout: Option<Duration>,
) -> Request {
    let (tx, rx) = oneshot::channel();
    let mut s = shared.lock().expect("server lock");
    let id = s.next_id;
    s.next_id += 1;
    if s.caps.is_none() || s.stopping {
        let _ = tx.send(Err(format!("{} is not ready", s.key.server)));
    } else {
        let body = rpc::request(id, method, params);
        let again = (method != "workspace/executeCommand").then(|| Again {
            body: body.clone(),
            changes: s.changes,
            left: TRIES,
        });
        s.pending.insert(
            id,
            Pending {
                tx,
                deadline: timeout.map(|t| Instant::now() + t),
                again,
            },
        );
        s.send(body);
    }
    Request {
        rx,
        id,
        done: false,
        shared: Arc::downgrade(shared),
    }
}

impl Server {
    /// Connects to `transport`, sends `initialize` and returns at once;
    /// the server reports `Running` through `events` when it answers.
    pub fn connect(
        key: ServerKey,
        generation: u64,
        transport: Transport,
        events: UnboundedSender<LspEvent>,
    ) -> Self {
        let (out, out_rx) = mpsc::channel::<Vec<u8>>();
        let shared = Arc::new(Mutex::new(Shared {
            key: key.clone(),
            generation,
            next_id: 1,
            init_id: 0,
            pending: HashMap::new(),
            changes: 0,
            caps: None,
            docs: BTreeMap::new(),
            log: VecDeque::new(),
            stderr: VecDeque::new(),
            progress: BTreeMap::new(),
            progress_sent: None,
            since: None,
            stopping: false,
            command: None,
            events,
            out,
        }));
        let name = key.server.clone();

        let writer_shared = Arc::downgrade(&shared);
        let init_options = transport.init_options;
        let mut writer = transport.writer;
        thread(format!("coris-lsp-{name}-in"), move || {
            loop {
                match out_rx.recv_timeout(TICK) {
                    // A broken pipe is noticed by the reader; keep draining.
                    Ok(body) => {
                        let _ = rpc::write_message(&mut writer, &body);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let Some(shared) = writer_shared.upgrade() else {
                    break;
                };
                expire(&shared);
            }
            // Dropping `writer` closes the server's stdin.
        });

        if let Some(stderr) = transport.stderr {
            let err_shared = Arc::downgrade(&shared);
            thread(format!("coris-lsp-{name}-err"), move || {
                let reader = BufReader::new(stderr);
                for line in std::io::BufRead::lines(reader) {
                    let Ok(line) = line else { break };
                    let Some(shared) = err_shared.upgrade() else {
                        break;
                    };
                    let mut s = shared.lock().expect("server lock");
                    if s.stderr.len() == STDERR_LINES {
                        s.stderr.pop_front();
                    }
                    s.stderr.push_back(line.clone());
                    log(&mut s, format!("! {line}"));
                }
            });
        }

        let read_shared = shared.clone();
        let mut reader = BufReader::new(transport.reader);
        thread(format!("coris-lsp-{name}-out"), move || {
            while let Ok(Some(message)) = rpc::read_message(&mut reader) {
                {
                    let mut s = read_shared.lock().expect("server lock");
                    let text = message.to_string();
                    log(&mut s, format!("← {}", shorten(&text)));
                }
                if let Some(incoming) = rpc::classify(message) {
                    receive(&read_shared, incoming);
                }
            }
            closed(&read_shared);
        });

        let server = Self {
            shared,
            child: Arc::new(Mutex::new(transport.child)),
        };
        server.initialize(init_options);
        server
    }

    fn initialize(&self, init_options: Option<Value>) {
        let mut s = self.shared.lock().expect("server lock");
        let id = s.next_id;
        s.next_id += 1;
        s.init_id = id;
        let root = s.key.project_root.clone();
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "Coris", "version": env!("CARGO_PKG_VERSION") },
            "rootUri": path_to_uri(&root),
            "rootPath": root.to_string_lossy(),
            "workspaceFolders": [{ "uri": path_to_uri(&root), "name": name }],
            "capabilities": {
                "general": { "positionEncodings": ["utf-16"] },
                "window": { "workDoneProgress": true, "showDocument": { "support": false } },
                "workspace": {
                    "workspaceFolders": true,
                    "configuration": true,
                    "didChangeWatchedFiles": { "dynamicRegistration": false },
                    "symbol": { "dynamicRegistration": false },
                    "applyEdit": true,
                    // No files created, renamed or deleted (`075` FR-006).
                    "workspaceEdit": { "documentChanges": true, "resourceOperations": [] },
                    "executeCommand": { "dynamicRegistration": false }
                },
                "textDocument": {
                    "synchronization": { "didSave": true, "dynamicRegistration": false },
                    "publishDiagnostics": { "relatedInformation": false, "versionSupport": true },
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "definition": { "linkSupport": true },
                    "typeDefinition": { "linkSupport": true },
                    "implementation": { "linkSupport": true },
                    "references": {},
                    "callHierarchy": { "dynamicRegistration": false },
                    "codeAction": {
                        "codeActionLiteralSupport": { "codeActionKind": { "valueSet": [
                            "", "quickfix", "refactor", "refactor.extract",
                            "refactor.inline", "refactor.rewrite", "source"
                        ] } },
                        "isPreferredSupport": true,
                        "disabledSupport": true,
                        "dataSupport": true,
                        "resolveSupport": { "properties": ["edit"] }
                    },
                    "rename": { "prepareSupport": true },
                    "signatureHelp": { "signatureInformation": {
                        "documentationFormat": ["markdown", "plaintext"],
                        "parameterInformation": { "labelOffsetSupport": true },
                        "activeParameterSupport": true
                    } },
                    "formatting": {},
                    "rangeFormatting": {},
                    "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                    "completion": {
                        "contextSupport": true,
                        "completionItem": {
                            "snippetSupport": true,
                            "labelDetailsSupport": true,
                            "resolveSupport": { "properties": [
                                "additionalTextEdits", "documentation", "detail"
                            ] },
                            "insertReplaceSupport": true,
                            "documentationFormat": ["markdown", "plaintext"]
                        }
                    }
                }
            }
        });
        if let Some(options) = init_options {
            params["initializationOptions"] = options;
        }
        s.send(rpc::request(id, "initialize", params));
    }

    pub fn capabilities(&self) -> Option<ServerCapabilities> {
        self.shared.lock().expect("server lock").caps.clone()
    }

    pub fn name(&self) -> String {
        self.shared.lock().expect("server lock").key.server.clone()
    }

    pub fn is_ready(&self) -> bool {
        self.shared.lock().expect("server lock").caps.is_some()
    }

    /// Sends a request once the server is ready; before that it fails at
    /// once. `timeout` is for requests the user waits for (FR-016).
    pub fn request(&self, method: &str, params: Value, timeout: Option<Duration>) -> Request {
        request(&self.shared, method, params, timeout)
    }

    /// Sends a request that follows from the answer of another; it does not
    /// keep the server running.
    pub fn later(&self) -> impl Fn(&str, Value, Option<Duration>) -> Option<Request> + use<> {
        let shared = Arc::downgrade(&self.shared);
        move |method, params, timeout| Some(request(&shared.upgrade()?, method, params, timeout))
    }

    /// Runs one of the server's commands; until it ends, the server may ask
    /// for changes to the texts of `docs`.
    pub fn run_command(&self, params: Value, asked: Snapshot, docs: Docs, t: Duration) -> Request {
        let mut s = self.shared.lock().expect("server lock");
        s.command = Some(RunningCommand {
            request: s.next_id,
            asked,
            docs,
        });
        drop(s);
        self.request("workspace/executeCommand", params, Some(t))
    }

    pub fn notify(&self, method: &str, params: Value) {
        let mut s = self.shared.lock().expect("server lock");
        if s.caps.is_some() && !s.stopping {
            s.send(rpc::notification(method, params));
        }
    }

    /// Starts serving `path`; `didOpen` goes out now, or when the server is
    /// ready.
    pub fn open(&self, path: &Path, doc: Arc<Mutex<Document>>, language_id: &str) {
        let mut s = self.shared.lock().expect("server lock");
        if s.docs.contains_key(path) {
            return;
        }
        s.docs.insert(
            path.to_path_buf(),
            Served {
                doc,
                language_id: language_id.to_owned(),
                sent: None,
            },
        );
        if s.caps.is_some() {
            s.did_open(path);
        }
    }

    /// Sends the change from `old` to `new` if the server has `old`
    /// (otherwise `didOpen` at the gate already carried the newer text).
    pub fn change(
        &self,
        path: &Path,
        old: i32,
        new: i32,
        changes: &[TextDocumentContentChangeEvent],
        text: &str,
    ) {
        let mut s = self.shared.lock().expect("server lock");
        if s.caps.is_none() {
            return;
        }
        let kind = s.sync_kind();
        let Some(served) = s.docs.get_mut(path) else {
            return;
        };
        if served.sent != Some(old) {
            return;
        }
        served.sent = Some(new);
        if kind == TextDocumentSyncKind::NONE {
            return;
        }
        let content: Vec<TextDocumentContentChangeEvent> = if kind == TextDocumentSyncKind::FULL {
            vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.to_owned(),
            }]
        } else {
            changes.to_vec()
        };
        let body = rpc::notification(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": path_to_uri(path), "version": new },
                    "contentChanges": content }),
        );
        s.changes += 1;
        s.send(body);
    }

    pub fn save(&self, path: &Path) {
        let mut s = self.shared.lock().expect("server lock");
        if s.caps.is_some() && s.docs.contains_key(path) {
            s.send(rpc::notification(
                "textDocument/didSave",
                json!({ "textDocument": { "uri": path_to_uri(path) } }),
            ));
        }
    }

    pub fn close(&self, path: &Path) {
        let mut s = self.shared.lock().expect("server lock");
        if let Some(served) = s.docs.remove(path)
            && served.sent.is_some()
        {
            s.send(rpc::notification(
                "textDocument/didClose",
                json!({ "textDocument": { "uri": path_to_uri(path) } }),
            ));
        }
    }

    /// The log for View Logs.
    pub fn log(&self) -> Vec<String> {
        self.shared
            .lock()
            .expect("server lock")
            .log
            .iter()
            .cloned()
            .collect()
    }

    /// `shutdown`, `exit`, then a kill after the grace periods, on a thread
    /// of its own. Idempotent.
    pub fn stop(&self) {
        {
            let mut s = self.shared.lock().expect("server lock");
            if s.stopping {
                return;
            }
            s.stopping = true;
        }
        let shared = self.shared.clone();
        let child = self.child.clone();
        thread("coris-lsp-stop".into(), move || {
            let ready = shared.lock().expect("server lock").caps.is_some();
            if ready {
                let (tx, rx) = oneshot::channel();
                {
                    let mut s = shared.lock().expect("server lock");
                    let id = s.next_id;
                    s.next_id += 1;
                    s.pending.insert(
                        id,
                        Pending {
                            tx,
                            deadline: Some(Instant::now() + STOP_GRACE),
                            again: None,
                        },
                    );
                    s.send(rpc::request(id, "shutdown", Value::Null));
                }
                let _ = futures::executor::block_on(rx);
                shared
                    .lock()
                    .expect("server lock")
                    .send(rpc::notification("exit", Value::Null));
            }
            // Closing the channel ends the writer, which closes stdin.
            {
                let mut s = shared.lock().expect("server lock");
                let (dead, _) = mpsc::channel();
                s.out = dead;
            }
            let Some(mut child) = child.lock().expect("child lock").take() else {
                return;
            };
            let start = Instant::now();
            while start.elapsed() < STOP_GRACE {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn thread(name: String, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(name)
        .spawn(f)
        .expect("spawn a language server thread");
}

fn log(s: &mut Shared, line: String) {
    if s.log.len() == LOG_LINES {
        s.log.pop_front();
    }
    s.log.push_back(line);
}

/// What a request past its deadline ends with.
pub(crate) fn no_answer(server: &str) -> String {
    format!("{server} did not answer")
}

/// Fails the requests past their deadline and cancels them.
fn expire(shared: &Mutex<Shared>) {
    let mut s = shared.lock().expect("server lock");
    let now = Instant::now();
    let late: Vec<i64> = s
        .pending
        .iter()
        .filter(|(_, p)| p.deadline.is_some_and(|d| d <= now))
        .map(|(id, _)| *id)
        .collect();
    for id in late {
        if let Some(p) = s.pending.remove(&id) {
            if s.command.as_ref().is_some_and(|c| c.request == id) {
                s.command = None;
            }
            let _ = p.tx.send(Err(no_answer(&s.key.server)));
            s.send(rpc::notification("$/cancelRequest", json!({ "id": id })));
        }
    }
}

/// The output ended: the server exited or crashed.
fn closed(shared: &Mutex<Shared>) {
    let mut s = shared.lock().expect("server lock");
    let name = s.key.server.clone();
    for (_, p) in s.pending.drain() {
        let _ = p.tx.send(Err(format!("{name} stopped")));
    }
    let reason = exit_reason(&s.stderr.iter().cloned().collect::<Vec<_>>())
        .unwrap_or_else(|| format!("{name} exited"));
    let _ = s.events.unbounded_send(LspEvent::Exited {
        server: s.key.clone(),
        generation: s.generation,
        reason,
        expected: s.stopping,
    });
}

/// The line of stderr that says why a server failed: the last that reads
/// like an error, not a backtrace (Athas `exit_reason`).
pub(crate) fn exit_reason(lines: &[String]) -> Option<String> {
    let interesting = |l: &str| {
        let lower = l.to_lowercase();
        (lower.contains("error") || lower.contains("panicked") || lower.contains("not found"))
            && !lower.trim_start().starts_with("at ")
            && !lower.contains("stack backtrace")
    };
    lines
        .iter()
        .rev()
        .find(|l| interesting(l))
        .or_else(|| lines.iter().rev().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().to_owned())
}

fn receive(shared: &Arc<Mutex<Shared>>, incoming: Incoming) {
    match incoming {
        Incoming::Response { id, result } => {
            let mut s = shared.lock().expect("server lock");
            if id == s.init_id && s.caps.is_none() {
                s.pending.remove(&id);
                match result {
                    Ok(value) => initialized(&mut s, value),
                    Err(message) => {
                        let _ = s.events.unbounded_send(LspEvent::Exited {
                            server: s.key.clone(),
                            generation: s.generation,
                            reason: format!("{} did not start: {message}", s.key.server),
                            expected: false,
                        });
                    }
                }
                return;
            }
            if s.command.as_ref().is_some_and(|c| c.request == id) {
                s.command = None;
            }
            if let Some(p) = s.pending.remove(&id) {
                let _ = p.tx.send(result);
            }
        }
        Incoming::Outdated { id } => {
            let mut s = shared.lock().expect("server lock");
            let changes = s.changes;
            let again = s.pending.get_mut(&id).and_then(|p| p.again.as_mut());
            if let Some(again) = again.filter(|a| a.left > 0 && a.changes == changes) {
                again.left -= 1;
                let body = again.body.clone();
                s.send(body);
                return;
            }
            drop(s);
            let result = Err("The files changed meanwhile".into());
            receive(shared, Incoming::Response { id, result });
        }
        Incoming::Request { id, method, params } => {
            if method == "workspace/applyEdit" {
                apply_edit(shared, id, params);
                return;
            }
            let mut s = shared.lock().expect("server lock");
            let reply = match method.as_str() {
                "workspace/configuration" => {
                    let count = params
                        .get("items")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    rpc::response(&id, Value::Array(vec![Value::Null; count]))
                }
                "client/registerCapability"
                | "client/unregisterCapability"
                | "window/workDoneProgress/create"
                | "window/showMessageRequest" => rpc::response(&id, Value::Null),
                "window/showDocument" => rpc::response(&id, json!({ "success": false })),
                "workspace/workspaceFolders" => {
                    let root = &s.key.project_root;
                    rpc::response(
                        &id,
                        json!([{ "uri": path_to_uri(root),
                                 "name": root.file_name().map(|n| n.to_string_lossy().into_owned()) }]),
                    )
                }
                _ => rpc::error_response(&id, -32601, "not supported by Coris"),
            };
            s.send(reply);
        }
        Incoming::Notification { method, params } => match method.as_str() {
            "textDocument/publishDiagnostics" => diagnostics(shared, params),
            "$/progress" => progress(shared, params),
            "window/logMessage" | "window/showMessage" => {
                let mut s = shared.lock().expect("server lock");
                let text = params
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                log(&mut s, format!("· {text}"));
            }
            _ => {}
        },
    }
}

/// The server asks for a change: passed on while a command of the user's
/// runs on it, refused at once otherwise (`075` FR-001).
fn apply_edit(shared: &Arc<Mutex<Shared>>, id: Value, params: Value) {
    // Dropped, it answers that nothing was changed.
    let reply = ApplyReply {
        server: Arc::downgrade(shared),
        id,
        done: false,
    };
    let (key, events, asked, docs) = {
        let s = shared.lock().expect("server lock");
        let Some(command) = &s.command else {
            drop(s);
            return;
        };
        (
            s.key.clone(),
            s.events.clone(),
            command.asked.clone(),
            command.docs.clone(),
        )
    };
    let edit = params.get("edit").cloned().unwrap_or(Value::Null);
    let change = convert::workspace_edit(edit, &asked, &docs);
    let _ = events.unbounded_send(LspEvent::ApplyEdit {
        server: key,
        change,
        reply,
    });
}

/// Answers a change the server asked for. After one that was made, the next
/// one of the same command is about the texts as they are now.
pub(crate) fn answer_edit(shared: &Mutex<Shared>, id: &Value, applied: bool) {
    let docs = {
        let mut s = shared.lock().expect("server lock");
        s.send(rpc::response(id, json!({ "applied": applied })));
        s.command.as_ref().map(|c| c.docs.clone())
    };
    if let Some(docs) = docs.filter(|_| applied) {
        let now = crate::registry::snapshot(&docs);
        if let Some(command) = &mut shared.lock().expect("server lock").command {
            command.asked = now;
        }
    }
}

fn initialized(s: &mut Shared, value: Value) {
    let caps = value
        .get("capabilities")
        .cloned()
        .and_then(|c| serde_json::from_value::<ServerCapabilities>(c).ok())
        .unwrap_or_default();
    s.caps = Some(caps);
    s.since = Some(Instant::now());
    s.send(rpc::notification("initialized", json!({})));
    let paths: Vec<PathBuf> = s.docs.keys().cloned().collect();
    for path in paths {
        s.did_open(&path);
    }
    s.emit_state();
}

fn progress(shared: &Mutex<Shared>, params: Value) {
    let mut s = shared.lock().expect("server lock");
    let token = match params.get("token") {
        Some(Value::String(t)) => t.clone(),
        Some(other) => other.to_string(),
        None => return,
    };
    let Some(value) = params.get("value") else {
        return;
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let name = s.key.server.clone();
    let end = match value.get("kind").and_then(Value::as_str) {
        Some("begin") => {
            let title = text(value, "title").unwrap_or_default();
            let message = text(value, "message")
                .map(|m| format!(" {m}"))
                .unwrap_or_default();
            s.progress.insert(
                token,
                format!("{name}: {title}{message}").trim_end().to_owned(),
            );
            false
        }
        Some("report") => {
            if let Some(message) = text(value, "message") {
                let current = s.progress.get(&token).cloned().unwrap_or_default();
                let title = current
                    .strip_prefix(&format!("{name}: "))
                    .unwrap_or(&current)
                    .split(' ')
                    .next()
                    .unwrap_or("")
                    .to_owned();
                s.progress
                    .insert(token, format!("{name}: {title} {message}"));
            }
            false
        }
        Some("end") => {
            s.progress.remove(&token);
            true
        }
        _ => return,
    };
    if end
        || s.progress_sent
            .is_none_or(|t| t.elapsed() >= PROGRESS_EVERY)
    {
        s.emit_state();
    }
}

fn diagnostics(shared: &Mutex<Shared>, params: Value) {
    let Ok(params) = serde_json::from_value::<PublishDiagnosticsParams>(params) else {
        return;
    };
    let Some(path) = uri_to_path(&params.uri) else {
        return;
    };
    let (key, generation, events, open) = {
        let s = shared.lock().expect("server lock");
        // Messages about files outside the folder are ignored (Edge Cases).
        if !path.starts_with(&s.key.project_root) {
            return;
        }
        (
            s.key.clone(),
            s.generation,
            s.events.clone(),
            s.docs.get(&path).map(|d| d.doc.clone()),
        )
    };
    let doc = match open {
        Some(doc) => doc.lock().expect("document lock").clone(),
        None => match read_small(&path) {
            Some(text) => Document::new(text),
            None if params.diagnostics.is_empty() => Document::new(String::new()),
            None => return,
        },
    };
    let items = params
        .diagnostics
        .into_iter()
        .map(|d| convert::diagnostic(d, &doc, &key))
        .collect();
    let _ = events.unbounded_send(LspEvent::Diagnostics {
        path,
        server: key,
        generation,
        items,
    });
}

/// The text of a file not open in Coris, if it is small and UTF-8.
pub(crate) fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_carries_the_transports_options() {
        let script = crate::testing::Script::default();
        let recorder = script.recorder.clone();
        let mut transport = crate::testing::serve_in_process(script).unwrap();
        transport.init_options = Some(json!({ "tsserver": { "path": "/ts/lib" } }));
        let (events, _received) = futures::channel::mpsc::unbounded();
        let key = ServerKey {
            project_root: std::env::temp_dir(),
            server: "typescript-language-server".into(),
        };
        let _server = Server::connect(key, 1, transport, events);
        let deadline = Instant::now() + Duration::from_secs(3);
        while recorder.with("initialize").is_empty() {
            assert!(Instant::now() < deadline, "no initialize");
            std::thread::sleep(Duration::from_millis(5));
        }
        let initialize = &recorder.with("initialize")[0];
        assert_eq!(
            initialize["params"]["initializationOptions"]["tsserver"]["path"],
            "/ts/lib"
        );
    }

    #[test]
    fn exit_reason_prefers_an_error_line_over_a_backtrace() {
        let lines: Vec<String> = [
            "starting",
            "error: rust-analyzer component not installed",
            "stack backtrace:",
            "   at core::panicking",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            exit_reason(&lines).as_deref(),
            Some("error: rust-analyzer component not installed")
        );
        assert_eq!(
            exit_reason(&["just stopped".into()]).as_deref(),
            Some("just stopped")
        );
        assert_eq!(exit_reason(&[]), None);
    }
}
