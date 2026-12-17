//! A fake stdio MCP server for the probe's tests (`051` T001).
//!
//! ```text
//! coris-fake-mcp-server [normal|exit|silent|garbage|env]
//! ```
//!
//! Every mode first writes `started in <cwd>` to stderr. `normal` answers
//! `initialize` and `tools/list` in two pages; `exit` fails with a line on
//! stderr; `silent` never answers; `garbage` writes a line that is not
//! JSON-RPC; `env` writes each `MCP_*` variable to stderr, then answers.

use std::io::{BufRead as _, Write as _};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "normal".into());
    let cwd = std::env::current_dir().unwrap_or_default();
    eprintln!("started in {}", cwd.display());
    match mode.as_str() {
        "exit" => {
            eprintln!("Error: DATABASE_URL is not set");
            std::process::exit(1);
        }
        "silent" => loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        },
        "garbage" => {
            println!("hello from a server that is not MCP");
            std::thread::sleep(std::time::Duration::from_secs(5));
            return;
        }
        "env" => {
            for (k, v) in std::env::vars().filter(|(k, _)| k.starts_with("MCP_")) {
                eprintln!("{k}={v}");
            }
        }
        _ => {}
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(id) = message.get("id").cloned() else {
            continue; // a notification
        };
        let result = match message["method"].as_str().unwrap_or_default() {
            "initialize" => serde_json::json!({
                "protocolVersion": "2025-06-18",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "fake", "version": "1.0.0" }
            }),
            "tools/list" if message["params"]["cursor"] == "2" => serde_json::json!({
                "tools": [{ "name": "delete", "description": "Delete a thing" }]
            }),
            "tools/list" => serde_json::json!({
                "tools": [
                    { "name": "echo", "description": "Echo the input" },
                    { "name": "add", "description": "Add two numbers" }
                ],
                "nextCursor": "2"
            }),
            _ => {
                let error = serde_json::json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32601, "message": "method not found" }
                });
                let _ = writeln!(stdout, "{error}");
                continue;
            }
        };
        let answer = serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result });
        let _ = writeln!(stdout, "{answer}");
        let _ = stdout.flush();
    }
}
