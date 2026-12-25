//! Window tests of logging an agent in and out (`085` US3).

use coris_agent::Notice;
use coris_agent::testing::{FakeAccount, FakeLogout, Script, Step};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::window_tests::{
    agents, entries, open_second_with, open_with, start, wait_idle, wait_until,
};
use super::*;
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};
use crate::terminals::tests as terminals;
use crate::testing::tests::toasts;

const MAX: &str = "agent-account-0";

fn max() -> FakeAccount {
    FakeAccount {
        label: "Fake Max".into(),
        email: Some("ada@example.com".into()),
        organization: Some("Example".into()),
        ..FakeAccount::default()
    }
}

/// An agent with an account, a login of its own and one in a terminal.
fn script() -> Script {
    let mut script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    script.accounts = Some(vec![max()]);
    script.logins = vec![
        ("own".into(), "Subscription".into(), false),
        ("console".into(), "Console".into(), true),
    ];
    script.logout = Some(FakeLogout::Leaves(Vec::new()));
    script
}

fn count(script: &Script, call: &str) -> usize {
    script.calls().iter().filter(|c| *c == call).count()
}

fn until_label(cx: &mut TestAppContext, o: &Opened, id: &str, text: &str) {
    wait_until(cx, text, |cx| {
        present(cx, o.window, id) && label(cx, o.window, id) == text
    });
}

/// A session, and the panel open at its agent.
fn open_panel(cx: &mut TestAppContext, o: &Opened) -> SessionId {
    let id = start(cx, o, "hello");
    wait_idle(cx, o, &id);
    click(cx, o.window, "agent-usage-fake");
    id
}

fn agents_dir(cx: &mut TestAppContext, o: &Opened) -> PathBuf {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).agents_dir.clone())
}

#[gpui_kit::test]
fn the_panel_shows_the_account_and_only_the_dialog_logs_out(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    open_panel(cx, &o);
    until_label(cx, &o, MAX, "Fake Max \u{b7} Example. ada@example.com");
    assert!(!present(cx, o.window, "agent-usage-login-fake"));

    // Cancel has the focus: Enter sends nothing, nor does the button.
    click(cx, o.window, "agent-account-logout");
    let text = label(cx, o.window, "dialog-text");
    assert!(text.contains("also in your terminal"), "{text}");
    assert!(!text.contains("working"), "{text}");
    with(cx, o.window, |w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert!(!present(cx, o.window, "dialog"));
    click(cx, o.window, "agent-account-logout");
    click(cx, o.window, "dialog-cancel");
    assert_eq!(count(&script, "auth/logout"), 0);

    click(cx, o.window, "agent-account-logout");
    click(cx, o.window, "dialog-confirm");
    let out = "Not logged in. Fake cannot answer until you log in.";
    until_label(cx, &o, MAX, out);
    assert!(present(cx, o.window, "agent-usage-login-fake"));
    assert!(!present(cx, o.window, "agent-account-logout"));
    assert_eq!(count(&script, "auth/logout"), 1);
}

#[gpui_kit::test]
fn the_dialog_counts_the_working_sessions_of_every_window(cx: &mut TestAppContext) {
    let mut busy = script();
    busy.prompts = vec![("*".into(), vec![Step::WaitCancel])];
    let o1 = open_with(cx, busy.clone(), "", |_| {});
    let o2 = open_second_with(cx, &o1, busy);
    for o in [&o1, &o2] {
        let id = start(cx, o, "work");
        wait_until(cx, "the turn", |cx| {
            super::window_tests::state(cx, o, &id) == SessionState::Running
        });
    }
    click(cx, o1.window, "agent-usage-fake");
    wait_until(cx, "the account", |cx| present(cx, o1.window, MAX));
    click(cx, o1.window, "agent-account-logout");
    let text = label(cx, o1.window, "dialog-text");
    assert!(
        text.contains("2 sessions are working and may stop with an error."),
        "{text}"
    );
}

#[gpui_kit::test]
fn a_key_that_stays_says_where_it_comes_from(cx: &mut TestAppContext) {
    let mut script = script();
    script.logout = Some(FakeLogout::Leaves(vec![FakeAccount {
        label: "API key".into(),
        description: Some("apiKeyHelper".into()),
        ..FakeAccount::default()
    }]));
    let o = open_with(cx, script, "", |_| {});
    open_panel(cx, &o);
    wait_until(cx, "the account", |cx| present(cx, o.window, MAX));
    click(cx, o.window, "agent-account-logout");
    click(cx, o.window, "dialog-confirm");
    let left = "API key. From apiKeyHelper. Logging out does not remove it.";
    until_label(cx, &o, MAX, left);
    assert!(!present(cx, o.window, "agent-account-logout"));
}

#[gpui_kit::test]
fn a_logout_that_fails_says_so_and_try_again_asks_again(cx: &mut TestAppContext) {
    let mut script = script();
    script.logout = Some(FakeLogout::Fails("no network".into()));
    let o = open_with(cx, script.clone(), "", |_| {});
    open_panel(cx, &o);
    wait_until(cx, "the account", |cx| present(cx, o.window, MAX));
    click(cx, o.window, "agent-account-logout");
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the toast", |cx| {
        toasts(cx, &o) == ["Fake could not log out"]
    });
    assert!(label(cx, o.window, MAX).starts_with("Fake Max"));
    click(cx, o.window, "toast-0-action");
    assert!(present(cx, o.window, "dialog"));
    assert_eq!(count(&script, "auth/logout"), 1);
}

#[gpui_kit::test]
fn an_agent_that_reports_and_offers_nothing_has_no_account(cx: &mut TestAppContext) {
    let quiet = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    let o = open_with(cx, quiet, "", |_| {});
    open_panel(cx, &o);
    assert!(present(cx, o.window, "agent-usage-popover"));
    assert!(!present(cx, o.window, "agent-usage-account"));
}

#[gpui_kit::test]
fn the_panel_starts_no_agent_and_log_in_starts_it_in_coriss_folder(cx: &mut TestAppContext) {
    let script = script();
    let o = open_with(cx, script.clone(), "", |_| {});
    click(cx, o.window, "agent-usage-fake");
    assert!(present(cx, o.window, "agent-account-logout"));
    assert!(!present(cx, o.window, MAX));
    assert!(script.calls().is_empty());

    click(cx, o.window, "agent-account-login");
    wait_until(cx, "the ways to log in", |cx| {
        present(cx, o.window, "agent-login-menu")
    });
    assert_eq!(label(cx, o.window, "agent-login-0"), "Subscription");
    assert_eq!(label(cx, o.window, "agent-login-1"), "Console");
    let (dir, agents) = (agents_dir(cx, &o), agents(cx, &o));
    let started = cx.update(|cx| agents.read(cx).started_in.clone());
    assert_eq!(started, Some(dir));
    assert_eq!(count(&script, "authenticate"), 0);

    click(cx, o.window, "agent-login-0");
    wait_until(cx, "the login", |_| count(&script, "authenticate") == 1);
    assert!(!present(cx, o.window, "agent-login-menu"));
}

#[gpui_kit::test]
fn one_way_to_log_in_starts_at_once_and_the_notice_follows(cx: &mut TestAppContext) {
    let mut script = script();
    script.logins.clear();
    script.login = true;
    let o = open_with(cx, script.clone(), "", |_| {});
    let id = start(cx, &o, "hello");
    let needed = |cx: &mut TestAppContext, done: bool| {
        entries(cx, &o, &id)
            .iter()
            .any(|e| matches!(e, Entry::Notice(Notice::LoginNeeded { done: d, .. }) if *d == done))
    };
    wait_until(cx, "the notice", |cx| needed(cx, false));
    wait_until(cx, "the sidebar", |cx| {
        present(cx, o.window, "agent-usage-login-fake")
    });
    click(cx, o.window, "agent-usage-fake");
    click(cx, o.window, "agent-account-login");
    wait_until(cx, "the notice to follow", |cx| needed(cx, true));
    assert_eq!(count(&script, "authenticate"), 1);
    wait_until(cx, "the panel to follow", |cx| {
        label(cx, o.window, MAX).starts_with("Fake Max")
    });
    assert!(!present(cx, o.window, "agent-usage-login-fake"));
}

/// A script in the folder the terminal starts in stands for the agent's
/// login.
#[gpui_kit::test]
fn a_login_in_a_terminal_runs_in_coriss_folder_and_is_followed(cx: &mut TestAppContext) {
    let mut script = script();
    script.logins.remove(0);
    let o = open_with(cx, script.clone(), "", |_| {});
    open_panel(cx, &o);
    wait_until(cx, "the account", |cx| present(cx, o.window, MAX));
    let dir = agents_dir(cx, &o);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("login"), "pwd -P > ran\n").unwrap();
    terminals::use_program(cx, &o, "/bin/sh", &["login"]);
    let before = count(&script, "auth/status");
    click(cx, o.window, "agent-account-login");
    // An earlier question of the panel may still be on its way: the file too.
    let ran = || std::fs::read_to_string(dir.join("ran")).unwrap_or_default();
    terminals::wait_until(cx, "the agent to be asked again", |_| {
        count(&script, "auth/status") > before && ran().ends_with('\n')
    });
    let ran = ran();
    assert_eq!(Path::new(ran.trim()), dir.canonicalize().unwrap());
}
