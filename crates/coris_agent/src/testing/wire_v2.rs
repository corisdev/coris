//! The fake agent over protocol version 2 (`073` R11).
//!
//! The fake is written against version 1. This sits on its wire: when the
//! client asks for version 2 it turns each message into the other version's,
//! as JSON, so every script plays over both. It follows what the real
//! adapters send, not all that the version allows.

use std::collections::{HashMap, HashSet};

use super::StopTask;
use serde_json::{Value, json};

/// The method of a message that only version 2 has, from the fake to this
/// translation.
pub(super) const ONLY_V2: &str = "_fake/v2";

/// One connection's translation; the identity until the client asks for
/// version 2.
#[derive(Default)]
pub(super) struct WireV2 {
    on: bool,
    /// The client's requests not answered yet: id, method and session.
    asked: HashMap<String, (String, String)>,
    /// Sessions with a prompt not ended: its request id, until accepted.
    prompts: HashMap<String, Option<Value>>,
    /// Sessions the client was told run without a prompt.
    alone: HashSet<String>,
    /// Those of them in a turn of the script (`Step::SelfTurn`): it says when
    /// it ends, and a prompt waits until then.
    own: HashSet<String>,
    /// The mode's option and the others, as last sent.
    mode: Option<Value>,
    config: Vec<Value>,
    /// Ids for messages sent without one: the kind of the last chunk.
    last_chunk: HashMap<String, (String, u64)>,
    next: u64,
    /// Background commands the client was told it can stop, with their
    /// session.
    can_stop: HashSet<(String, String)>,
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn rename(value: &mut Value, from: &str, to: &str) {
    if let Some(map) = value.as_object_mut()
        && let Some(v) = map.remove(from)
    {
        map.insert(to.into(), v);
    }
}

fn update(session: &str, update: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "session/update",
            "params": { "sessionId": session, "update": update } })
}

impl WireV2 {
    /// A line of the client, for the fake.
    pub fn client_line(&mut self, line: String, only_v1: bool) -> String {
        let Ok(mut m) = serde_json::from_str::<Value>(&line) else {
            return line;
        };
        let method = text(&m, "method");
        if method == "initialize" && m["params"]["protocolVersion"] == 2 {
            if only_v1 {
                m["params"] = json!({ "protocolVersion": 1 });
                return m.to_string();
            }
            self.on = true;
        }
        if !self.on || method.is_empty() {
            return line;
        }
        let session = text(&m["params"], "sessionId");
        let mut to = method.clone();
        let p = &mut m["params"];
        match method.as_str() {
            "initialize" => {
                let mut caps = p["capabilities"].take();
                caps["session"]["cursors"] = json!({});
                caps["session"]["compaction"] = json!({});
                *p = json!({ "protocolVersion": 1, "clientCapabilities": {
                    "session": caps["session"], "elicitation": caps["elicitation"] } });
            }
            "session/resume" if p.get("replayFrom").is_some() => to = "session/load".into(),
            "auth/login" => to = "authenticate".into(),
            "auth/logout" => to = "logout".into(),
            "session/set_config_option" if p["configId"] == "mode" => {
                to = "session/set_mode".into();
                rename(p, "value", "modeId");
            }
            // A prompt during a turn joins it.
            "session/prompt" if self.prompts.contains_key(&session) => {
                to = "_session/steering".into();
            }
            "session/prompt" => {
                self.prompts.insert(session.clone(), Some(m["id"].clone()));
            }
            _ => {}
        }
        // An empty list is left out, which version 1 does not allow.
        if m["params"].get("cwd").is_some() && method != "session/list" {
            let servers = &mut m["params"]["mcpServers"];
            if servers.is_null() {
                *servers = json!([]);
            }
        }
        if let Some(servers) = m["params"]
            .get_mut("mcpServers")
            .and_then(Value::as_array_mut)
        {
            for server in servers {
                let lists: &[&str] = if server["type"] == "stdio" {
                    server.as_object_mut().expect("a server").remove("type");
                    &["args", "env"]
                } else if server["type"] == "acp" {
                    &[]
                } else {
                    &["headers"]
                };
                for list in lists {
                    if server[list].is_null() {
                        server[list] = json!([]);
                    }
                }
            }
        }
        if let Some(id) = m.get("id") {
            self.asked.insert(id.to_string(), (to.clone(), session));
        }
        m["method"] = to.into();
        m.to_string()
    }

    /// The client asks to stop a background task: what to record, and the
    /// answer.
    pub fn stop_task(&mut self, line: &str, how: StopTask) -> Option<(String, Vec<String>)> {
        let m = serde_json::from_str::<Value>(line).ok()?;
        let key = match text(&m, "method").as_str() {
            "terminal/cancel" => "terminalId",
            "tool_call/cancel" => "toolCallId",
            _ => return None,
        };
        let (session, task) = (text(&m["params"], "sessionId"), text(&m["params"], key));
        let taken = json!({ "jsonrpc": "2.0", "id": m["id"], "result": {} });
        let answer = match how {
            StopTask::NoAnswer => Vec::new(),
            StopTask::Refuses => vec![json!({ "jsonrpc": "2.0", "id": m["id"],
                "error": { "code": -32603, "message": "it is not mine" } })],
            StopTask::Silent => vec![taken],
            StopTask::Ends if key == "terminalId" => {
                let mut answer = vec![taken];
                answer.extend(self.task(&session, &json!({ "exit": { "id": task } })));
                answer
            }
            StopTask::Ends => vec![
                taken,
                update(
                    &session,
                    json!({ "sessionUpdate": "tool_call_update", "toolCallId": task,
                            "status": "cancelled" }),
                ),
            ],
        };
        let asked = format!("task/stop:{session}:{task}");
        Some((asked, answer.iter().map(Value::to_string).collect()))
    }

    /// A line of the fake, for the client.
    pub fn agent_line(&mut self, line: String) -> Vec<String> {
        let Ok(mut m) = serde_json::from_str::<Value>(&line) else {
            return vec![line];
        };
        if !self.on {
            let only_v2 = m["method"] == ONLY_V2;
            return (!only_v2).then_some(line).into_iter().collect();
        }
        let out = match text(&m, "method").as_str() {
            "" => self.answer(m),
            "session/update" => {
                let session = text(&m["params"], "sessionId");
                self.update(&session, m["params"]["update"].take())
            }
            "session/request_permission" => {
                let p = &mut m["params"];
                let session = text(p, "sessionId");
                let mut call = p["toolCall"].take();
                p.as_object_mut().expect("params").remove("toolCall");
                self.tool(&mut call);
                p["title"] = call["title"].clone();
                p["subject"] = json!({ "type": "tool_call", "toolCall": call });
                let mut out = self.accept(&session);
                out.push(m);
                out
            }
            ONLY_V2 => {
                let session = text(&m["params"], "sessionId");
                let message = &m["params"]["message"];
                match message.get("turn") {
                    Some(turn) => vec![self.own_turn(&session, turn)],
                    None => {
                        let mut out = self.accept(&session);
                        out.extend(self.task(&session, message));
                        out
                    }
                }
            }
            _ => vec![m],
        };
        out.iter().map(Value::to_string).collect()
    }

    /// A turn without a prompt begins, or ends for this reason.
    fn own_turn(&mut self, session: &str, turn: &Value) -> Value {
        let state = if turn == "begins" {
            self.alone.insert(session.to_owned());
            self.own.insert(session.to_owned());
            json!({ "sessionUpdate": "state_update", "state": "running" })
        } else {
            self.alone.remove(session);
            self.own.remove(session);
            json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": turn,
                    "usage": { "totalTokens": 5, "inputTokens": 3, "outputTokens": 2 } })
        };
        update(session, state)
    }

    /// Background work, as Claude Code reports it: a terminal has the id of
    /// its call, and can be stopped from when it is listed until it ends.
    fn task(&mut self, session: &str, message: &Value) -> Vec<Value> {
        use base64::Engine as _;
        let terminal = |id: &Value, mut fields: Value| {
            fields["sessionUpdate"] = "terminal_update".into();
            fields["terminalId"] = id.clone();
            update(session, fields)
        };
        if let Some(list) = message.get("background") {
            let ids = |key: &str| list[key].as_array().cloned().unwrap_or_default();
            let commands = ids("commands");
            let mut out: Vec<Value> = commands
                .iter()
                .filter(|id| self.can_stop.insert((session.to_owned(), id.to_string())))
                .map(|id| terminal(id, json!({ "capabilities": { "cancel": {} } })))
                .collect();
            let runs = self.prompts.contains_key(session) || self.alone.contains(session);
            let work: Vec<Value> = commands
                .iter()
                .map(|id| json!({ "type": "terminal", "terminalId": id }))
                .chain(
                    ids("calls")
                        .iter()
                        .map(|id| json!({ "type": "tool_call", "toolCallId": id })),
                )
                .chain(
                    ids("agents")
                        .iter()
                        .map(|id| json!({ "type": "subagent", "sessionId": id })),
                )
                .collect();
            let state = if runs { "running" } else { "idle" };
            out.push(update(
                session,
                json!({ "sessionUpdate": "state_update", "state": state, "background": work }),
            ));
            return out;
        }
        if let Some(output) = message.get("output") {
            let data = base64::engine::general_purpose::STANDARD.encode(text(output, "text"));
            return vec![if output["replace"] == true {
                terminal(&output["id"], json!({ "output": { "data": data } }))
            } else {
                update(
                    session,
                    json!({ "sessionUpdate": "terminal_output_chunk",
                            "terminalId": output["id"], "data": data }),
                )
            }];
        }
        let exit = &message["exit"];
        let mut status = json!({});
        if !exit["code"].is_null() {
            status["exitCode"] = exit["code"].clone();
        }
        vec![terminal(
            &exit["id"],
            json!({ "exitStatus": status, "capabilities": null }),
        )]
    }

    /// The prompt is taken: its answer, then the session runs.
    fn accept(&mut self, session: &str) -> Vec<Value> {
        if self.own.contains(session) {
            return Vec::new();
        }
        let Some(id) = self.prompts.get_mut(session).and_then(Option::take) else {
            return Vec::new();
        };
        self.next += 1;
        vec![
            json!({ "jsonrpc": "2.0", "id": id,
                    "result": { "messageId": format!("prompt-{}", self.next) } }),
            update(
                session,
                json!({ "sessionUpdate": "state_update", "state": "running" }),
            ),
        ]
    }

    fn answer(&mut self, mut m: Value) -> Vec<Value> {
        let Some((method, session)) = self.asked.remove(&m["id"].to_string()) else {
            return vec![m];
        };
        if method == "session/prompt" {
            return self.prompt_ended(&session, m);
        }
        let Some(r) = m.get_mut("result") else {
            return vec![m];
        };
        match method.as_str() {
            // A version the script makes up goes out as it is.
            "initialize" if r["protocolVersion"] == 1 => {
                let caps = r["agentCapabilities"].take();
                let some = |on: bool| if on { json!({}) } else { Value::Null };
                let prompt = &caps["promptCapabilities"];
                let on = |v: &Value| some(v.as_bool() == Some(true));
                let mut methods = r["authMethods"].take();
                for method in methods.as_array_mut().into_iter().flatten() {
                    rename(method, "id", "methodId");
                    if method["type"].is_null() {
                        method["type"] = "agent".into();
                    }
                }
                *r = json!({
                    "protocolVersion": 2,
                    "info": { "name": "fake", "version": "0" },
                    "capabilities": {
                        "session": {
                            "prompt": { "image": on(&prompt["image"]),
                                        "embeddedContext": on(&prompt["embeddedContext"]) },
                            "mcp": { "stdio": {}, "http": on(&caps["mcpCapabilities"]["http"]),
                                     "acp": on(&caps["mcpCapabilities"]["acp"]) },
                            "fork": caps["sessionCapabilities"]["fork"],
                            "delete": caps["sessionCapabilities"]["delete"],
                            "additionalDirectories":
                                caps["sessionCapabilities"]["additionalDirectories"],
                        },
                        "quota": caps["quota"],
                        "auth": { "status": caps["auth"]["status"] },
                    },
                    "authMethods": methods,
                    "_meta": r["_meta"],
                });
            }
            "session/new" | "session/load" | "session/resume" | "session/fork" => {
                self.read_modes(r["modes"].take());
                self.read_config(r["configOptions"].take());
                r.as_object_mut().expect("a result").remove("modes");
                r["configOptions"] = self.options();
                if method == "session/load" {
                    self.last_chunk.clear();
                    let done = update(&session, json!({ "sessionUpdate": "replay_complete" }));
                    return vec![done, m];
                }
            }
            "session/set_config_option" => {
                self.read_config(r["configOptions"].take());
                r["configOptions"] = self.options();
            }
            "session/set_mode" => *r = json!({ "configOptions": self.options() }),
            "_session/steering" => *r = json!({ "messageId": "steer" }),
            _ => {}
        }
        vec![m]
    }

    fn prompt_ended(&mut self, session: &str, m: Value) -> Vec<Value> {
        let waiting = self.prompts.get(session).is_some_and(Option::is_some);
        let error = m.get("error").cloned();
        if waiting && error.is_some() {
            self.prompts.remove(session);
            return vec![m];
        }
        let mut out = self.accept(session);
        self.prompts.remove(session);
        let mut idle = json!({ "sessionUpdate": "state_update", "state": "idle" });
        match error {
            Some(error) => {
                idle["stopReason"] = "error".into();
                idle["error"] = error;
            }
            None => {
                idle["stopReason"] = m["result"]["stopReason"].clone();
                if let Some(usage) = m["result"].get("usage") {
                    idle["usage"] = usage.clone();
                }
            }
        }
        out.push(update(session, idle));
        out
    }

    fn read_modes(&mut self, modes: Value) {
        if let Some(available) = modes["availableModes"].as_array() {
            let options: Vec<Value> = available
                .iter()
                .map(|m| json!({ "value": m["id"], "name": m["name"] }))
                .collect();
            self.mode = Some(json!({
                "configId": "mode", "name": "Mode", "category": "mode", "type": "select",
                "currentValue": modes["currentModeId"], "options": options,
            }));
        }
    }

    fn read_config(&mut self, options: Value) {
        if let Value::Array(mut list) = options {
            for option in &mut list {
                rename(option, "id", "configId");
            }
            self.config = list;
        }
    }

    fn options(&self) -> Value {
        self.mode.iter().chain(&self.config).cloned().collect()
    }

    fn update(&mut self, session: &str, mut u: Value) -> Vec<Value> {
        let kind = text(&u, "sessionUpdate");
        let mut out = Vec::new();
        let content = matches!(
            kind.as_str(),
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" | "tool_call"
        );
        if self.prompts.contains_key(session) {
            out.extend(self.accept(session));
        } else if content
            && !self.asked.values().any(|(m, s)| m == "session/load" && s == session)
            // A child session's work is its own.
            && !u["_meta"]["claudeCode"].is_object()
            && self.config_known(session)
            && self.alone.insert(session.to_owned())
            && kind != "user_message_chunk"
        {
            out.push(update(
                session,
                json!({ "sessionUpdate": "state_update", "state": "running" }),
            ));
        }
        match kind.as_str() {
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                if u.get("messageId").is_none_or(Value::is_null) {
                    self.next += 1;
                    let next = self.next;
                    let last = self
                        .last_chunk
                        .entry(session.to_owned())
                        .or_insert_with(|| (kind.clone(), next));
                    if last.0 != kind {
                        *last = (kind.clone(), next);
                    }
                    u["messageId"] = format!("auto-{}", last.1).into();
                } else {
                    self.last_chunk.remove(session);
                }
            }
            "tool_call" | "tool_call_update" => {
                self.last_chunk.remove(session);
                self.tool(&mut u);
                u["sessionUpdate"] = "tool_call_update".into();
            }
            "plan" => {
                u = json!({ "sessionUpdate": "plan_update",
                    "plan": { "type": "items", "planId": "plan", "entries": u["entries"] } });
            }
            "current_mode_update" => {
                if let Some(mode) = &mut self.mode {
                    mode["currentValue"] = u["currentModeId"].clone();
                }
                u = json!({ "sessionUpdate": "config_option_update",
                            "configOptions": self.options() });
            }
            "config_option_update" => {
                self.read_config(u["configOptions"].take());
                u["configOptions"] = self.options();
            }
            "available_commands_update" => {
                let list = u["availableCommands"].as_array_mut();
                for command in list.into_iter().flatten() {
                    command["type"] = "command".into();
                    if command["input"].is_object() {
                        command["input"]["type"] = "text".into();
                    }
                }
            }
            _ => {}
        }
        out.push(update(session, u));
        // A user's message comes before the work it starts.
        if kind == "user_message_chunk" && self.alone.contains(session) {
            out.push(update(
                session,
                json!({ "sessionUpdate": "state_update", "state": "running" }),
            ));
        }
        if kind == "usage_update" && !self.own.contains(session) && self.alone.remove(session) {
            out.push(update(
                session,
                json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn" }),
            ));
        }
        out
    }

    /// Sessions of the script, not the children it plays on (`Step::On`).
    fn config_known(&self, session: &str) -> bool {
        session.starts_with("fake-")
    }

    fn tool(&mut self, call: &mut Value) {
        // Only the `name` of the first message says that a call hands over
        // findings (`087`).
        if call["_meta"]["claudeCode"]["toolName"] == "ReportFindings"
            && let Some(code) = call["_meta"]["claudeCode"].as_object_mut()
        {
            code.remove("toolName");
        }
        let content = call.get_mut("content").and_then(Value::as_array_mut);
        for part in content.into_iter().flatten() {
            if part["type"] == "diff" {
                let lines = |t: &Value| -> Vec<String> {
                    t.as_str()
                        .unwrap_or("")
                        .lines()
                        .map(str::to_owned)
                        .collect()
                };
                let (old, new) = (lines(&part["oldText"]), lines(&part["newText"]));
                let added = part["oldText"].is_null();
                let mut patch = format!(
                    "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,{} +1,{} @@\n",
                    old.len(),
                    new.len()
                );
                for (sign, list) in [('-', &old), ('+', &new)] {
                    for line in list {
                        patch.push(sign);
                        patch.push_str(line);
                        patch.push('\n');
                    }
                }
                *part = json!({ "type": "diff",
                    "changes": [{ "operation": if added { "add" } else { "modify" },
                                  "path": part["path"] }],
                    "patch": { "format": "git_patch", "text": patch } });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_line(wire: &mut WireV2, line: Value, only_v1: bool) -> Value {
        serde_json::from_str(&wire.client_line(line.to_string(), only_v1)).unwrap()
    }

    fn agent_line(wire: &mut WireV2, line: Value) -> Vec<Value> {
        let lines = wire.agent_line(line.to_string());
        lines
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn initialize(version: u16) -> Value {
        json!({ "id": 0, "method": "initialize",
                "params": { "protocolVersion": version, "capabilities": {} } })
    }

    #[test]
    fn version_1_goes_through_untouched() {
        for (asked, only_v1) in [(1, false), (2, true)] {
            let mut wire = WireV2::default();
            let to = client_line(&mut wire, initialize(asked), only_v1);
            assert_eq!(to["params"]["protocolVersion"], 1);
            let prompt = json!({ "id": 1, "method": "session/prompt",
                                 "params": { "sessionId": "fake-1", "prompt": [] } });
            assert_eq!(client_line(&mut wire, prompt.clone(), only_v1), prompt);
            let end = json!({ "id": 1, "result": { "stopReason": "end_turn" } });
            assert_eq!(agent_line(&mut wire, end.clone()), [end]);
        }
    }

    #[test]
    fn a_prompt_is_taken_then_runs_then_goes_idle() {
        let mut wire = WireV2::default();
        client_line(&mut wire, initialize(2), false);
        let prompt = json!({ "id": 1, "method": "session/prompt",
                             "params": { "sessionId": "fake-1", "prompt": [] } });
        client_line(&mut wire, prompt, false);
        let end = json!({ "id": 1, "result": { "stopReason": "end_turn" } });
        let lines = agent_line(&mut wire, end);
        assert_eq!(lines.len(), 3);
        assert!(lines[0]["result"]["messageId"].is_string());
        let update = |n: usize| &lines[n]["params"]["update"];
        assert_eq!(update(1)["state"], "running");
        assert_eq!(
            (&update(2)["state"], &update(2)["stopReason"]),
            (&json!("idle"), &json!("end_turn"))
        );
    }
}
