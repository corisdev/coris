//! Plays a recorded conversation back (`073` R11): the agent's side of the
//! files in `tests/fixtures/acp`, each part once the client has said what it
//! had said by then.

use std::collections::HashMap;
use std::io::{BufRead as _, Write as _};
use std::path::Path;

use serde_json::Value;

/// Serves the recording over this process's stdin and stdout.
pub fn replay_stdio(path: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path)?;
    let mut client = std::io::stdin().lock().lines();
    let mut stdout = std::io::stdout();
    // What the client said that the recording has not come to.
    let mut early: Vec<Value> = Vec::new();
    // Ids of the client's requests, recorded and now.
    let mut ids: HashMap<String, Value> = HashMap::new();
    for line in text.lines() {
        let entry: Value = serde_json::from_str(line)?;
        let recorded = &entry["message"];
        if entry["from"] == "client" {
            let same = |m: &Value| match recorded.get("method") {
                Some(method) => m.get("method") == Some(method),
                None => m.get("method").is_none() && m.get("id") == recorded.get("id"),
            };
            let said = loop {
                if let Some(ix) = early.iter().position(same) {
                    break early.remove(ix);
                }
                let Some(line) = client.next() else {
                    return Ok(());
                };
                early.push(serde_json::from_str(&line?)?);
            };
            if let (Some(was), Some(is)) = (recorded.get("id"), said.get("id")) {
                ids.insert(was.to_string(), is.clone());
            }
            continue;
        }
        let mut message = recorded.clone();
        if message.get("method").is_none()
            && let Some(id) = ids.get(&message["id"].to_string())
        {
            message["id"] = id.clone();
        }
        writeln!(stdout, "{message}")?;
        stdout.flush()?;
    }
    // The agent stays until the client goes.
    client.for_each(drop);
    Ok(())
}
