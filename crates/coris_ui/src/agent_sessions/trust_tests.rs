//! What an agent reads of a folder that is not trusted (`015` FR-017,
//! FR-018).

use std::cell::Cell;
use std::rc::Rc;

use coris_agent::testing::{Script, Step};
use coris_agent::{SessionId, SessionState};
use gpui_kit::TestAppContext;

use super::Starter;
use super::window_tests::{
    agents, fake_agent, open_with, pick, selected, send, send_draft, start, state, type_task,
    wait_idle, wait_until,
};
use crate::files::tests::{Opened, open_proj};
use crate::git_panel::tests::{click, present, with};

fn script() -> Script {
    let mut script = Script::new()
        .supports_load(true, Vec::new())
        .on_prompt("wait", vec![Step::ask_command("t1", "ls")])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    script.resume = true;
    script
}

fn trust(cx: &mut TestAppContext, o: &Opened, on: bool) {
    let folder = o.proj();
    with(cx, o.window, |w, cx| {
        o.shell
            .update(cx, |s, cx| s.set_folder_trust(folder, on, w, cx))
    });
    cx.run_until_parked();
}

/// For each time a session was opened: the settings Claude Code may read,
/// `None` for all.
pub(super) fn sources(script: &Script) -> Vec<Option<String>> {
    let calls = script.calls();
    let opened = calls.iter().filter_map(|c| {
        let (_, json) = c.strip_prefix("mcp:")?.split_once(':')?;
        serde_json::from_str::<serde_json::Value>(json).ok()
    });
    opened
        .map(|v| v["meta"]["claudeCode"]["options"]["settingSources"].clone())
        .map(|s| (!s.is_null()).then(|| s.to_string()))
        .collect()
}

pub(super) fn user_only() -> Option<String> {
    Some(r#"["user"]"#.into())
}

fn connected(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> bool {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).session(id).unwrap().info.connected)
}

/// A restricted folder's own settings are not read; once it is trusted, the
/// session is opened again with them for its next message, and once more
/// without them when the trust is taken away.
#[gpui_kit::test]
fn a_session_reads_the_folders_settings_only_while_it_is_trusted(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    trust(cx, &o, false);
    let id = start(cx, &o, "go");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script), [user_only()]);

    trust(cx, &o, true);
    assert!(!connected(cx, &o, &id));
    assert_eq!(state(cx, &o, &id), SessionState::Idle, "it did not end");
    assert_eq!(sources(&script).len(), 1, "nothing starts by itself");
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script), [user_only(), None]);
    // The same trust again changes nothing.
    trust(cx, &o, true);
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script).len(), 2);

    trust(cx, &o, false);
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script), [user_only(), None, user_only()]);
}

/// Trust taken away during a turn: the turn goes on, the session is let go
/// of when it ends.
#[gpui_kit::test]
fn a_running_turn_ends_before_its_session_is_opened_again(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "wait");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    // The draft's own session and this one.
    let before = sources(&script);
    trust(cx, &o, false);
    assert!(connected(cx, &o, &id));
    let agents = agents(cx, &o);
    cx.update(|cx| agents.read(cx).cancel(&id));
    wait_until(cx, "the session to close", |cx| !connected(cx, &o, &id));
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    let (opened, since) = (sources(&script), before.len());
    assert!(before.iter().all(Option::is_none), "{before:?}");
    assert_eq!(opened[since..], [user_only()]);
}

/// A session of the fake agent under Codex's id.
fn codex_session(cx: &mut TestAppContext, o: &Opened, task: &str) -> SessionId {
    click(cx, o.window, "new-session");
    pick(cx, o, "draft-agent", "draft-agent-codex");
    pick(cx, o, "draft-where", "draft-where-folder");
    type_task(cx, o.window, task);
    send_draft(cx, o);
    wait_until(cx, "the draft to become a session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    selected(cx, o)
}

/// Codex learns the restricted folders when it starts: it is started again
/// after a change, and while it is at work in another session nothing opens
/// in a folder it still trusts.
#[gpui_kit::test]
fn codex_starts_again_when_a_folder_is_restricted(cx: &mut TestAppContext) {
    const CODEX: &str = r#"{ "agents": { "codex": { "name": "Codex",
        "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } } }"#;
    let script = script();
    let o = open_proj(cx, |proj| {
        let user = proj.parent().unwrap().join("user");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("settings.json"), CODEX).unwrap();
    });
    fake_agent(cx, &o, script.clone());
    let started = Rc::new(Cell::new(0));
    let agents = agents(cx, &o);
    cx.update(|cx| {
        let started = started.clone();
        agents.update(cx, |a, _| {
            a.starter = Starter::Fake(Rc::new(move |_| {
                started.set(started.get() + 1);
                script.clone()
            }))
        })
    });
    let first = codex_session(cx, &o, "go");
    wait_idle(cx, &o, &first);
    let second = codex_session(cx, &o, "wait");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &second) == SessionState::NeedsApproval
    });
    assert_eq!(started.get(), 1);

    trust(cx, &o, false);
    let open = |cx: &mut TestAppContext| {
        cx.update(|cx| agents.update(cx, |a, cx| a.reconnect(&first, false, cx)))
    };
    let refused = open(cx).unwrap_err();
    assert!(
        refused.starts_with("Codex still treats proj as trusted"),
        "{refused}"
    );
    assert_eq!(started.get(), 1);

    cx.update(|cx| agents.read(cx).cancel(&second));
    wait_until(cx, "the other session to close", |cx| {
        !connected(cx, &o, &second)
    });
    open(cx).unwrap();
    wait_idle(cx, &o, &first);
    assert_eq!(started.get(), 2);
    cx.update(|cx| {
        let told = &agents.read(cx).told["codex"];
        assert!(!told[&o.proj()], "{told:?}");
    });
}
