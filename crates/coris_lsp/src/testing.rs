//! A scripted fake language server for tests (T013). It runs in process
//! over pipes ([`Launcher::Fake`](crate::registry::Launcher)) or as the
//! `coris-fake-lsp` binary over stdio, and records every message it gets.

use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::rpc;
use crate::server::Transport;

/// The messages a fake server received, shared with the test.
#[derive(Debug, Clone, Default)]
pub struct Recorder(Arc<Mutex<Vec<Value>>>);

impl Recorder {
    pub fn messages(&self) -> Vec<Value> {
        self.0.lock().expect("recorder lock").clone()
    }

    /// The methods received, in order.
    pub fn methods(&self) -> Vec<String> {
        self.messages()
            .iter()
            .filter_map(|m| m.get("method").and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    /// The messages with `method`.
    pub fn with(&self, method: &str) -> Vec<Value> {
        self.messages()
            .into_iter()
            .filter(|m| m.get("method").and_then(Value::as_str) == Some(method))
            .collect()
    }

    /// What Coris answered to the server's own request `id`.
    pub fn answer(&self, id: &str) -> Option<Value> {
        let mut all = self.messages().into_iter();
        all.find(|m| m.get("method").is_none() && m["id"] == id)
    }

    fn push(&self, message: Value) {
        self.0.lock().expect("recorder lock").push(message);
    }
}

/// What the fake server does.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    /// The `capabilities` it announces; the default offers incremental
    /// sync, hover, definition, type definition, implementation,
    /// references, completion on ".", document and workspace symbols.
    pub capabilities: Option<Value>,
    /// The result of each request method (default `null`).
    pub replies: BTreeMap<String, Value>,
    /// The results of a method's calls in turn, before `replies`; one with
    /// an `error` key is answered as that error.
    pub calls: BTreeMap<String, Vec<Value>>,
    /// A method whose result the test sets while the server runs.
    #[serde(skip)]
    pub shared_reply: Option<(String, Arc<Mutex<Value>>)>,
    /// Edits it asks for (`workspace/applyEdit`) right after `initialized`.
    pub edit_at_start: Option<Value>,
    /// Edits it asks for on `workspace/executeCommand`, before and after
    /// answering it.
    pub edit_during: Vec<Value>,
    pub edit_after: Option<Value>,
    /// Diagnostics published for a file name whenever that file is opened,
    /// changed or saved.
    pub diagnostics: BTreeMap<String, Value>,
    /// Diagnostics published once after `initialized`, for any URI
    /// (`(uri, diagnostics)`), such as a file outside the folder.
    pub publish: Vec<(String, Value)>,
    /// Methods it never answers.
    pub hang: Vec<String>,
    /// A method on which it exits at once, as a crash.
    pub crash_on: Option<String>,
    /// A progress title it reports (begin, report, end) after
    /// `initialized`.
    pub progress: Option<String>,
    /// Lines written to stderr at start.
    pub stderr: Vec<String>,
    /// Exit right after starting, before answering `initialize`.
    pub exit_at_start: bool,
    #[serde(skip)]
    pub recorder: Recorder,
}

impl Script {
    pub fn default_capabilities() -> Value {
        json!({
            "textDocumentSync": { "openClose": true, "change": 2, "save": true },
            "hoverProvider": true,
            "definitionProvider": true,
            "typeDefinitionProvider": true,
            "implementationProvider": true,
            "referencesProvider": true,
            "completionProvider": { "triggerCharacters": ["."] },
            "documentSymbolProvider": true,
            "workspaceSymbolProvider": true
        })
    }

    pub fn reply(mut self, method: &str, result: Value) -> Self {
        self.replies.insert(method.into(), result);
        self
    }

    pub fn publish(mut self, file_name: &str, diagnostics: Value) -> Self {
        self.diagnostics.insert(file_name.into(), diagnostics);
        self
    }
}

/// Runs the fake server in process, over two pipes (and a third for
/// stderr).
pub(crate) fn serve_in_process(script: Script) -> std::io::Result<Transport> {
    let (client_reads, server_writes) = std::io::pipe()?;
    let (server_reads, client_writes) = std::io::pipe()?;
    let (err_reads, mut err_writes) = std::io::pipe()?;
    std::thread::Builder::new()
        .name("coris-fake-lsp".into())
        .spawn(move || {
            for line in &script.stderr {
                let _ = writeln!(err_writes, "{line}");
            }
            drop(err_writes);
            run(&script, server_reads, server_writes);
        })?;
    Ok(Transport {
        reader: Box::new(client_reads),
        writer: Box::new(client_writes),
        stderr: Some(Box::new(err_reads)),
        child: None,
        init_options: None,
    })
}

/// The fake server's loop, until `exit`, a crash or the end of input.
pub fn run(script: &Script, input: impl Read, mut output: impl Write) {
    if script.exit_at_start {
        return;
    }
    let mut input = BufReader::new(input);
    let mut called: BTreeMap<String, usize> = BTreeMap::new();
    let apply = |id: String, edit: &Value| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "workspace/applyEdit",
                "params": { "edit": edit } })
    };
    let mut send = |value: Value| {
        let _ = rpc::write_message(&mut output, &serde_json::to_vec(&value).unwrap_or_default());
    };
    while let Ok(Some(message)) = rpc::read_message(&mut input) {
        script.recorder.push(message.clone());
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let id = message.get("id").cloned();
        if script.crash_on.as_deref() == Some(method) {
            return;
        }
        if script.hang.iter().any(|h| h == method) {
            continue;
        }
        match method {
            "initialize" => send(json!({
                "jsonrpc": "2.0", "id": id,
                "result": { "capabilities": script.capabilities.clone()
                    .unwrap_or_else(Script::default_capabilities) }
            })),
            "initialized" => {
                if let Some(edit) = &script.edit_at_start {
                    send(apply("edit-start".into(), edit));
                }
                for (uri, diagnostics) in &script.publish {
                    send(
                        json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                                 "params": { "uri": uri, "diagnostics": diagnostics } }),
                    );
                }
                if let Some(title) = &script.progress {
                    for value in [
                        json!({ "kind": "begin", "title": title }),
                        json!({ "kind": "report", "message": "1/2" }),
                        json!({ "kind": "end" }),
                    ] {
                        send(json!({ "jsonrpc": "2.0", "method": "$/progress",
                                     "params": { "token": "t", "value": value } }));
                    }
                }
            }
            "exit" => return,
            "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave" => {
                let uri = message["params"]["textDocument"]["uri"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                let name = Path::new(&uri)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Some(diagnostics) = script.diagnostics.get(&name) {
                    send(
                        json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                                 "params": { "uri": uri, "diagnostics": diagnostics } }),
                    );
                }
            }
            _ => {
                // An answer to a request of its own has no method.
                let Some(id) = id.filter(|_| !method.is_empty()) else {
                    continue;
                };
                let command = method == "workspace/executeCommand";
                if command {
                    for (n, edit) in script.edit_during.iter().enumerate() {
                        send(apply(format!("edit-{n}"), edit));
                    }
                }
                let call = called.entry(method.to_owned()).or_default();
                let result = script.calls.get(method).and_then(|c| c.get(*call));
                *call += 1;
                let shared = script.shared_reply.as_ref();
                let shared = shared.filter(|(m, _)| m == method);
                let shared = shared.map(|(_, r)| r.lock().expect("reply lock").clone());
                let result = result.or(script.replies.get(method)).cloned().or(shared);
                let result = result.unwrap_or(Value::Null);
                match result.get("error") {
                    Some(e) => send(json!({ "jsonrpc": "2.0", "id": id, "error": e })),
                    None => send(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
                }
                if let Some(edit) = script.edit_after.as_ref().filter(|_| command) {
                    send(apply("edit-after".into(), edit));
                }
            }
        }
    }
}

/// Writes an executable shell script, its folder included. A child process
/// writes it: a file this process has open for writing is inherited by
/// whatever another test starts at that moment, and Linux refuses to run it
/// (`ETXTBSY`).
#[cfg(all(test, unix))]
pub(crate) fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let written = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "printf '#!/bin/sh\\n%s\\n' \"$1\" > \"$2\"",
            "sh",
            body,
        ])
        .arg(path)
        .status()
        .unwrap();
    assert!(written.success());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}
