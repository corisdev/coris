//! Coris's own MCP server (`089`): what it answers over the connection the
//! agent already has. The calls of its tools go on to the driver.

use std::hash::{BuildHasher as _, Hasher as _, RandomState};

use serde_json::{Value, json};

use crate::between::{SERVER, tools};

/// The version of MCP it speaks: requests without a session.
const VERSION: &str = "2026-07-28";
/// The method that calls a tool.
pub(crate) const CALL: &str = "tools/call";

/// An MCP error: its code and message.
pub(crate) type Fault = (i32, String);

/// A name for the server in one session, which nobody else can guess: it
/// says whose call it is (FR-005).
pub(crate) fn new_id() -> String {
    let part = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", part(), part())
}

/// The answer to every request but [`CALL`].
pub(crate) fn answer(method: &str) -> Result<Value, Fault> {
    match method {
        "server/discover" => Ok(json!({
            "resultType": "complete",
            "supportedVersions": [VERSION],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
            "ttlMs": 0,
            "cacheScope": "private",
        })),
        "tools/list" => {
            let tools: Vec<Value> = tools()
                .into_iter()
                .map(|t| {
                    json!({ "name": t.name, "description": t.description, "inputSchema": t.input })
                })
                .collect();
            Ok(json!({
                "resultType": "complete",
                "tools": tools,
                "ttlMs": 0,
                "cacheScope": "private",
            }))
        }
        _ => Err((-32601, format!("Unknown method: {method}"))),
    }
}

/// What is sent at once for a call: it is being looked at.
pub(crate) fn waits() -> serde_json::Map<String, Value> {
    let mut params = serde_json::Map::new();
    params.insert("level".into(), "info".into());
    params.insert("logger".into(), SERVER.into());
    params.insert("data".into(), "Waiting for the user".into());
    params
}

/// A server nobody was given, or no longer.
pub(crate) fn unknown_server() -> Fault {
    (-32602, "Unknown server".into())
}

/// The answer to [`CALL`].
pub(crate) fn told(text: &str, error: bool) -> Value {
    json!({
        "resultType": "complete",
        "content": [{ "type": "text", "text": text }],
        "isError": error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_answers_what_an_agent_asks_before_it_calls() {
        let discovered = answer("server/discover").unwrap();
        assert_eq!(discovered["supportedVersions"], json!([VERSION]));
        assert_eq!(discovered["serverInfo"]["name"], "coris");
        let listed = answer("tools/list").unwrap();
        let names: Vec<&str> = (listed["tools"].as_array().unwrap().iter())
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 7);
        assert!(names.iter().all(|n| crate::between::is_tool(n)));
        assert!(
            (listed["tools"].as_array().unwrap().iter())
                .all(|t| t["inputSchema"]["type"] == "object")
        );
        assert_eq!(answer("prompts/list").unwrap_err().0, -32601);
    }

    #[test]
    fn no_two_sessions_get_one_id() {
        let ids: std::collections::BTreeSet<String> = (0..100).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 100);
        assert!(ids.iter().all(|id| id.len() == 32));
    }
}
