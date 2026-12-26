//! Window tests of the chip of a running app and "Check in Browser" (`088`).

use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

use coris_agent::mcp::browser::{COMMAND, NAME, request};
use coris_agent::testing::{Script, Step};
use coris_agent::{SessionId, SessionState, ToolStatus};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, px, size};
use serde_json::json;

use crate::agent_sessions::window_tests::{
    agents, focus_composer, open_with, repo, send, set_user_mcp, start, trust_all_mcp, wait_idle,
    wait_until,
};
use crate::files::tests::{Opened, write};
use crate::git_panel::tests::{click, label, present, with};
use crate::mcp_popover::tests::{fill, press};
use crate::menus::CheckInBrowser;
use crate::menus::tests::{available, dispatch};

const RUN: &str = "[run]\nweb = \"serve --port $PORT\"\n";
const BOTH: &str = "[run]\nweb = \"serve --port $PORT\"\napi = \"api --port $PORT\"\n";

/// A folder whose commands are `config`, in terminals that run nothing.
fn open(cx: &mut TestAppContext, script: Script, config: &str) -> (Opened, SessionId) {
    let o = open_with(cx, script, "", |proj| {
        repo(proj);
        write(proj, ".coris/worktree.toml", config);
    });
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.terminals.factory = crate::terminal_view::cat_factory();
        })
    });
    let id = start(cx, &o, "");
    wait_idle(cx, &o, &id);
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            let folder = &s.workspace.projects[0].root;
            let config = coris_project::worktree_config::WorktreeConfig::read(folder);
            let key = config.unwrap().unwrap().commands_key();
            s.state.approve_commands(folder, &key).unwrap();
        })
    });
    (o, id)
}

fn free_port() -> u16 {
    let free = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    free.local_addr().unwrap().port()
}

/// The session runs the command `name` on a free port.
fn run(cx: &mut TestAppContext, o: &Opened, id: &SessionId, name: &str) -> u16 {
    let port = free_port();
    run_on(cx, o, id, name, port);
    port
}

fn run_on(cx: &mut TestAppContext, o: &Opened, id: &SessionId, name: &str, port: u16) {
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            let workdir = a.session(id).unwrap().info.workdir.dir().to_path_buf();
            assert_eq!(a.ports.pick(&workdir, name, |p| p == port), port);
        })
    });
    let (shell, id, name) = (o.shell.clone(), id.clone(), name.to_owned());
    with(cx, o.window, |w, cx| {
        shell.update(cx, |s, cx| {
            s.run_command(&id, &name, w, cx);
            s.select_center(crate::CenterTab::Chat, cx);
        })
    });
    cx.run_until_parked();
}

/// Something listens on `port` from now on, and Coris saw it.
fn listen(cx: &mut TestAppContext, port: u16) -> TcpListener {
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    listener
}

fn text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agents(cx, o);
    cx.update(|cx| {
        let s = agents.read(cx).session(id).unwrap();
        s.composer.read(cx).value().to_string()
    })
}

fn prompts(log: &Script) -> usize {
    (log.calls().iter())
        .filter(|c| c.starts_with("session/prompt:"))
        .count()
}

#[gpui_kit::test]
fn the_chip_follows_the_app(cx: &mut TestAppContext) {
    let (o, id) = open(cx, Script::new(), RUN);
    let port = run(cx, &o, &id, "web");
    assert_eq!(label(cx, o.window, "run-starting"), "web is starting");
    assert!(present(cx, o.window, "run-stop"));
    for part in ["run-open", "run-check", "run-more"] {
        assert!(!present(cx, o.window, part), "{part}");
    }

    let app = listen(cx, port);
    assert_eq!(label(cx, o.window, "run-open"), format!("web :{port}"));
    assert_eq!(label(cx, o.window, "run-check"), "Check in Browser");
    assert_eq!(label(cx, o.window, "run-stop"), "Stop web");
    assert!(!present(cx, o.window, "run-more"));
    click(cx, o.window, "run-open");
    let url = format!("http://localhost:{port}");
    assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));

    drop(app);
    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert!(present(cx, o.window, "run-starting"));
    click(cx, o.window, "run-stop");
    assert!(present(cx, o.window, "run-button"));
}

#[gpui_kit::test]
fn a_narrow_header_moves_the_words_into_the_menu(cx: &mut TestAppContext) {
    let (o, id) = open(cx, Script::new(), RUN);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    assert!(present(cx, o.window, "run-check"));
    cx.simulate_window_resize(o.window.into(), size(px(860.), px(700.)));
    cx.run_until_parked();
    for part in ["run-check", "run-stop"] {
        assert!(!present(cx, o.window, part), "{part}");
    }
    assert!(present(cx, o.window, "run-open"));
    click(cx, o.window, "run-more");
    let items =
        ["open", "check", "stop"].map(|i| label(cx, o.window, &format!("run-menu-{i}-{port}")));
    assert_eq!(items, ["Open in Your Browser", "Check in Browser", "Stop"]);
    // The keys are the menu's: the second item, by Tab and Enter.
    press(cx, &o, "tab");
    press(cx, &o, "tab");
    press(cx, &o, "enter");
    assert!(!present(cx, o.window, "run-menu"));
    assert_eq!(text(cx, &o, &id), request(port));

    click(cx, o.window, "run-more");
    press(cx, &o, "escape");
    assert!(!present(cx, o.window, "run-menu"));
    // And back to the message box.
    with(cx, o.window, |w, cx| w.input("!", cx));
    assert_eq!(text(cx, &o, &id), format!("{}!", request(port)));

    cx.simulate_window_resize(o.window.into(), size(px(1600.), px(700.)));
    cx.run_until_parked();
    assert!(present(cx, o.window, "run-check"));
}

#[gpui_kit::test]
fn with_two_apps_the_menu_has_both_and_the_command_asks(cx: &mut TestAppContext) {
    let (o, id) = open(cx, Script::new(), BOTH);
    let web = run(cx, &o, &id, "web");
    let _web = listen(cx, web);
    // The other command can be started from here.
    assert!(present(cx, o.window, "run-check"));
    click(cx, o.window, "run-more");
    assert!(present(cx, o.window, "run-menu-api"));
    press(cx, &o, "escape");

    let api = run(cx, &o, &id, "api");
    assert_eq!(label(cx, o.window, "run-open"), format!("web :{web} +1"));
    assert!(!present(cx, o.window, "run-check"));
    click(cx, o.window, "run-more");
    assert!(present(cx, o.window, &format!("run-menu-check-{web}")));
    assert!(!present(cx, o.window, &format!("run-menu-check-{api}")));
    assert!(present(cx, o.window, &format!("run-menu-stop-{api}")));
    press(cx, &o, "escape");
    // Only one listens: no question.
    dispatch(cx, &o, CheckInBrowser);
    assert_eq!(text(cx, &o, &id), request(web));

    let _api = listen(cx, api);
    dispatch(cx, &o, CheckInBrowser);
    assert!(present(cx, o.window, "run-menu"));
    click(cx, o.window, &format!("run-menu-check-{api}"));
    assert_eq!(
        text(cx, &o, &id),
        format!("{}\n{}", request(web), request(api))
    );
}

#[gpui_kit::test]
fn a_press_puts_the_request_in_the_message_box_and_sends_nothing(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["It works."])]);
    let (o, id) = open(cx, script.clone(), RUN);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    click(cx, o.window, "run-check");
    assert_eq!(text(cx, &o, &id), request(port));
    // Twice is once, and the keys are the message box's.
    click(cx, o.window, "run-check");
    assert_eq!(text(cx, &o, &id), request(port));
    assert_eq!(prompts(&script), 0);
    press(cx, &o, "enter");
    wait_until(cx, "the message", |_| prompts(&script) == 1);
    wait_idle(cx, &o, &id);

    focus_composer(cx, &o, &id);
    with(cx, o.window, |w, cx| w.input("Also with no amount.", cx));
    click(cx, o.window, "run-check");
    let both = format!("Also with no amount.\n{}", request(port));
    assert_eq!(text(cx, &o, &id), both);
    assert_eq!(prompts(&script), 1);
}

#[gpui_kit::test]
fn while_the_agent_works_the_request_is_queued(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("hold", vec![Step::WaitFor("hold".into())])
        .on_prompt("*", vec![Step::say("", &["It works."])]);
    let (o, id) = open(cx, script.clone(), RUN);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    send(cx, &o, &id, "hold");
    wait_until(cx, "the turn", |_| prompts(&script) == 1);
    click(cx, o.window, "run-check");
    press(cx, &o, "enter");
    assert_eq!(prompts(&script), 1);
    let agents = agents(cx, &o);
    let queued = cx.update(|cx| {
        agents
            .read(cx)
            .session(&id)
            .unwrap()
            .info
            .queue
            .rows()
            .len()
    });
    assert_eq!(queued, 1);
    script.release("hold");
    wait_until(cx, "the request", |_| prompts(&script) == 2);
}

#[gpui_kit::test]
fn sessions_of_one_working_copy_share_the_app(cx: &mut TestAppContext) {
    let (o, first) = open(cx, Script::new(), RUN);
    assert!(!available(cx, &o, &CheckInBrowser));
    let port = run(cx, &o, &first, "web");
    assert!(
        !available(cx, &o, &CheckInBrowser),
        "it does not listen yet"
    );
    let _app = listen(cx, port);
    assert!(available(cx, &o, &CheckInBrowser));

    let second = start(cx, &o, "");
    wait_idle(cx, &o, &second);
    assert_eq!(label(cx, o.window, "run-open"), format!("web :{port}"));
    dispatch(cx, &o, CheckInBrowser);
    assert_eq!(text(cx, &o, &second), request(port));
    assert_eq!(text(cx, &o, &first), "");

    // The app of another working copy is not this session's.
    let agents = agents(cx, &o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.runs[0].workdir = Path::new("/elsewhere").into();
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!available(cx, &o, &CheckInBrowser));
    assert!(present(cx, o.window, "run-button"));
}

fn is_browser(cx: &mut TestAppContext, o: &Opened, name: &str) -> bool {
    o.shell.update(cx, |s, _| {
        let rows = s.mcp_rows();
        let row = rows.iter().find(|r| r.server.entry.name == name).unwrap();
        s.is_browser(&row.server)
    })
}

fn servers(list: serde_json::Value) -> impl Fn(&mut TestAppContext, &Opened) {
    move |cx, o| set_user_mcp(cx, o, list.clone())
}

/// A server the user has as the browser and trusts.
fn with_browser(cx: &mut TestAppContext, o: &Opened) {
    servers(json!([{ "name": NAME, "command": "/bin/sh" }]))(cx, o);
    trust_all_mcp(cx, o);
    o.shell.update(cx, |s, cx| {
        let server = s.mcp_rows()[0].server.clone();
        s.keep_as_browser(&server, cx);
        s.refresh_mcp(cx);
    });
}

/// US2's independent test: from no browser to a sent request.
#[gpui_kit::test]
fn a_browser_is_offered_added_and_the_request_waits_for_it(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["It works."])]);
    let (o, id) = open(cx, script.clone(), RUN);
    crate::mcp_view::tests::fake(&o, cx, false);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    click(cx, o.window, "run-check");
    assert!(present(cx, o.window, "check-offer"));
    assert_eq!(text(cx, &o, &id), request(port));
    // There is none to use.
    assert!(!present(cx, o.window, "check-use"));
    // Esc and "Not now" close it, and nothing is kept.
    press(cx, &o, "escape");
    assert!(!present(cx, o.window, "check-offer"));
    click(cx, o.window, "run-check");
    click(cx, o.window, "check-close");
    assert!(!present(cx, o.window, "check-offer"));

    click(cx, o.window, "run-check");
    click(cx, o.window, "check-add");
    let agents = agents(cx, &o);
    let form = cx.update(|cx| {
        let s = agents.read(cx).session(&id).unwrap();
        let form = s.mcp.add.as_ref().unwrap();
        [&form.name, &form.value].map(|i| i.read(cx).value().to_string())
    });
    assert_eq!(form, [NAME, COMMAND]);
    assert!(!present(cx, o.window, "mcp-add-caution"));
    fill(cx, &o, &id, NAME, "/bin/sh --user-data-dir=/me");
    assert!(label(cx, o.window, "mcp-add-caution").contains("the browser you use yourself"));
    // Cancel: nothing was written, the card is still there.
    click(cx, o.window, "mcp-add-cancel");
    press(cx, &o, "escape");
    assert_eq!(o.shell.update(cx, |s, _| s.mcp_rows().len()), 0);
    click(cx, o.window, "check-add");
    fill(cx, &o, &id, NAME, "/bin/sh --isolated");
    click(cx, o.window, "mcp-add-submit");
    assert!(is_browser(cx, &o, NAME));
    assert!(!present(cx, o.window, "mcp-popover"));
    assert!(!present(cx, o.window, "check-offer"));
    assert_eq!(text(cx, &o, &id), request(port));
    assert_eq!(label(cx, o.window, "servers-changed-name-0"), "+ browser");
    assert_eq!(prompts(&script), 0);

    // Enter while the session reloads sends once the agent is back, and the
    // next message after that turn; the keys are the message box's again.
    let of = id.clone();
    cx.update(|cx| agents.update(cx, |a, cx| a.reconnect(&of, true, cx).unwrap()));
    with(cx, o.window, |w, cx| {
        let session = agents.read(cx).session(&of).unwrap();
        assert_eq!(session.info.state, SessionState::Starting);
        w.press("enter", cx);
    });
    let first = cx.update(|cx| {
        agents.update(cx, |a, cx| {
            let starting = a.session(&of).unwrap().info.state == SessionState::Starting;
            a.send_message(&of, "And hurry.".into(), false, cx).unwrap();
            let queued = a.session(&of).unwrap().info.queue.rows().len();
            assert!(!starting || queued == 1, "the first is not replaced");
            prompts(&script)
        })
    });
    assert_eq!(first, 0);
    wait_until(cx, "both", |_| prompts(&script) == 2);
    let calls = script.calls();
    let mut sent = calls.iter().filter(|c| c.starts_with("session/prompt:"));
    assert!(sent.next().unwrap().contains(&request(port)));
    assert!(sent.next().unwrap().contains("And hurry."));
    wait_idle(cx, &o, &id);
    assert!(!present(cx, o.window, "servers-changed"));
    assert_eq!(text(cx, &o, &id), "");

    // The form shows the one there is.
    with(cx, o.window, |w, cx| {
        agents.update(cx, |a, cx| {
            a.open_mcp(&id, crate::mcp_popover::McpPage::List, w, cx);
            a.open_mcp_add(&id, w, cx);
        })
    });
    cx.run_until_parked();
    click(cx, o.window, "mcp-add-browser");
    assert_eq!(
        label(cx, o.window, "mcp-add-installed"),
        "Installed as \u{201c}browser\u{201d} \u{b7} User"
    );
    assert!(!present(cx, o.window, "mcp-add-submit"));
    click(cx, o.window, "mcp-add-show");
    assert!(present(cx, o.window, "mcp-page"));
}

#[gpui_kit::test]
fn one_the_user_has_is_remembered_until_its_command_changes(cx: &mut TestAppContext) {
    let (o, id) = open(cx, Script::new(), RUN);
    crate::mcp_view::tests::fake(&o, cx, false);
    servers(json!([
        { "name": "browser", "command": "/bin/sh" },
        { "name": "web-driver", "command": "/bin/sh", "args": ["--a"] },
    ]))(cx, &o);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    click(cx, o.window, "run-check");
    // Never by its name.
    assert!(present(cx, o.window, "check-offer"));
    click(cx, o.window, "check-use");
    assert_eq!(
        label(cx, o.window, "check-choice-1"),
        "web-driver, User \u{b7} /bin/sh --a"
    );
    click(cx, o.window, "check-choice-1");
    assert!(is_browser(cx, &o, "web-driver") && !is_browser(cx, &o, "browser"));

    // Its trust is a question of its own.
    assert!(
        label(cx, o.window, "check-untrusted")
            .starts_with("\u{201c}web-driver\u{201d} is not trusted yet")
    );
    click(cx, o.window, "check-trust");
    assert!(present(cx, o.window, "dialog-mcp-caution"));
    click(cx, o.window, "dialog-confirm");
    cx.run_until_parked();
    assert!(!present(cx, o.window, "check-untrusted"));
    click(cx, o.window, "run-check");
    assert!(!present(cx, o.window, "check-offer"));

    servers(json!([{ "name": "web-driver", "command": "/bin/sh", "args": ["--b"] }]))(cx, &o);
    click(cx, o.window, "run-check");
    assert!(present(cx, o.window, "check-offer"));
    assert_eq!(text(cx, &o, &id), request(port));
}

#[gpui_kit::test]
fn a_browser_that_cannot_start_or_be_handed_over_says_why(cx: &mut TestAppContext) {
    let (o, id) = open(cx, Script::new(), RUN);
    crate::mcp_view::tests::fake(&o, cx, false);
    with_browser(cx, &o);
    let port = run(cx, &o, &id, "web");
    let _app = listen(cx, port);
    click(cx, o.window, "run-check");
    for part in ["check-offer", "check-untrusted", "check-failed"] {
        assert!(!present(cx, o.window, part), "{part}");
    }

    servers(json!([{ "name": NAME, "command": "no-such-program" }]))(cx, &o);
    trust_all_mcp(cx, &o);
    o.shell.update(cx, |s, cx| {
        let server = s.mcp_rows()[0].server.clone();
        s.keep_as_browser(&server, cx);
    });
    click(cx, o.window, "run-check");
    assert_eq!(
        label(cx, o.window, "check-failed"),
        "MCP server \u{201c}browser\u{201d} failed to start. no-such-program was not found. \
         The agent has no browser in this session."
    );
    click(cx, o.window, "check-settings");
    assert!(present(cx, o.window, "mcp-page"));

    // An agent that takes no servers cannot get one.
    let agents = agents(cx, &o);
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.session_mut(&id).unwrap().info.caps.mcp_stdio = false;
        })
    });
    dispatch(cx, &o, CheckInBrowser);
    assert_eq!(label(cx, o.window, "check-close"), "Close");
    assert!(!present(cx, o.window, "check-add") && !present(cx, o.window, "check-use"));
}

#[gpui_kit::test]
fn a_stopped_app_is_named_before_sending_and_nothing_starts_it(cx: &mut TestAppContext) {
    let script = Script::new().on_prompt("*", vec![Step::say("", &["It does not open."])]);
    let (o, id) = open(cx, script.clone(), RUN);
    with_browser(cx, &o);
    let port = run(cx, &o, &id, "web");
    let app = listen(cx, port);
    click(cx, o.window, "run-check");
    assert!(!present(cx, o.window, "check-stopped"));
    click(cx, o.window, "run-stop");
    drop(app);
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(label(cx, o.window, "check-stopped"), "web is not running");
    let agents = agents(cx, &o);
    let runs = |cx: &mut TestAppContext| cx.update(|cx| agents.read(cx).runs.len());
    assert_eq!(runs(cx), 0);
    click(cx, o.window, "check-run");
    assert_eq!(runs(cx), 1);
    with(cx, o.window, |_, cx| {
        o.shell
            .update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx))
    });
    cx.run_until_parked();
    assert!(!present(cx, o.window, "check-stopped"));

    // It can be sent all the same.
    click(cx, o.window, "run-stop");
    assert!(present(cx, o.window, "check-stopped"));
    focus_composer(cx, &o, &id);
    press(cx, &o, "enter");
    wait_until(cx, "the request", |_| prompts(&script) == 1);
    assert!(!present(cx, o.window, "check-stopped"));
}

#[gpui_kit::test]
fn an_app_that_ends_under_the_agent_says_so(cx: &mut TestAppContext) {
    let script = Script::new()
        .on_prompt("hold", vec![Step::WaitFor("hold".into())])
        .on_prompt("*", vec![Step::WaitFor("check".into())]);
    let (o, id) = open(cx, script.clone(), RUN);
    with_browser(cx, &o);
    // Ends with 1 at the first line it reads.
    o.shell.update(cx, |s, _| {
        s.terminals.factory =
            crate::terminal_view::program_factory("sh", &["-c", "read line; exit 1"]);
    });
    let agents = agents(cx, &o);
    let end = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let terminals = &o.shell.read(cx).terminals;
            let pane = terminals.tabs.last().unwrap().pane.read(cx);
            pane.terminal.write(b"\n");
        });
        wait_until(cx, "the end", |cx| {
            // The pane waits a moment for the rest of a burst.
            cx.executor().advance_clock(Duration::from_millis(5));
            cx.run_until_parked();
            cx.update(|cx| agents.read(cx).runs.is_empty())
        });
    };

    // A turn about something else.
    let port = run(cx, &o, &id, "web");
    send(cx, &o, &id, "hold");
    wait_until(cx, "the turn", |_| prompts(&script) == 1);
    end(cx);
    assert!(!present(cx, o.window, "check-ended"));
    script.release("hold");
    wait_idle(cx, &o, &id);

    run_on(cx, &o, &id, "web", port);
    let _app = listen(cx, port);
    click(cx, o.window, "run-check");
    press(cx, &o, "enter");
    wait_until(cx, "the turn", |_| prompts(&script) == 2);
    end(cx);
    assert_eq!(
        label(cx, o.window, "check-ended"),
        "web has stopped. It ended with code 1 while the agent was looking at it."
    );
    let terminals = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).terminals.tabs.len());
    let before = terminals(cx);
    click(cx, o.window, "check-output");
    assert!(cx.update(|cx| o.shell.read(cx).center == crate::CenterTab::Terminal));
    assert_eq!(terminals(cx), before);
    with(cx, o.window, |_, cx| {
        o.shell
            .update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx))
    });
    cx.run_until_parked();
    click(cx, o.window, "check-again");
    assert_eq!(terminals(cx), before + 1);
    with(cx, o.window, |_, cx| {
        o.shell
            .update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx))
    });
    cx.run_until_parked();
    assert!(!present(cx, o.window, "check-ended"));
    script.release("check");
}

#[gpui_kit::test]
fn an_app_that_does_not_answer_the_agent_says_so(cx: &mut TestAppContext) {
    let port = free_port();
    let refused = |port: u16| {
        let url = format!("http://localhost:{port}");
        Step::mcp_call(
            &format!("t{port}"),
            "mcp__browser__browser_navigate",
            json!({ "url": url }),
            ToolStatus::Failed,
            &format!("Error: page.goto: net::ERR_CONNECTION_REFUSED at {url}/"),
            None,
        )
    };
    let script = Script::new()
        .on_prompt("other", refused(1))
        .on_prompt("*", refused(port));
    let (o, id) = open(cx, script.clone(), RUN);
    with_browser(cx, &o);
    run_on(cx, &o, &id, "web", port);
    // Not a port Coris gave.
    send(cx, &o, &id, "other");
    wait_idle(cx, &o, &id);
    assert!(!present(cx, o.window, "check-silent"));

    send(cx, &o, &id, "look at it");
    wait_idle(cx, &o, &id);
    assert_eq!(
        label(cx, o.window, "check-silent"),
        format!("localhost:{port} does not answer. web runs, but nothing answers on its port.")
    );
    click(cx, o.window, "check-open");
    let url = format!("http://localhost:{port}");
    assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));
    click(cx, o.window, "check-dismiss");
    assert!(!present(cx, o.window, "check-silent"));

    // The next message takes it away.
    send(cx, &o, &id, "look again");
    wait_idle(cx, &o, &id);
    assert!(present(cx, o.window, "check-silent"));
    send(cx, &o, &id, "other");
    assert!(!present(cx, o.window, "check-silent"));
}
