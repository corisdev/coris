//! Version 2 against the JSON the adapters send (`073`, `acp-v2.md`).

use std::sync::mpsc as std_mpsc;

use futures::StreamExt as _;
use serde_json::{Value, json};

use super::*;
use crate::{ToolKind, mcp};

/// Runs `main` on a connection whose agent answers each request with
/// `answer` (its result, or `Err` with an error), and may send more first.
/// Gives back what `main` returned and every line Coris sent.
fn talk<R: Send + 'static>(
    answer: impl Fn(&Value) -> (Vec<Value>, Option<Result<Value, Value>>) + Send + 'static,
    main: impl AsyncFnOnce(Conn, mpsc::UnboundedReceiver<Incoming>) -> R + Send + 'static,
) -> (R, Vec<Value>) {
    let (outgoing, mut sent) = mpsc::unbounded::<String>();
    let (replies, incoming) = mpsc::unbounded();
    let (log, logged) = std_mpsc::channel();
    std::thread::spawn(move || {
        while let Some(line) = futures::executor::block_on(sent.next()) {
            let line: Value = serde_json::from_str(&line).unwrap();
            let _ = log.send(line.clone());
            let (before, result) = answer(&line);
            let result = result
                .filter(|_| line.get("id").is_some())
                .map(|r| match r {
                    Ok(r) => json!({ "jsonrpc": "2.0", "id": line["id"], "result": r }),
                    Err(e) => json!({ "jsonrpc": "2.0", "id": line["id"], "error": e }),
                });
            for message in before.into_iter().chain(result) {
                let _ = replies.unbounded_send(Ok(message.to_string()));
            }
        }
    });
    let (tx, rx) = mpsc::unbounded();
    let pipes = Pipes { outgoing, incoming };
    let r = futures::executor::block_on(connect(pipes, tx, async move |c| main(c, rx).await));
    (r.unwrap(), logged.iter().collect())
}

/// [`talk`] once the agent is initialized, which is not among the lines.
fn ready<R: Send + 'static>(
    answer: impl Fn(&Value) -> (Vec<Value>, Option<Result<Value, Value>>) + Send + 'static,
    main: impl AsyncFnOnce(Conn, mpsc::UnboundedReceiver<Incoming>) -> R + Send + 'static,
) -> (R, Vec<Value>) {
    let (r, mut sent) = talk(
        move |line| {
            if line["method"] == "initialize" {
                let result = json!({ "protocolVersion": 2, "capabilities": {},
                                     "info": { "name": "a", "version": "1" } });
                return (Vec::new(), Some(Ok(result)));
            }
            answer(line)
        },
        async move |c, rx| {
            c.initialize(false).await.unwrap();
            main(c, rx).await
        },
    );
    sent.remove(0);
    (r, sent)
}

fn update_line(session: &str, update: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "session/update",
            "params": { "sessionId": session, "update": update } })
}

fn state(state: &str) -> Value {
    json!({ "sessionUpdate": "state_update", "state": state })
}

fn idle(reason: &str) -> Value {
    json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": reason })
}

fn message(kind: &str, id: &str, text: &str) -> Value {
    json!({ "sessionUpdate": kind, "messageId": id, "content": [{ "type": "text", "text": text }] })
}

fn feed(session: &mut Session, update: Value) -> Vec<AgentUpdate> {
    session.update(serde_json::from_value(update).unwrap())
}

/// The only update, as a conversation's.
fn conversation(mut updates: Vec<AgentUpdate>) -> Update {
    assert_eq!(updates.len(), 1, "{updates:?}");
    match updates.remove(0) {
        AgentUpdate::Conversation(update) => update,
        other => panic!("{other:?}"),
    }
}

fn call(updates: Vec<AgentUpdate>) -> ToolCallFields {
    match conversation(updates) {
        Update::ToolCallUpdate(fields) => fields,
        other => panic!("{other:?}"),
    }
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn mode_config() -> Value {
    json!([
        { "configId": "mode", "name": "Mode", "category": "mode", "type": "select",
          "currentValue": "default", "options": [
            { "value": "bypassPermissions", "name": "Bypass" },
            { "value": "default", "name": "Ask" }] },
        { "configId": "model", "name": "Model", "category": "model", "type": "select",
          "currentValue": "big", "options": [
            { "groupId": "g", "name": "All", "options": [{ "value": "big", "name": "Big" }] }] },
    ])
}

#[test]
fn initialize_announces_no_other_client_and_reads_what_the_agent_can() {
    let ((v2, v1), sent) = talk(
        |r| {
            let result = json!({
                "protocolVersion": 2, "info": { "name": "a", "version": "1" },
                "capabilities": { "session": { "prompt": { "image": {} }, "fork": {},
                                               "mcp": { "http": {} } } },
                "authMethods": [
                    { "type": "agent", "methodId": "k", "name": "Key" },
                    { "type": "terminal", "methodId": "t", "name": "Login", "args": ["/login"] }],
            });
            (
                Vec::new(),
                (r["method"] == "initialize").then_some(Ok(result)),
            )
        },
        async |c, _rx| (c.initialize(true).await, c.initialize(false).await),
    );
    let Ok(Initialized::Ready(info)) = v2 else {
        panic!("{v2:?}")
    };
    assert!(v1.is_ok());
    assert!(info.reports_turns && info.steering && info.close && info.load_session);
    assert!(info.prompt.image && !info.prompt.embedded_context);
    assert!(info.fork && !info.delete && info.mcp_http && !info.mcp_sse && !info.quota);
    assert_eq!(info.login_methods[0].id, "k");
    assert_eq!(
        info.login_methods[1].terminal_args.as_deref(),
        Some(&["/login".to_owned()][..])
    );
    let params = &sent[0]["params"];
    assert_eq!(params["protocolVersion"], 2);
    let caps = &params["capabilities"];
    assert!(caps["session"]["rewind"].is_object());
    assert!(caps["session"]["promptSuggestions"].is_object());
    assert!(caps["elicitation"]["form"].is_object() && caps["elicitation"]["url"].is_object());
    assert!(caps["auth"]["terminal"].is_object());
    assert!(!sent.iter().any(|l| l.to_string().contains("jetbrains")));
    assert!(sent[1]["params"]["capabilities"]["session"]["promptSuggestions"].is_null());
}

#[test]
fn an_answer_of_version_1_asks_for_another_connection() {
    let answer = |version: u16| {
        let (outcome, _) = talk(
            move |_| {
                let r = json!({ "protocolVersion": version, "agentCapabilities": {}, "authMethods": [] });
                (Vec::new(), Some(Ok(r)))
            },
            async |c, _rx| c.initialize(false).await,
        );
        outcome
    };
    assert!(matches!(answer(1), Ok(Initialized::OnlyV1)));
    assert!(matches!(answer(3), Err(AgentError::UnsupportedProtocol(_))));
}

/// Each request as the agent gets it.
#[test]
fn the_requests() {
    let launch = McpLaunch {
        servers: vec![
            mcp::LaunchServer {
                name: "gh".into(),
                launch: Launch::Stdio {
                    command: "/bin/gh".into(),
                    args: vec!["serve".into()],
                    env: vec![("A".into(), "b".into())],
                },
            },
            mcp::LaunchServer {
                name: "old".into(),
                launch: Launch::Sse {
                    url: "https://x".into(),
                    headers: Vec::new(),
                },
            },
        ],
        tools_off: vec![("gh".into(), "drop".into())],
        ..McpLaunch::default()
    };
    let (opened, sent) = ready(
        |r| {
            let result = match r["method"].as_str().unwrap() {
                "session/new" => json!({ "sessionId": "s", "configOptions": mode_config() }),
                "session/fork" => json!({ "sessionId": "f" }),
                "session/set_config_option" => json!({ "configOptions": mode_config() }),
                "session/list" if r["params"]["cursor"].is_null() => json!({
                    "sessions": [{ "sessionId": "a", "cwd": "/w", "title": "A",
                                   "updatedAt": "1970-01-01T00:00:01Z" }], "nextCursor": "n" }),
                "session/list" => json!({ "sessions": [{ "sessionId": "b", "cwd": "/w" }] }),
                _ => json!({}),
            };
            (Vec::new(), Some(Ok(result)))
        },
        async move |c, _rx| {
            let cwd = || PathBuf::from("/w");
            let at = || Workdirs {
                cwd: cwd(),
                folders: vec!["/web".into()],
            };
            let opened = c.new_session(at(), &launch, false).await.unwrap();
            let none = McpLaunch::default();
            c.load_session("s".into(), at(), &none, true).await.unwrap();
            c.resume_session("s".into(), at(), &none, true)
                .await
                .unwrap();
            let fork = c.fork_session(
                "s".into(),
                Some("k".into()),
                at(),
                Some("plan".into()),
                &none,
                true,
            );
            fork.await.unwrap();
            c.rewind("s", "k".into()).await.unwrap();
            assert_eq!(c.list_sessions(cwd()).await.unwrap().len(), 2);
            c.set_mode("s", "default".into()).await.unwrap();
            let config = c
                .set_config("s", "model".into(), "big".into(), false)
                .await
                .unwrap();
            assert_eq!(config.len(), 1, "the mode is not among them");
            c.authenticate("k".into()).await.unwrap();
            c.cancel("s");
            c.close_and_delete("s".into(), true, true).await;
            opened
        },
    );
    let modes = opened.modes.unwrap();
    assert_eq!(modes.current.as_deref(), Some("default"));
    assert_eq!(modes.available.last().unwrap().id, "bypassPermissions");
    let config = opened.config.unwrap();
    assert_eq!((config.len(), &*config[0].id), (1, "model"));
    assert_eq!(config[0].values[0].value, "big");

    let of = |method: &str| -> Vec<&Value> {
        sent.iter()
            .filter(|l| l["method"] == method)
            .map(|l| &l["params"])
            .collect()
    };
    let new = of("session/new")[0];
    assert_eq!(new["mcpServers"].as_array().unwrap().len(), 1, "no SSE");
    assert_eq!(new["mcpServers"][0]["type"], "stdio");
    let options = &new["_meta"]["claudeCode"]["options"];
    assert_eq!(
        options["disallowedTools"],
        json!(["mcp__gh__drop", "ListAgents"])
    );
    assert_eq!(options["promptSuggestions"], false);
    assert!(new["_meta"]["claudeCode"]["emitRawSDKMessages"].is_null());
    let resumed = of("session/resume");
    assert_eq!(resumed[0]["replayFrom"], json!({ "type": "start" }));
    assert!(resumed[1].get("replayFrom").is_none());
    assert_eq!(of("session/fork")[0]["cursorId"], "k");
    // Every open request says the whole list of folders (`085`).
    for open in ["session/new", "session/resume", "session/fork"] {
        for params in of(open) {
            assert_eq!(params["additionalDirectories"], json!(["/web"]), "{open}");
        }
    }
    let set = of("session/set_config_option");
    assert_eq!(
        (&set[0]["sessionId"], &set[0]["value"]),
        (&json!("f"), &json!("plan"))
    );
    assert_eq!(
        (&set[1]["configId"], &set[1]["value"]),
        (&json!("mode"), &json!("default"))
    );
    assert_eq!(of("session/rewind")[0]["cursorId"], "k");
    assert_eq!(of("session/list")[1]["cursor"], "n");
    assert_eq!(of("auth/login")[0]["methodId"], "k");
    assert_eq!(of("session/cancel")[0]["sessionId"], "s");
    assert_eq!(
        (of("session/close").len(), of("session/delete").len()),
        (1, 1)
    );
}

/// The answer to the prompt is not its end; the `idle` with a reason is.
#[test]
fn a_prompt_ends_at_the_idle_with_a_reason() {
    let (end, _) = ready(
        |_| {
            let mut last = idle("end_turn");
            last["usage"] = json!({ "totalTokens": 9, "inputTokens": 7, "outputTokens": 2 });
            let before = [
                // Not of this prompt: it has not been taken yet.
                idle("cancelled"),
                message("user_message", "u", "go"),
                state("running"),
                state("idle"),
                state("running"),
                last,
                idle("cancelled"),
            ];
            let before = before.into_iter().map(|u| update_line("s", u)).collect();
            (before, Some(Ok(json!({ "messageId": "u" }))))
        },
        async |c, _rx| c.prompt("s", vec![PromptPart::Text("go".into())]).await,
    );
    let end = end.unwrap();
    assert_eq!(end.stop, StopReason::EndTurn);
    let tokens = end.tokens.unwrap();
    assert_eq!((tokens.input, tokens.output), (7, 2));
}

#[test]
fn a_prompt_that_fails() {
    // Refused.
    let refuse = |_: &Value| {
        (
            Vec::new(),
            Some(Err(json!({ "code": -32000, "message": "Log in" }))),
        )
    };
    let prompt = async |c: Conn, _rx| c.prompt("s", Vec::new()).await;
    assert!(ready(refuse, prompt).0.unwrap_err().is_auth_required());
    // Taken, then failed: the state's error.
    let fail = |_: &Value| {
        let mut end = idle("error");
        end["error"] = json!({ "code": -32000, "message": "Log in" });
        let lines = vec![
            update_line("s", message("user_message", "u", "go")),
            update_line("s", state("running")),
            update_line("s", end),
        ];
        (lines, Some(Ok(json!({ "messageId": "u" }))))
    };
    let error = ready(fail, prompt).0.unwrap_err();
    assert!(error.is_auth_required() && !error.closed);
}

/// A message during a turn is a prompt that ends nothing; with no turn the
/// driver has to send it as one.
#[test]
fn a_steer_is_a_prompt_into_the_running_turn() {
    let (answers, sent) = ready(
        |r| {
            let text = &r["params"]["prompt"][0]["text"];
            let before = match text.as_str() {
                Some("go") => vec![state("running")],
                _ => vec![message("user_message", "u2", "also"), idle("end_turn")],
            };
            let before = before.into_iter().map(|u| update_line("s", u)).collect();
            (before, Some(Ok(json!({ "messageId": "m" }))))
        },
        async |c, mut rx| {
            let text = |t: &str| vec![PromptPart::Text(t.into())];
            let idle = c.steer("s", text("early")).await.unwrap();
            let prompt = c.prompt("s", text("go"));
            while !c.with("s", |s| s.running) {
                let _ = crate::sleep(std::time::Duration::from_millis(5)).await;
            }
            let steered = c.steer("s", text("also")).await.unwrap();
            let end = prompt.await.unwrap();
            let heard = rx.next().await.is_some();
            (idle, steered, end.stop, heard)
        },
    );
    assert_eq!(
        answers,
        (
            Steered::PromptRequired,
            Steered::Injected,
            StopReason::EndTurn,
            true
        )
    );
    assert_eq!(sent.len(), 2);
}

/// The driver learns it from the connection, not from the prompt.
#[test]
fn an_agent_that_goes_away_during_a_prompt_closes_the_connection() {
    let (outgoing, mut sent) = mpsc::unbounded::<String>();
    let (replies, incoming) = mpsc::unbounded::<std::io::Result<String>>();
    let (tx, _rx) = mpsc::unbounded();
    std::thread::spawn(move || {
        for result in [
            json!({ "protocolVersion": 2, "capabilities": {},
                    "info": { "name": "a", "version": "1" } }),
            json!({ "messageId": "u" }),
        ] {
            let line = futures::executor::block_on(sent.next()).unwrap();
            let id = &serde_json::from_str::<Value>(&line).unwrap()["id"];
            let answer = json!({ "jsonrpc": "2.0", "id": id, "result": result });
            replies.unbounded_send(Ok(answer.to_string())).unwrap();
        }
    });
    let pipes = Pipes { outgoing, incoming };
    let ended = futures::executor::block_on(connect(pipes, tx, async |c: Conn| {
        c.initialize(false).await.unwrap();
        futures::select! {
            r = c.prompt("s", Vec::new()).fuse() => r.is_err_and(|e| e.closed),
            () = c.closed().fuse() => true,
        }
    }));
    assert!(ended.is_ok_and(|closed| closed));
}

/// `running` without a prompt of Coris is a turn of its own.
#[test]
fn a_turn_that_is_not_coriss() {
    let mut s = Session::default();
    let started = |u: &[AgentUpdate]| match u {
        [AgentUpdate::Turn(TurnChange::Started { by_user })] => Some(*by_user),
        _ => None,
    };
    let ended = |u: &[AgentUpdate]| matches!(u, [AgentUpdate::Turn(TurnChange::Ended(Ok(_)))]);
    assert_eq!(started(&feed(&mut s, state("running"))), Some(false));
    // Repeated, as when the background changes.
    assert!(feed(&mut s, state("running")).is_empty());
    assert!(feed(&mut s, state("requires_action")).is_empty());
    assert!(ended(&feed(&mut s, idle("end_turn"))));
    assert!(feed(&mut s, state("idle")).is_empty());
    // Another client's message first.
    assert_eq!(feed(&mut s, message("user_message", "u", "hi")).len(), 1);
    assert_eq!(started(&feed(&mut s, state("running"))), Some(true));
    assert!(ended(&feed(&mut s, state("idle"))));
    // What comes late opens nothing.
    assert_eq!(feed(&mut s, message("agent_message", "a", "late")).len(), 1);
    assert_eq!(started(&feed(&mut s, state("running"))), Some(false));
}

/// A prompt sent just as the agent goes on by itself: it is not taken yet,
/// so the end of that work is not its end, and what runs next is its own.
#[test]
fn a_prompt_sent_as_the_agent_goes_on_by_itself() {
    let (end, _) = ready(
        |_| {
            let updates = [
                state("running"),
                message("agent_message", "a", "the build failed"),
                idle("cancelled"),
                message("user_message", "u", "go"),
                state("running"),
                idle("end_turn"),
            ];
            let updates = updates.into_iter().map(|u| update_line("s", u)).collect();
            (updates, Some(Ok(json!({ "messageId": "u" }))))
        },
        async |c, _rx| c.prompt("s", vec![PromptPart::Text("go".into())]).await,
    );
    assert_eq!(end.unwrap().stop, StopReason::EndTurn);
}

/// A message sent into a turn that was over by then is in the transcript.
#[test]
fn a_late_steer_is_not_shown_twice() {
    let mut s = Session {
        steers: 1,
        ..Session::default()
    };
    assert!(feed(&mut s, message("user_message", "u", "also")).is_empty());
    s.steers = 0;
    assert_eq!(feed(&mut s, message("user_message", "v", "new")).len(), 1);
}

#[test]
fn messages_come_whole_or_in_chunks_but_once() {
    let mut s = Session::default();
    let chunk = |text: &str| {
        json!({ "sessionUpdate": "agent_message_chunk", "messageId": "a",
                "content": { "type": "text", "text": text } })
    };
    // Announced empty, then in chunks, then whole.
    let empty = json!({ "sessionUpdate": "agent_message", "messageId": "a", "content": [] });
    assert!(feed(&mut s, empty).is_empty());
    let first = conversation(feed(&mut s, chunk("He")));
    assert!(matches!(first, Update::AgentChunk { text, message_id }
        if text == "He" && message_id.as_deref() == Some("a")));
    assert_eq!(feed(&mut s, chunk("llo")).len(), 1);
    assert!(feed(&mut s, message("agent_message", "a", "Hello")).is_empty());
    let thought = conversation(feed(&mut s, message("agent_thought", "t", "hm")));
    assert!(matches!(thought, Update::ThoughtChunk { text, .. } if text == "hm"));
    let user = conversation(feed(&mut s, message("user_message", "u", "hi")));
    assert!(matches!(user, Update::UserChunk { text, .. } if text == "hi"));
}

#[test]
fn what_both_versions_send_the_same_way() {
    let mut s = Session::default();
    let one = |s: &mut Session, u: Value| {
        let mut updates = feed(s, u.clone());
        assert_eq!(updates.len(), 1, "{u}");
        updates.remove(0)
    };
    let plan = json!({ "sessionUpdate": "plan_update", "plan": { "type": "items", "planId": "p",
        "entries": [{ "content": "Read", "priority": "high", "status": "completed" }] } });
    assert!(matches!(
        one(&mut s, plan),
        AgentUpdate::Conversation(Update::Plan(p)) if p.len() == 1
    ));
    let commands = json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
        { "type": "command", "name": "compact", "description": "d",
          "input": { "type": "text", "hint": "h" } }] });
    assert!(matches!(one(&mut s, commands), AgentUpdate::Commands(c) if c[0].name == "compact"));
    let title = json!({ "sessionUpdate": "session_info_update", "title": "T" });
    assert!(matches!(one(&mut s, title), AgentUpdate::Title(t) if t == "T"));
    let usage = json!({ "sessionUpdate": "usage_update", "used": 5, "size": 10,
                        "cost": { "amount": 1.5, "currency": "USD" } });
    assert!(matches!(
        one(&mut s, usage),
        AgentUpdate::Usage { context: (5, 10), cost: Some((_, c)) } if c == "USD"
    ));
    let child = json!({ "sessionUpdate": "subagent_update", "sessionId": "c", "title": "Look",
                        "capabilities": { "cancel": {} }, "state": { "state": "running" } });
    assert!(matches!(one(&mut s, child), AgentUpdate::Subagent(_)));
    let suggestion = json!({ "sessionUpdate": "prompt_suggestions_update",
        "suggestions": [{ "prompt": [{ "type": "text", "text": "go on" }] }] });
    assert!(matches!(
        one(&mut s, suggestion),
        AgentUpdate::Suggestion(Some(t)) if t == "go on"
    ));
    let compaction = json!({ "sessionUpdate": "compaction_update", "compactionId": "c",
                             "status": "in_progress" });
    assert!(matches!(
        one(&mut s, compaction),
        AgentUpdate::Conversation(_)
    ));
    // Not known, or of no use to Coris.
    for u in [
        json!({ "sessionUpdate": "replay_complete" }),
        json!({ "sessionUpdate": "something_new", "x": 1 }),
        json!({ "sessionUpdate": "usage_update", "used": 5 }),
    ] {
        assert!(feed(&mut s, u.clone()).is_empty(), "{u}");
    }
}

#[test]
fn the_mode_changes_with_the_configuration() {
    let mut s = Session::default();
    let u = json!({ "sessionUpdate": "config_option_update", "configOptions": mode_config() });
    let updates = feed(&mut s, u);
    assert!(
        matches!(&updates[..], [AgentUpdate::Config(c), AgentUpdate::Mode(m)]
        if c.len() == 1 && m == "default")
    );
    assert_eq!(s.mode.as_deref(), Some("mode"));
}

#[test]
fn tool_calls_are_upserts_and_null_clears() {
    let mut s = Session::default();
    let first = call(feed(
        &mut s,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "title": "Read a.rs",
                "kind": "read", "status": "in_progress", "locations": [{ "path": "/w/a.rs", "line": 3 }],
                "content": [{ "type": "content", "content": { "type": "text", "text": "one\n\n" } },
                            { "type": "content", "content": { "type": "text", "text": "two\n" } }] }),
    ));
    assert_eq!(first.title.as_deref(), Some("Read a.rs"));
    assert_eq!(first.kind, Some(ToolKind::Read));
    assert_eq!(first.status, Some(ToolStatus::Running));
    assert_eq!(first.locations.unwrap()[0], PathBuf::from("/w/a.rs"));
    assert_eq!(first.output.unwrap(), ["one", "two\n"]);
    let change = |status: &str| json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": status });
    let next = call(feed(&mut s, change("completed")));
    assert_eq!(next.status, Some(ToolStatus::Completed));
    assert!(next.output.is_none() && next.title.is_none() && next.locations.is_none());
    assert_eq!(
        call(feed(&mut s, change("cancelled"))).status,
        Some(ToolStatus::Cancelled)
    );
    let cleared = call(feed(
        &mut s,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t",
                "content": null, "locations": null }),
    ));
    assert_eq!(cleared.output, Some(Vec::new()));
    assert_eq!(cleared.locations.map(|l| l.len()), Some(0));
}

#[test]
fn a_patch_is_one_diff_per_hunk_with_the_paths_of_the_changes() {
    let patch = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n@@ -9 +9 @@\n-c\n+d\n\
                 diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+n\n\
                 diff --git a/o b/o\ndeleted file mode 100644\n--- a/o\n+++ /dev/null\n@@ -1 +0,0 @@\n-o\n\
                 diff --git a/p b/q\nsimilarity index 90%\nrename from p\nrename to q\n@@ -1 +1 @@\n-p\n+q\n";
    let mut s = Session::default();
    let fields = call(feed(
        &mut s,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "content": [
            { "type": "diff",
              "changes": [{ "operation": "modify", "path": "/w/a b.rs" },
                          { "operation": "add", "path": "/w/new" },
                          { "operation": "delete", "path": "/w/old" },
                          { "operation": "move", "path": "/w/q", "oldPath": "/w/p" }],
              "patch": { "format": "git_patch", "text": patch } }] }),
    ));
    let diffs = fields.diffs.unwrap();
    let got: Vec<_> = diffs
        .iter()
        .map(|d| {
            (
                d.path.to_str().unwrap(),
                d.old_text.as_deref(),
                &*d.new_text,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("/w/a b.rs", Some("a\n"), "b\n"),
            ("/w/a b.rs", Some("c\n"), "d\n"),
            ("/w/new", None, "n\n"),
            ("/w/old", Some("o\n"), ""),
            ("/w/q", Some("p\n"), "q\n"),
        ]
    );
}

fn terminal(id: &str, fields: Value) -> Value {
    let mut u = json!({ "sessionUpdate": "terminal_update", "terminalId": id });
    for (k, v) in fields.as_object().unwrap() {
        u[k] = v.clone();
    }
    u
}

fn shows_terminal(id: &str) -> Value {
    json!({ "sessionUpdate": "tool_call_update", "toolCallId": id,
            "content": [{ "type": "terminal", "terminalId": id }] })
}

/// A command's output is the call's, at its end.
#[test]
fn a_foreground_terminal_is_the_calls_output() {
    let mut s = Session::default();
    assert!(feed(&mut s, terminal("t", json!({ "command": "ls" }))).is_empty());
    assert_eq!(call(feed(&mut s, shows_terminal("t"))).output, Some(vec![]));
    for part in [&b"a\r\n"[..], b"b\xff\r\n"] {
        let chunk = json!({ "sessionUpdate": "terminal_output_chunk", "terminalId": "t",
                            "data": base64(part) });
        assert!(feed(&mut s, chunk).is_empty());
    }
    let end = terminal("t", json!({ "exitStatus": { "exitCode": 0 } }));
    let text = "a\nb\u{fffd}\n".to_owned();
    assert_eq!(call(feed(&mut s, end)).output, Some(vec![text.clone()]));
    // The call is sent again after it.
    assert_eq!(
        call(feed(&mut s, shows_terminal("t"))).output,
        Some(vec![text])
    );
    // The end first, then the call that shows it.
    let whole = json!({ "output": { "data": base64(b"x") }, "exitStatus": {} });
    assert!(feed(&mut s, terminal("u", whole)).is_empty());
    let shown = call(feed(&mut s, shows_terminal("u")));
    assert_eq!(shown.output, Some(vec!["x".to_owned()]));
}

/// A state with this background work, by type and id.
fn working(state: &str, work: &[(&str, &str)]) -> Value {
    let item = |(kind, id): &(&str, &str)| match *kind {
        "terminal" => json!({ "type": "terminal", "terminalId": id }),
        "tool_call" => json!({ "type": "tool_call", "toolCallId": id }),
        kind => json!({ "type": kind, "sessionId": id }),
    };
    let work: Vec<Value> = work.iter().map(item).collect();
    json!({ "sessionUpdate": "state_update", "state": state, "background": work })
}

/// The task changes among `updates`.
fn tasks(updates: Vec<AgentUpdate>) -> Vec<TaskChange> {
    let task = |update| match update {
        AgentUpdate::Task(change) => Some(change),
        _ => None,
    };
    updates.into_iter().filter_map(task).collect()
}

/// The tasks after these updates.
fn listed(s: &mut Session, updates: impl IntoIterator<Item = Value>) -> crate::TaskList {
    let mut list = crate::TaskList::default();
    for update in updates {
        for change in tasks(feed(s, update)) {
            list.apply(change);
        }
    }
    list
}

fn started(id: &str) -> Value {
    json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "in_progress",
            "title": "Run it", "rawInput": { "command": "pnpm dev" },
            "content": [{ "type": "terminal", "terminalId": id }] })
}

fn cancel() -> Value {
    json!({ "capabilities": { "cancel": {} } })
}

fn writes(id: &str, text: &str) -> Value {
    terminal(id, json!({ "output": { "data": base64(text.as_bytes()) } }))
}

/// As Claude Code sends it: the command starts in the foreground, its call
/// completes with a note, and only then it is listed.
#[test]
fn a_command_becomes_a_task_once_it_is_listed() {
    let mut s = Session::default();
    feed(&mut s, started("t"));
    s.calls.get_mut("t").unwrap().started_at = 5;
    assert!(
        tasks(feed(
            &mut s,
            terminal("t", json!({ "command": "pnpm dev" }))
        ))
        .is_empty()
    );
    let note = "Command running in background with ID: b1. Output is in /tmp/b1";
    assert!(tasks(feed(&mut s, writes("t", note))).is_empty());
    feed(
        &mut s,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed" }),
    );
    let mut list = crate::TaskList::default();
    let mut apply = |updates| tasks(updates).into_iter().map(|c| list.apply(c)).count();
    apply(feed(&mut s, working("running", &[("terminal", "t")])));
    apply(feed(&mut s, terminal("t", cancel())));
    let id = TaskId("t".into());
    let task = list.get(&id).unwrap();
    assert_eq!(
        (task.name.as_str(), task.kind),
        ("pnpm dev", TaskKind::Command)
    );
    assert_eq!((task.call.as_deref(), task.started_at), (Some("t"), 5));
    assert_eq!((task.state, task.can_stop), (TaskState::Running, true));
    // The note is not its output.
    assert_eq!(task.output.bytes(), b"");
    assert!(task.output.is_shared());

    // Its output goes to the task, not to the call, and may hold the note's
    // own words.
    let mut apply = |updates: Vec<AgentUpdate>| {
        assert_eq!(updates.len(), 1, "{updates:?}");
        list.apply(tasks(updates).remove(0));
    };
    let said = format!("ready\r\n{note}\r\n");
    apply(feed(&mut s, writes("t", &said)));
    let chunk = json!({ "sessionUpdate": "terminal_output_chunk", "terminalId": "t",
                        "data": base64(b"more") });
    apply(feed(&mut s, chunk));
    let written = list.get(&id).unwrap().output.bytes();
    assert_eq!(written, format!("{said}more").as_bytes());
}

/// A command that ran in the foreground first keeps what it wrote there.
#[test]
fn the_note_after_foreground_output_is_dropped() {
    let mut s = Session::default();
    let text = "one\r\ntwo\r\nCommand running in background with ID: b1.\r\nIts output is in /x";
    let list = listed(
        &mut s,
        [
            started("t"),
            writes("t", text),
            working("idle", &[("terminal", "t")]),
        ],
    );
    let task = list.of_call("t").unwrap();
    assert_eq!(task.output.bytes(), b"one\r\ntwo\r\n");
}

/// A terminal that only says it can be stopped shares no output.
#[test]
fn a_terminal_that_wrote_nothing_shares_no_output() {
    let mut s = Session::default();
    let list = listed(
        &mut s,
        [
            started("t"),
            terminal("t", cancel()),
            working("idle", &[("terminal", "t")]),
        ],
    );
    let task = list.of_call("t").unwrap();
    assert!(task.can_stop && !task.output.is_shared());
}

#[test]
fn a_state_without_a_list_changes_nothing_and_an_empty_one_ends_all() {
    let mut s = Session::default();
    let both = [("terminal", "a"), ("terminal", "b")];
    let turned = [both[1], both[0]];
    let first = tasks(feed(&mut s, working("running", &both)));
    assert_eq!(first.len(), 2);
    // In another order, or not given: the same tasks.
    assert!(tasks(feed(&mut s, working("idle", &turned))).is_empty());
    assert!(tasks(feed(&mut s, state("running"))).is_empty());
    let one_left = tasks(feed(&mut s, working("running", &both[..1])));
    assert!(
        matches!(&one_left[..], [TaskChange::Ended { id, state: TaskState::Ended, .. }]
            if id.0 == "b"),
        "{one_left:?}"
    );
    assert_eq!(tasks(feed(&mut s, working("idle", &[]))).len(), 1);
    assert!(tasks(feed(&mut s, working("idle", &[]))).is_empty());
}

#[test]
fn monitors_are_told_apart_and_sub_agents_are_left_out() {
    let mut s = Session::default();
    let call = |id: &str, tool: &str| {
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "in_progress",
                "title": format!("Watch {id}"), "capabilities": { "cancel": {} },
                "_meta": { "claudeCode": { "toolName": tool } } })
    };
    let work = [
        ("tool_call", "m"),
        ("tool_call", "w"),
        ("tool_call", "x"),
        ("subagent", "c"),
    ];
    let mut list = listed(
        &mut s,
        [
            call("m", "Monitor"),
            call("w", "Workflow"),
            working("idle", &work),
        ],
    );
    assert_eq!(list.running_count(), 3);
    let kind = |id: &str| list.get(&TaskId(id.into())).unwrap().kind;
    assert_eq!([kind("m"), kind("w")], [TaskKind::Monitor, TaskKind::Other]);
    let monitor = list.of_call("m").unwrap();
    assert_eq!((monitor.name.as_str(), monitor.can_stop), ("Watch m", true));
    assert!(!monitor.output.is_shared());
    // Nothing is known of it but that it runs.
    let unknown = list.get(&TaskId("x".into())).unwrap();
    assert_eq!(
        (unknown.call.as_deref(), unknown.name.as_str()),
        (None, "Background task")
    );

    // Its events are its output, its status is its end.
    let event = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "m",
        "status": "completed",
        "content": [{ "type": "content", "content": { "type": "text", "text": "saw it" } }] });
    let updates = feed(&mut s, event);
    assert!(matches!(updates[0], AgentUpdate::Conversation(_)));
    for change in tasks(updates) {
        list.apply(change);
    }
    let monitor = list.of_call("m").unwrap();
    assert_eq!(monitor.state, TaskState::Finished);
    assert_eq!(monitor.output.bytes(), b"saw it");
}

#[test]
fn sub_agents_in_the_background_are_counted() {
    let mut s = Session::default();
    let mut count = |work: &[(&str, &str)]| {
        feed(&mut s, working("idle", work))
            .into_iter()
            .find_map(|u| match u {
                AgentUpdate::BackgroundAgents(n) => Some(n),
                _ => None,
            })
    };
    assert_eq!(count(&[("subagent", "a"), ("subagent", "b")]), Some(2));
    assert_eq!(count(&[("subagent", "b"), ("subagent", "a")]), None);
    assert_eq!(count(&[]), Some(0));
}

/// Each row of R4 but the user's Stop, which the list knows.
#[test]
fn an_end_is_read_from_what_the_agent_reports() {
    let of_terminal = |status: Value| {
        let mut s = Session::default();
        let list = listed(
            &mut s,
            [
                started("t"),
                working("idle", &[("terminal", "t")]),
                terminal("t", json!({ "exitStatus": status, "capabilities": null })),
                working("idle", &[]),
            ],
        );
        let task = list.of_call("t").unwrap();
        (task.state, task.reason.clone())
    };
    let failed = |reason: &str| (TaskState::Failed, Some(reason.to_owned()));
    assert_eq!(
        of_terminal(json!({ "exitCode": 0 })),
        (TaskState::Finished, None)
    );
    assert_eq!(of_terminal(json!({ "exitCode": 3 })), failed("exit code 3"));
    assert_eq!(
        of_terminal(json!({ "signal": "SIGKILL" })),
        failed("signal SIGKILL")
    );
    // Claude Code's: it says only that it ended.
    assert_eq!(of_terminal(json!({})), (TaskState::Ended, None));

    for (status, state) in [
        ("completed", TaskState::Finished),
        ("failed", TaskState::Failed),
        ("cancelled", TaskState::Stopped(StoppedBy::Agent)),
    ] {
        let mut s = Session::default();
        let call = |status: &str| {
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c",
                    "title": "Wait", "status": status })
        };
        let work = working("idle", &[("tool_call", "c")]);
        let list = listed(&mut s, [call("in_progress"), work, call(status)]);
        assert_eq!(list.of_call("c").unwrap().state, state);
    }
}

#[test]
fn a_result_may_come_after_the_list_dropped_the_task() {
    let mut s = Session::default();
    let list = listed(
        &mut s,
        [
            started("t"),
            working("idle", &[("terminal", "t")]),
            working("idle", &[]),
            terminal("t", json!({ "exitStatus": { "exitCode": 1 } })),
        ],
    );
    assert_eq!(list.of_call("t").unwrap().state, TaskState::Failed);
    // Ended before it was ever listed.
    let mut s = Session::default();
    let list = listed(
        &mut s,
        [
            started("t"),
            terminal("t", json!({ "exitStatus": { "exitCode": 0 } })),
            working("idle", &[("terminal", "t")]),
        ],
    );
    assert_eq!(list.of_call("t").unwrap().state, TaskState::Finished);
}

/// A child's list comes on its own stream and on its parent's.
#[test]
fn a_childs_list_is_its_own() {
    let update: SessionUpdate = serde_json::from_value(json!({
        "sessionUpdate": "subagent_update", "sessionId": "child",
        "state": { "state": "running", "background": [{ "type": "terminal", "terminalId": "t" }] },
    }))
    .unwrap();
    let (child, state) = child_state(&update).unwrap();
    assert_eq!(child, "child");
    let mut parent = Session::default();
    assert!(tasks(parent.update(update)).is_empty());
    let mut s = Session::default();
    assert_eq!(tasks(s.background(&state)).len(), 1);
    assert!(tasks(feed(&mut s, working("running", &[("terminal", "t")]))).is_empty());
}

fn asked(subject: Value) -> (ToolCallFields, PermissionKind) {
    let (call, kind, plan) = request(subject);
    assert_eq!(plan, None);
    (call, kind)
}

fn request(subject: Value) -> (ToolCallFields, PermissionKind, Option<String>) {
    permission(
        serde_json::from_value(json!({
            "sessionId": "s", "title": "Allow it?", "subject": subject,
            "options": [{ "optionId": "y", "name": "Yes", "kind": "allow_once" }],
        }))
        .unwrap(),
    )
}

#[test]
fn permission_requests_keep_their_kind() {
    let of = |kind: &str| {
        let call = json!({ "toolCallId": "t", "kind": kind, "title": "Do", "rawInput": { "command": "ls" } });
        asked(json!({ "type": "tool_call", "toolCall": call }))
    };
    let kinds = ["execute", "edit", "read", "fetch"].map(|k| of(k).1);
    let v1 = [
        v1s::ToolKind::Execute,
        v1s::ToolKind::Edit,
        v1s::ToolKind::Read,
        v1s::ToolKind::Fetch,
    ]
    .map(|k| v1::kind_of_permission(Some(k), false));
    assert_eq!(kinds, v1);
    let (call, _) = of("execute");
    assert_eq!(call.title.as_deref(), Some("Do"));
    assert_eq!(call.command.as_deref(), Some("ls"));
    assert!(call.output.is_none(), "what the call shows stays");

    let (command, kind) = asked(json!({ "type": "command", "command": "rm x", "cwd": "/w" }));
    assert_eq!(kind, PermissionKind::Command);
    assert_eq!(command.command.as_deref(), Some("rm x"));
    // Something Coris does not know: only its title says what.
    for subject in [Value::Null, json!({ "type": "a_new_one", "x": 1 })] {
        let (call, kind) = asked(subject);
        assert_eq!(kind, PermissionKind::Other);
        assert_eq!(call.title.as_deref(), Some("Allow it?"));
    }
}

/// Claude Code's request to leave the plan mode (`069`): the plan of its
/// input, else the text of the call; none when both are blank.
#[test]
fn a_plan_is_read_from_its_request() {
    let of = |input: Value, text: &str| {
        let content = json!([{ "type": "content", "content": { "type": "text", "text": text } }]);
        let call = json!({ "toolCallId": "t", "name": "ExitPlanMode", "title": "Approve Plan",
                           "kind": "switch_mode", "rawInput": input, "content": content });
        let (_, kind, plan) = request(json!({ "type": "tool_call", "toolCall": call }));
        assert_eq!(kind, PermissionKind::Plan);
        plan
    };
    assert_eq!(of(json!({ "plan": "# A" }), "b").as_deref(), Some("# A"));
    assert_eq!(of(json!({}), "b").as_deref(), Some("b"));
    assert_eq!(of(json!({ "plan": " " }), ""), None);
    let text = json!({ "sessionUpdate": "plan_update",
        "plan": { "type": "markdown", "planId": "plan-mode", "content": "# A" } });
    let updates = feed(&mut Session::default(), text);
    assert!(matches!(
        &updates[..],
        [AgentUpdate::Conversation(Update::PlanText { id, text })] if id == "plan-mode" && text == "# A"
    ));
}

/// Requests of the agent reach the driver, and its answers the agent.
#[test]
fn permissions_and_forms_are_answered() {
    let permission = json!({ "jsonrpc": "2.0", "id": 1, "method": "session/request_permission",
        "params": { "sessionId": "s", "title": "Run", "subject": null, "options": [
            { "optionId": "y", "name": "Yes", "kind": "allow_once" }] } });
    let form = json!({ "jsonrpc": "2.0", "id": 2, "method": "elicitation/create",
        "params": { "sessionId": "s", "mode": "url", "message": "Sign in",
                    "elicitationId": "e", "url": "https://x" } });
    let ((), sent) = ready(
        move |r| {
            let ask = r["method"] == "session/cancel";
            let lines = if ask {
                vec![permission.clone(), form.clone()]
            } else {
                Vec::new()
            };
            (lines, None)
        },
        async |c, mut rx| {
            c.cancel("s");
            for _ in 0..2 {
                match rx.next().await.unwrap() {
                    Incoming::Permission { options, reply, .. } => {
                        assert_eq!(options[0].kind, PermissionOptionKind::AllowOnce);
                        reply(Some("y".into()));
                    }
                    Incoming::Question { reply, .. } => reply(crate::FormReply::Decline),
                    _ => panic!("not asked"),
                }
            }
            let _ = crate::sleep(std::time::Duration::from_millis(50)).await;
        },
    );
    let answer = |id: i32| &sent.iter().find(|l| l["id"] == id).unwrap()["result"];
    assert_eq!(
        answer(1)["outcome"],
        json!({ "outcome": "selected", "optionId": "y" })
    );
    assert_eq!(answer(2)["action"], "decline");
}

/// `087`: only the first message names the tool; the list comes later.
#[test]
fn a_findings_call_is_named_once() {
    let mut s = Session::default();
    let mut send = |rest: Value| {
        let mut update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "f" });
        let rest = rest.as_object().unwrap().clone();
        update.as_object_mut().unwrap().extend(rest);
        call(feed(&mut s, update))
    };
    let begins = send(json!({ "name": "ReportFindings", "rawInput": {} }));
    assert!(begins.findings_call && begins.report.is_none());
    let input = json!({ "level": "low", "findings": [] });
    let whole = send(json!({ "rawInput": input }));
    assert!(!whole.findings_call);
    assert_eq!(whole.report.unwrap().level.as_deref(), Some("low"));
    assert!(send(json!({ "status": "completed" })).report.is_none());
}

/// A tool call's update as the interface gets it.
pub(crate) fn tool_update(json: Value) -> ToolCallFields {
    let SessionUpdate::ToolCallUpdate(t) = serde_json::from_value(json).unwrap() else {
        panic!("a tool call")
    };
    tool_fields(t).0
}
