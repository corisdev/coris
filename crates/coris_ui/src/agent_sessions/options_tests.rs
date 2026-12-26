//! Models and options in the draft and in a session (`085`).

use coris_agent::testing::{FakeLogout, FakeOption, Script, Step};
use coris_agent::{SendState, SessionId, SessionState};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::window_tests::{
    agents, entries, open_with, pick, selected, send, send_draft, start, type_task, wait_idle,
    wait_until,
};
use super::*;
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};

/// Three models, an effort the last does not have, a switch, a list of
/// three, one of five, and an option of an unknown category.
fn script() -> Script {
    let mut script = Script::new()
        .supports_load(true, Vec::new())
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    let named = |names: &[&str]| -> Vec<(String, String)> {
        names
            .iter()
            .map(|n| (n.to_lowercase(), n.to_string()))
            .collect()
    };
    script.models = named(&["Default", "Opus", "Haiku"]);
    script.efforts = named(&["Low", "High"]);
    script.plain_models = vec!["haiku".into()];
    script.options = vec![
        FakeOption::new("fast", "Fast mode", "speed").about("Faster responses"),
        FakeOption::new("style", "Style", "model_config").values(&["Short", "Plain", "Long"]),
        FakeOption::new("window", "Window", "model_config").values(&["W1", "W2", "W3", "W4", "W5"]),
        FakeOption::new("secret", "Secret", "_other"),
    ];
    script
}

fn sent(script: &Script) -> Vec<String> {
    script
        .calls()
        .iter()
        .filter_map(|c| {
            c.strip_prefix("session/set_config_option:")
                .or_else(|| c.strip_prefix("session/prompt:"))
        })
        .map(str::to_owned)
        .collect()
}

/// The draft of the fake agent in its folder, its options read.
fn open_draft(cx: &mut TestAppContext, o: &Opened) {
    click(cx, o.window, "new-session");
    pick(cx, o, "draft-agent", "draft-agent-fake");
    pick(cx, o, "draft-where", "draft-where-folder");
}

fn until_label(cx: &mut TestAppContext, o: &Opened, id: &str, text: &str) {
    wait_until(cx, text, |cx| {
        present(cx, o.window, id) && label(cx, o.window, id) == text
    });
}

fn started(cx: &mut TestAppContext, o: &Opened) -> SessionId {
    wait_until(cx, "the draft to become a session", |cx| {
        !present(cx, o.window, "new-session-draft")
    });
    selected(cx, o)
}

fn composer_text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let composer = agents.read(cx).session(id).unwrap().composer.clone();
        composer.read(cx).value().to_string()
    })
}

/// US1, independent test: the choices reach the agent before the message.
#[gpui_kit::test]
fn a_model_and_an_effort_are_chosen_before_the_first_message(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-model", "model-1");
    assert!(!present(cx, o.window, "draft-model-menu"), "a model closes");
    until_label(cx, &o, "draft-model", "Model: Opus, Low");
    pick(cx, &o, "draft-model", "effort-1");
    assert!(present(cx, o.window, "draft-model-menu"), "an effort stays");
    until_label(cx, &o, "draft-model", "Model: Opus, High");
    // Closed by a press beside it, or on the button.
    click(cx, o.window, "draft-model");
    type_task(cx, o.window, "hello");
    let before = sent(&script).len();
    send_draft(cx, &o);
    let id = started(cx, &o);
    wait_idle(cx, &o, &id);
    // The early session of the draft shares the fake's values, so what is
    // current already is not sent twice; the message comes last.
    let all = sent(&script);
    assert_eq!(all[..2], ["model=opus", "effort=high"]);
    assert_eq!(all.last().unwrap(), "hello");
    assert_eq!(all.iter().filter(|c| *c == "hello").count(), 1);
    assert!(before >= 2);
    until_label(cx, &o, "composer-model", "Model: Opus, High");
}

/// US1.3, US2.7: another model has other options.
#[gpui_kit::test]
fn the_menu_follows_the_chosen_model(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-model", "effort-1");
    click(cx, o.window, "model-2");
    // Without an effort, and the one chosen before does not stop the message.
    until_label(cx, &o, "draft-model", "Model: Haiku");
    click(cx, o.window, "draft-model");
    assert!(!present(cx, o.window, "effort"));
    click(cx, o.window, "draft-model");
    type_task(cx, o.window, "hello");
    send_draft(cx, &o);
    let id = started(cx, &o);
    wait_idle(cx, &o, &id);
    assert_eq!(sent(&script).last().unwrap(), "hello");
}

/// US1.2, FR-001, FR-002: no agent starts in a folder that is not trusted,
/// and the list known from before shows.
#[gpui_kit::test]
fn an_untrusted_folder_shows_the_last_known_models(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let trust = |cx: &mut TestAppContext, on: bool| {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, on).unwrap();
            })
        })
    };
    trust(cx, false);
    open_draft(cx, &o);
    assert!(!present(cx, o.window, "draft-model"), "nothing is known");
    assert!(script.calls().is_empty(), "no agent started");
    click(cx, o.window, "draft-close");

    trust(cx, true);
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-model", "model-1");
    until_label(cx, &o, "draft-model", "Model: Opus, Low");
    // What is kept is the agent's own report, not the choice.
    let saved = cx.update(|cx| o.shell.read(cx).state.agent_options());
    assert_eq!(saved.len(), 1);
    assert!(saved[0].1.contains(r#""current":"default""#));
    assert!(!saved[0].1.contains("Secret"));
    click(cx, o.window, "draft-close");

    trust(cx, false);
    let opened = script.calls().len();
    open_draft(cx, &o);
    assert_eq!(label(cx, o.window, "draft-model"), "Model: Default, Low");
    pick(cx, &o, "draft-model", "model-1");
    assert_eq!(label(cx, o.window, "draft-model"), "Model: Opus, Low");
    let new = script.calls()[opened..].to_vec();
    assert!(!new.contains(&"session/new".to_owned()), "{new:?}");
}

/// US1.7, US1.8: nothing to choose is text, not a button.
#[gpui_kit::test]
fn without_models_or_in_a_terminal_there_is_no_button(cx: &mut TestAppContext) {
    let o = open_with(cx, Script::new(), "", |_| {});
    open_draft(cx, &o);
    wait_until(cx, "the agent's answer", |cx| {
        !present(cx, o.window, "draft-model-reading")
    });
    assert!(!present(cx, o.window, "draft-model"));

    let o = open_with(cx, script(), "", |_| {});
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-run", "draft-run-terminal");
    assert!(!present(cx, o.window, "draft-model"));
}

/// US1.5: a refused model sends nothing and keeps the message.
#[gpui_kit::test]
fn a_refused_model_gives_the_message_back(cx: &mut TestAppContext) {
    let mut script = script();
    script.refuse_config = vec!["model=opus".into()];
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "");
    wait_until(cx, "the model", |cx| {
        present(cx, o.window, "composer-model")
    });
    let agents = agents(cx, &o);
    // The choice and the message leave together, before the answer.
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.set_config(&id, "model", "opus", cx);
            a.send(&id, "hello".into(), cx).unwrap();
        })
    });
    wait_until(cx, "the line", |cx| {
        present(cx, o.window, "choice-refused-default")
    });
    assert_eq!(
        label(cx, o.window, "choice-refused"),
        "Fake did not take Opus. Your message was not sent."
    );
    assert_eq!(composer_text(cx, &o, &id), "hello");
    assert!(entries(cx, &o, &id).is_empty());
    assert_eq!(sent(&script), ["model=opus"]);
    assert_eq!(label(cx, o.window, "composer-model"), "Model: Default, Low");
    click(cx, o.window, "choice-refused-choose");
    assert!(present(cx, o.window, "model-menu"));
    assert_eq!(sent(&script), ["model=opus"], "nothing sent by a look");
    click(cx, o.window, "composer-model");
    click(cx, o.window, "choice-refused-default");
    wait_idle(cx, &o, &id);
    assert_eq!(sent(&script), ["model=opus", "hello"]);
    assert!(!present(cx, o.window, "choice-refused"));
    assert_eq!(composer_text(cx, &o, &id), "");
}

/// US1.5 for the first message, with an attachment.
#[gpui_kit::test]
fn a_first_message_comes_back_with_its_attachments(cx: &mut TestAppContext) {
    let mut script = script();
    script.refuse_config = vec!["effort=high".into()];
    let o = open_with(cx, script.clone(), "", |proj| {
        std::fs::write(proj.join("note.txt"), "a note").unwrap();
    });
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    let note = o.proj().join("note.txt");
    let start = StartSession {
        agent_id: "fake".into(),
        folder: o.proj(),
        workdir: SessionWorkdir::Project(o.proj()),
        run_mode: RunMode::Chat,
        task: "hello".into(),
        attachments: vec![coris_agent::check_file(1, &note)],
        setup: None,
        attempt: None,
        folders: Vec::new(),
        part: None,
        choices: vec![coris_agent::Choice {
            option: "effort".into(),
            value: "high".into(),
            name: "High".into(),
            kind: coris_agent::ConfigKind::Effort,
            kept: false,
        }],
    };
    let agents = agents(cx, &o);
    let id = with(cx, o.window, |w, cx| {
        let composer = o.shell.update(cx, |s, cx| s.new_composer("Fake", w, cx));
        agents
            .update(cx, |a, cx| a.start(start, composer, cx))
            .unwrap()
    });
    wait_until(cx, "the line", |cx| {
        present(cx, o.window, "choice-refused-default")
    });
    assert_eq!(composer_text(cx, &o, &id), "hello");
    let attached = cx.update(|cx| {
        let session = agents.read(cx).session(&id).unwrap();
        session
            .attachments
            .iter()
            .map(|a| a.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(attached, ["note.txt"]);
    assert!(!sent(&script).contains(&"hello".to_owned()));
}

/// The draft's own refusal: the button is back, and a line says so.
#[gpui_kit::test]
fn a_model_refused_in_the_draft_goes_back(cx: &mut TestAppContext) {
    let mut script = script();
    script.refuse_config = vec!["model=opus".into()];
    let o = open_with(cx, script, "", |_| {});
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-model", "model-1");
    wait_until(cx, "the line", |cx| present(cx, o.window, "choice-refused"));
    assert!(label(cx, o.window, "choice-refused").starts_with("Fake did not take Opus: "));
    assert_eq!(label(cx, o.window, "draft-model"), "Model: Default, Low");
    assert!(!present(cx, o.window, "choice-refused-default"));
}

/// US2, independent test, in each form (US2.1, 2.2, 2.4, 2.6).
#[gpui_kit::test]
fn the_agents_own_options_are_under_effort(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    start(cx, &o, "");
    wait_until(cx, "the model", |cx| {
        present(cx, o.window, "composer-model")
    });
    click(cx, o.window, "composer-model");
    assert_eq!(
        label(cx, o.window, "option-fast"),
        "Fast mode. Faster responses, off"
    );
    assert!(!present(cx, o.window, "option-secret"));
    assert!(!present(cx, o.window, "composer-model-faster"));
    click(cx, o.window, "option-fast");
    until_label(cx, &o, "composer-model-faster", "Fast mode: On");
    assert!(present(cx, o.window, "model-menu"), "the menu stays");
    assert_eq!(
        label(cx, o.window, "option-fast"),
        "Fast mode. Faster responses, on"
    );
    // Three values in a row, five in a list that unfolds.
    click(cx, o.window, "option-style-2");
    assert!(!present(cx, o.window, "option-window-4"));
    click(cx, o.window, "option-window");
    click(cx, o.window, "option-window-4");
    until_label(cx, &o, "option-window", "Window, W5");
    wait_until(cx, "the choices", |_| sent(&script).len() == 3);
    assert_eq!(sent(&script), ["fast=true", "style=long", "window=w5"]);
    click(cx, o.window, "option-fast");
    wait_until(cx, "the rocket to go", |cx| {
        !present(cx, o.window, "composer-model-faster")
    });
}

/// US2.3: a refused option goes back and says why.
#[gpui_kit::test]
fn a_refused_option_goes_back(cx: &mut TestAppContext) {
    let mut script = script();
    script.refuse_config = vec!["fast=true".into()];
    let o = open_with(cx, script, "", |_| {});
    start(cx, &o, "");
    wait_until(cx, "the model", |cx| {
        present(cx, o.window, "composer-model")
    });
    pick(cx, &o, "composer-model", "option-fast");
    wait_until(cx, "the line", |cx| present(cx, o.window, "choice-refused"));
    assert!(label(cx, o.window, "choice-refused").starts_with("Fake did not take Fast mode: "));
    assert!(present(cx, o.window, "model-menu"));
    assert_eq!(
        label(cx, o.window, "option-fast"),
        "Fast mode. Faster responses, off"
    );
    assert!(!present(cx, o.window, "choice-refused-default"));
}

/// R4: an agent that is back at its defaults gets the session's model.
#[gpui_kit::test]
fn a_session_opened_again_keeps_its_model(cx: &mut TestAppContext) {
    let mut script = script();
    script.resume_forgets_config = true;
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "");
    wait_until(cx, "the model", |cx| {
        present(cx, o.window, "composer-model")
    });
    pick(cx, &o, "composer-model", "model-1");
    until_label(cx, &o, "composer-model", "Model: Opus, Low");
    wait_until(cx, "the choice", |_| sent(&script).len() == 1);
    let agents = agents(cx, &o);
    cx.update(|cx| agents.update(cx, |a, cx| a.reconnect(&id, true, cx).unwrap()));
    wait_until(cx, "the session", |cx| {
        super::window_tests::state(cx, &o, &id) == SessionState::Idle
    });
    send(cx, &o, &id, "hello");
    wait_until(cx, "the message", |cx| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::User { state, .. } if *state == SendState::Sent))
    });
    assert_eq!(sent(&script), ["model=opus", "model=opus", "hello"]);
}

/// FR-008: attempts with another agent use its default, and a line says so.
#[gpui_kit::test]
fn the_choices_are_for_the_first_attempts_agent(cx: &mut TestAppContext) {
    let o = open_with(cx, script(), "", |_| {});
    click(cx, o.window, "new-session");
    pick(cx, &o, "draft-agent", "draft-agent-fake");
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    pick(cx, &o, "draft-model", "model-1");
    let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
    cx.update(|cx| {
        draft.update(cx, |d, _| {
            d.attempts = vec!["fake".into(), "codex".into()];
        })
    });
    let summary = cx.update(|cx| draft.read(cx).summary(cx));
    assert!(summary.contains("for Fake; other agents use their default"));
    let first = crate::new_session::Request {
        agent_id: "fake".into(),
        folder: o.proj(),
        run_mode: RunMode::Chat,
        worktree: Some(("task".into(), "main".into(), o.proj())),
        switch_to: None,
        task: "hello".into(),
        attachments: Vec::new(),
        attempt: None,
        folders: Vec::new(),
        choices: vec![coris_agent::Choice {
            option: "model".into(),
            value: "opus".into(),
            name: "Opus".into(),
            kind: coris_agent::ConfigKind::Model,
            kept: false,
        }],
    };
    let requests = cx.update(|cx| draft.read(cx).attempt_requests(first, &[]).unwrap());
    let choices: Vec<usize> = requests.iter().map(|r| r.choices.len()).collect();
    assert_eq!(choices, [1, 1, 0]);
}

/// "Choose Model…" opens the menu that is shown.
#[gpui_kit::test]
fn the_palette_opens_the_model_menu(cx: &mut TestAppContext) {
    let o = open_with(cx, script(), "", |_| {});
    assert!(!cx.update(|cx| o.shell.read(cx).has_models(cx)));
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    let choose = |cx: &mut TestAppContext| {
        with(cx, o.window, |w, cx| {
            o.shell.update(cx, |s, cx| s.choose_model(w, cx))
        });
        cx.run_until_parked();
    };
    let press = |cx: &mut TestAppContext, key: &'static str| {
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
    };
    choose(cx);
    assert!(present(cx, o.window, "draft-model-menu"));
    // By keyboard: the second model, then the menu again and out of it.
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "enter");
    until_label(cx, &o, "draft-model", "Model: Opus, Low");
    assert!(!present(cx, o.window, "draft-model-menu"));
    choose(cx);
    press(cx, "escape");
    assert!(!present(cx, o.window, "draft-model-menu"));
    send_draft(cx, &o);
    started(cx, &o);
    wait_until(cx, "the model", |cx| {
        present(cx, o.window, "composer-model")
    });
    choose(cx);
    assert!(present(cx, o.window, "model-menu"));
    // Three models and two efforts, then the switch.
    for _ in 0..6 {
        press(cx, "tab");
    }
    press(cx, "space");
    until_label(cx, &o, "composer-model-faster", "Fast mode: On");
    press(cx, "escape");
    assert!(!present(cx, o.window, "model-menu"));
}

/// US5, independent test: a command the agent does not offer is not sent,
/// and the line's button opens Coris's own control.
#[gpui_kit::test]
fn a_command_of_the_terminal_leads_to_coris_own_control(cx: &mut TestAppContext) {
    let mut script = script();
    script.logout = Some(FakeLogout::Leaves(Vec::new()));
    script.logins = vec![("own".into(), "Subscription".into(), false)];
    script.folders = true;
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    let prompts = |script: &Script| {
        let calls = script.calls();
        calls
            .iter()
            .filter(|c| c.starts_with("session/prompt:"))
            .count()
    };
    let opens = [
        ("/logout", "dialog"),
        ("/model", "model-menu"),
        ("/add-dir", "folders-menu"),
    ];
    for (typed, control) in opens {
        send(cx, &o, &id, typed);
        assert_eq!(
            label(cx, o.window, "own-control"),
            format!("Fake has no {typed} here. Coris has its own.")
        );
        assert_eq!(composer_text(cx, &o, &id), typed, "it stands there still");
        click(cx, o.window, "own-control-open");
        assert!(present(cx, o.window, control), "{typed}");
        assert!(!present(cx, o.window, "own-control"));
        assert_eq!(composer_text(cx, &o, &id), "");
        if control == "dialog" {
            click(cx, o.window, "dialog-cancel");
        }
    }
    assert_eq!(prompts(&script), 0);
    assert!(!script.calls().iter().any(|c| c == "logout"));
    // Text after it makes it a message, and the line goes once it is changed.
    send(cx, &o, &id, "/login");
    assert!(present(cx, o.window, "own-control"));
    send(cx, &o, &id, " to the site fails");
    wait_idle(cx, &o, &id);
    assert_eq!(prompts(&script), 1);
    assert!(!present(cx, o.window, "own-control"));
}

/// US5.2: the agent offers it itself.
#[gpui_kit::test]
fn a_command_the_agent_offers_is_sent(cx: &mut TestAppContext) {
    let mut script = script();
    script = script.after_prompt(vec![Step::Commands(vec![(
        "logout".into(),
        "Log out".into(),
        None,
    )])]);
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "hello");
    wait_idle(cx, &o, &id);
    let agents = agents(cx, &o);
    wait_until(cx, "the commands", |cx| {
        cx.update(|cx| {
            !agents
                .read(cx)
                .session(&id)
                .unwrap()
                .info
                .commands
                .is_empty()
        })
    });
    send(cx, &o, &id, "/logout ");
    wait_until(cx, "the message", |_| {
        sent(&script).iter().any(|c| c.trim() == "/logout")
    });
    assert!(!present(cx, o.window, "own-control"));
}

/// US5.1 in the draft: no session starts for it.
#[gpui_kit::test]
fn the_draft_does_not_send_a_command_of_the_terminal(cx: &mut TestAppContext) {
    let mut script = script();
    script.logout = Some(FakeLogout::Leaves(Vec::new()));
    let o = open_with(cx, script.clone(), "", |_| {});
    open_draft(cx, &o);
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    type_task(cx, o.window, "/fast");
    send_draft(cx, &o);
    assert_eq!(
        label(cx, o.window, "own-control"),
        "Fake has no /fast here. Coris has its own."
    );
    click(cx, o.window, "own-control-open");
    assert!(present(cx, o.window, "draft-model-menu"));
    assert!(!present(cx, o.window, "own-control"));
    assert!(present(cx, o.window, "new-session-draft"));
    let agents = agents(cx, &o);
    assert!(cx.update(|cx| agents.read(cx).sessions().is_empty()));
    click(cx, o.window, "draft-model");
    let task = cx.update(|cx| {
        let draft = o.shell.read(cx).draft.clone().unwrap();
        draft.read(cx).task.clone()
    });
    with(cx, o.window, |w, cx| {
        let handle = gpui_kit::Focusable::focus_handle(task.read(cx), cx);
        w.focus(&handle, cx);
    });
    type_task(cx, o.window, "/logout");
    send_draft(cx, &o);
    click(cx, o.window, "own-control-open");
    assert!(present(cx, o.window, "dialog"));
}

/// US1.2: the draft says why nothing is there, and trusting the folder from
/// it starts the agent.
#[gpui_kit::test]
fn a_draft_in_an_untrusted_folder_says_so_and_trusts_it(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    let root = cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            let root = s.workspace.projects[0].root.clone();
            s.state.set_trusted(&root, false).unwrap();
            root
        })
    });
    open_draft(cx, &o);
    assert_eq!(
        label(cx, o.window, "draft-untrusted"),
        "proj is not trusted yet. Trust it to see Fake\u{2019}s models and skills."
    );
    click(cx, o.window, "draft-trust");
    assert!(present(cx, o.window, "brings-list"));
    click(cx, o.window, "dialog-cancel");
    assert!(script.calls().is_empty(), "no agent started");
    assert!(!cx.update(|cx| o.shell.read(cx).is_trusted_folder(&root)));

    click(cx, o.window, "draft-trust");
    click(cx, o.window, "dialog-confirm");
    until_label(cx, &o, "draft-model", "Model: Default, Low");
    assert!(!present(cx, o.window, "draft-untrusted"));
    assert!(cx.update(|cx| o.shell.read(cx).is_trusted_folder(&root)));
}
