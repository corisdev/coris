//! What a folder brings counts for no agent before the user allowed it
//! (`091` US2), proved with the scripted agent under Claude Code's id.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, OutgoingMessage, SessionId, SessionState};
use gpui_kit::TestAppContext;

use super::trust_tests::{sources, user_only};
use super::window_tests::{
    agents, entries, fake_agent, git, pick, repo, selected, send, send_draft, start, state,
    type_task, wait_idle, wait_until,
};
use crate::files::tests::{Opened, open_proj, write};
use crate::folder_contents::tests::answer;
use crate::git_panel::tests::{click, present};

pub(crate) const HOOK: &str = ".claude/settings.json";

/// Settings with a hook that runs `command`.
pub(crate) fn hook(command: &str) -> String {
    let run = serde_json::json!([{ "hooks": [{ "type": "command", "command": command }] }]);
    serde_json::json!({ "hooks": { "SessionStart": run } }).to_string()
}

pub(crate) fn script() -> Script {
    let mut script = Script::new()
        .supports_load(true, Vec::new())
        .on_prompt("wait", vec![Step::ask_command("t1", "ls")])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    script.resume = true;
    script
}

/// A trusted folder, with the fake agent as `claude-code`.
pub(crate) fn open(cx: &mut TestAppContext, script: Script, setup: impl FnOnce(&Path)) -> Opened {
    const CLAUDE: &str = r#"{ "agents": {
        "claude-code": { "name": "Claude Code",
            "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } },
        "fake": { "name": "Fake",
            "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } } }"#;
    let o = open_proj(cx, |proj| {
        setup(proj);
        write(proj.parent().unwrap(), "user/settings.json", CLAUDE);
    });
    fake_agent(cx, &o, script);
    o
}

pub(crate) fn claude(cx: &mut TestAppContext, o: &Opened, task: &str) -> SessionId {
    click(cx, o.window, "new-session");
    pick(cx, o, "draft-agent", "draft-agent-claude-code");
    pick(cx, o, "draft-where", "draft-where-folder");
    type_task(cx, o.window, task);
    send_draft(cx, o);
    wait_until(cx, "the draft to become a session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    selected(cx, o)
}

/// The messages that reached the agent.
pub(crate) fn prompts(script: &Script) -> Vec<String> {
    let calls = script.calls().into_iter();
    calls
        .filter_map(|c| c.strip_prefix("session/prompt:").map(str::to_owned))
        .collect()
}

fn asked(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> bool {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).session(id).unwrap().waits_for_review())
}

fn waiting(cx: &mut TestAppContext, o: &Opened) -> Vec<SessionId> {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).waiting().into_iter().cloned().collect())
}

/// The options the last opening got, once the drafts' own are left out.
fn last(script: &Script) -> Option<String> {
    sources(script).pop().expect("opened")
}

#[gpui_kit::test]
fn a_new_session_waits_for_the_answer_and_then_goes_on(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = claude(cx, &o, "go");
    cx.run_until_parked();
    assert!(asked(cx, &o, &id));
    assert_eq!(waiting(cx, &o), std::slice::from_ref(&id));
    assert_eq!(state(cx, &o, &id), SessionState::Idle);
    assert!(entries(cx, &o, &id).is_empty());
    // The draft's own session read commands without what the folder brings.
    assert!(sources(&script).iter().all(|s| *s == user_only()));
    // A second message waits too.
    send(cx, &o, &id, "more");
    assert_eq!(prompts(&script), Vec::<String>::new());

    answer(cx, &o, &o.proj(), true);
    wait_until(cx, "both messages", |_| prompts(&script).len() == 2);
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&script), ["go", "more"]);
    assert_eq!(last(&script), None);
    assert!(!asked(cx, &o, &id));
    assert!(waiting(cx, &o).is_empty());
}

#[gpui_kit::test]
fn a_changed_hook_asks_again_and_a_session_may_go_on_without(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    assert_eq!(last(&script), None);
    let opened = sources(&script).len();

    write(&o.proj(), HOOK, &hook("two"));
    send(cx, &o, &id, "more");
    cx.run_until_parked();
    assert!(asked(cx, &o, &id));
    assert_eq!(prompts(&script), ["go"]);

    answer(cx, &o, &o.proj(), false);
    wait_until(cx, "the message", |_| prompts(&script).len() == 2);
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script)[opened..], [user_only()]);
    // Not again before the next change; and what was allowed needs no answer.
    send(cx, &o, &id, "third");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script).len(), opened + 1);
    write(&o.proj(), HOOK, &hook("one"));
    send(cx, &o, &id, "fourth");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script)[opened..], [user_only(), None]);
    assert_eq!(prompts(&script), ["go", "more", "third", "fourth"]);
}

#[gpui_kit::test]
fn cancel_gives_the_users_messages_back(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = claude(cx, &o, "go");
    let agents = agents(cx, &o);
    // A message of the queue, such as another session's, stays there.
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let peer = coris_agent::between::Peer {
                id: SessionId("other".into()),
                title: "Other".into(),
                agent: "Fake".into(),
            };
            let message = OutgoingMessage {
                from: Some(coris_agent::between::FromSession { peer, step: 1 }),
                ..OutgoingMessage::text("from another")
            };
            a.send_message(&id, message, false, cx).unwrap();
        })
    });
    let back = cx.update(|cx| agents.update(cx, |a, cx| a.cancel_review(&id, cx)));
    let texts: Vec<&str> = back.iter().map(|m| &*m.text).collect();
    assert_eq!(texts, ["go"]);
    assert!(!asked(cx, &o, &id));
    let queue = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let queue = &agents.read(cx).session(&id).unwrap().info.queue;
            (queue.rows().len(), queue.paused())
        })
    };
    assert_eq!(queue(cx), (1, true));
    // An answer for another session sends nothing by itself.
    answer(cx, &o, &o.proj(), true);
    assert_eq!(prompts(&script), Vec::<String>::new());
    assert_eq!(queue(cx), (1, true));
}

#[gpui_kit::test]
fn a_running_turn_goes_on_and_its_queue_waits(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "wait");
    wait_until(cx, "the request", |cx| {
        state(cx, &o, &id) == SessionState::NeedsApproval
    });
    write(&o.proj(), HOOK, &hook("two"));
    send(cx, &o, &id, "next");
    assert!(!asked(cx, &o, &id));
    assert_eq!(state(cx, &o, &id), SessionState::NeedsApproval);

    click(cx, o.window, "permission-2-0");
    wait_until(cx, "the question", |cx| asked(cx, &o, &id));
    assert_eq!(prompts(&script), ["wait"]);
    answer(cx, &o, &o.proj(), true);
    wait_until(cx, "the queued message", |_| prompts(&script).len() == 2);
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&script), ["wait", "next"]);
    let agents = agents(cx, &o);
    cx.update(|cx| {
        let queue = &agents.read(cx).session(&id).unwrap().info.queue;
        assert!(queue.is_empty() && !queue.paused());
    });
}

#[gpui_kit::test]
fn one_answer_serves_every_session_of_the_folder(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let first = claude(cx, &o, "a");
    // The page takes the question over, and the window is free again.
    click(cx, o.window, "dialog-show-all");
    let second = claude(cx, &o, "b");
    assert_eq!(waiting(cx, &o).len(), 2);
    assert!(!present(cx, o.window, "dialog"), "it is asked already");
    click(cx, o.window, "contents-allow");
    for id in [&first, &second] {
        wait_until(cx, "the message", |cx| !entries(cx, &o, id).is_empty());
        wait_idle(cx, &o, id);
    }
    let sent: BTreeSet<String> = prompts(&script).into_iter().collect();
    assert_eq!(sent, BTreeSet::from(["a".into(), "b".into()]));
}

/// Text for the agent runs nothing, but the agent has read the old one.
#[gpui_kit::test]
fn a_changed_skill_is_read_without_a_question(cx: &mut TestAppContext) {
    const SKILL: &str = ".claude/skills/review/SKILL.md";
    let script = script();
    let o = open(cx, script.clone(), |proj| {
        write(proj, SKILL, "---\nname: review\n---\nLook.\n")
    });
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    let opened = sources(&script).len();
    send(cx, &o, &id, "more");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script).len(), opened);

    write(&o.proj(), SKILL, "---\nname: review\n---\nLook well.\n");
    send(cx, &o, &id, "third");
    wait_idle(cx, &o, &id);
    assert_eq!(sources(&script)[opened..], [None]);
    assert_eq!(prompts(&script).len(), 3);
}

/// Coris cannot keep a folder's files from an agent it does not know.
#[gpui_kit::test]
fn another_agent_is_not_asked_about(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let id = start(cx, &o, "go");
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&script), ["go"]);
}

#[gpui_kit::test]
fn a_worktree_asks_only_for_what_is_different_there(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| {
        write(proj, HOOK, &hook("one"));
        repo(proj);
    });
    answer(cx, &o, &o.proj(), true);
    let tree = o.dir.path().join("tree");
    let at = tree.to_str().unwrap();
    git(&o.proj(), &["worktree", "add", "-q", "-b", "fix", at]);
    let agents = agents(cx, &o);
    let ask = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let agents = agents.read(cx);
            agents.would_ask("claude-code", &o.proj(), &tree, &[])
        })
    };
    assert!(!ask(cx));
    write(&tree, HOOK, &hook("two"));
    assert!(ask(cx));
    // The answer counts for the content, wherever it is.
    answer(cx, &o, &tree, true);
    assert!(!ask(cx));
    write(&o.proj(), HOOK, &hook("two"));
    let here = cx.update(|cx| {
        let agents = agents.read(cx);
        agents.would_ask("claude-code", &o.proj(), &o.proj(), &[])
    });
    assert!(!here);
}

/// A draft cannot ask: it is written without what the folder brings.
#[gpui_kit::test]
fn a_draft_is_written_without_what_is_not_allowed(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    let agents = agents(cx, &o);
    let write_draft = |cx: &mut TestAppContext, dir: PathBuf| {
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                let tag = super::DraftTag::PullRequest(1);
                a.start_draft("claude-code", &dir, "pr".into(), tag, cx)
                    .unwrap()
            })
        });
        cx.run_until_parked();
    };
    let count = |n: usize| {
        let script = script.clone();
        move |_: &mut TestAppContext| sources(&script).len() == n
    };
    write_draft(cx, o.proj());
    wait_until(cx, "the draft", count(1));
    assert_eq!(last(&script), user_only());
    answer(cx, &o, &o.proj(), true);
    write_draft(cx, o.proj().join(".claude"));
    wait_until(cx, "the second draft", count(2));
    assert_eq!(last(&script), None);
    // A folder that nobody opened is not trusted.
    write_draft(cx, o.dir.path().to_path_buf());
    wait_until(cx, "the third draft", count(3));
    assert_eq!(last(&script), user_only());
}

/// A failed message that is sent again waits as a new one does.
#[gpui_kit::test]
fn a_retry_waits_for_the_answer(cx: &mut TestAppContext) {
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, HOOK, &hook("one")));
    answer(cx, &o, &o.proj(), true);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    let agents = agents(cx, &o);
    let failed = cx.update(|cx| {
        agents.update(cx, |a, _| {
            let session = a.session_mut(&id).unwrap();
            session.push_local(Entry::User {
                message: OutgoingMessage::text("again"),
                state: coris_agent::SendState::Failed {
                    reason: "no".into(),
                },
                at: 1,
                message_id: None,
                fork_cursor: None,
                rewind_cursor: None,
                checkpoint: None,
                steered: false,
                remote: false,
            });
            session.conversation.entries().len() - 1
        })
    });
    write(&o.proj(), HOOK, &hook("two"));
    cx.update(|cx| agents.update(cx, |a, cx| a.retry(&id, failed, cx)));
    cx.run_until_parked();
    assert!(asked(cx, &o, &id));
    assert_eq!(prompts(&script), ["go"]);
    answer(cx, &o, &o.proj(), true);
    wait_until(cx, "the message", |_| prompts(&script).len() == 2);
}

/// Codex learns what counts when its process starts: a folder that waits is
/// not trusted, and after the answer it starts again.
#[gpui_kit::test]
fn codex_starts_again_after_the_answer(cx: &mut TestAppContext) {
    const CODEX: &str = r#"{ "agents": { "codex": { "name": "Codex",
        "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } } } }"#;
    let script = script();
    let o = open_proj(cx, |proj| {
        write(
            proj,
            ".codex/config.toml",
            "[mcp_servers.a]\ncommand = \"a\"\n",
        );
        write(proj.parent().unwrap(), "user/settings.json", CODEX);
    });
    fake_agent(cx, &o, script.clone());
    let agents = agents(cx, &o);
    let told = |cx: &mut TestAppContext| {
        cx.update(|cx| agents.read(cx).told.get("codex").map(|t| t[&o.proj()]))
    };
    click(cx, o.window, "new-session");
    pick(cx, &o, "draft-agent", "draft-agent-codex");
    pick(cx, &o, "draft-where", "draft-where-folder");
    cx.run_until_parked();
    assert_eq!(told(cx), Some(false));
    type_task(cx, o.window, "go");
    send_draft(cx, &o);
    wait_until(cx, "the draft to become a session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    let id = selected(cx, &o);
    assert!(asked(cx, &o, &id));
    answer(cx, &o, &o.proj(), true);
    wait_until(cx, "the message", |_| prompts(&script) == ["go"]);
    wait_idle(cx, &o, &id);
    assert_eq!(told(cx), Some(true));
}

/// An added folder is asked about as the session's own; declined, it leaves
/// (`085` FR-015).
#[gpui_kit::test]
fn a_declined_added_folder_leaves_the_session(cx: &mut TestAppContext) {
    let mut script = script();
    script.folders = true;
    let o = open(cx, script.clone(), |_| {});
    let web = o.dir.path().join("web");
    write(&web, HOOK, &hook("one"));
    let web = web.canonicalize().unwrap();
    let agents = agents(cx, &o);
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.state.set_trusted(&web, true).unwrap();
            s.agents.update(cx, |a, _| {
                let session = a.session_mut(&id).unwrap();
                session.info.extra_folders = vec![web.clone()];
                session.info.connected = false;
            });
            s.refresh_policies(cx);
        })
    });
    send(cx, &o, &id, "more");
    cx.run_until_parked();
    assert!(asked(cx, &o, &id));
    let contents = coris_project::brings::read(&web, &web, &[]);
    let answers = crate::folder_contents::answers_to(contents.runs(), false);
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.state.answer_contents(&web, &answers).unwrap();
            s.refresh_policies(cx);
        })
    });
    wait_until(cx, "the message", |_| prompts(&script).len() == 2);
    wait_idle(cx, &o, &id);
    cx.update(|cx| {
        let session = agents.read(cx).session(&id).unwrap();
        assert!(session.info.extra_folders.is_empty());
        let line = "web is not allowed with what it brings: the session goes on without it.";
        let mut entries = session.conversation.entries().iter();
        assert!(entries.any(
            |e| matches!(e, Entry::Notice(coris_agent::Notice::Folders(text)) if text == line)
        ));
    });
    assert_eq!(last(&script), None);
}
