use std::cell::Cell;

use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionState, SessionWorkdir};
use coris_project::worktree_config::WorktreeConfig;
use coris_project::worktree_setup::Setup;
use gpui_kit::TestAppContext;

use super::*;
use crate::agent_sessions::window_tests as agent;
use crate::edit_commands::tests::{act, run};
use crate::editor_menu::tests::{items, pick as pick_item};
use crate::files::tests::{Opened, open_proj, right_click, write};
use crate::git_panel::tests::{click, label, present};
use crate::tasks_panel::tests::{states, wait_until};
use crate::testing::tests::{
    FAILS, api, asked, cargo, lib, orders, pick, program, toasts, use_cargo, wait_tests,
};

const BROKEN: &str = "Tests of api \u{b7} 1 passed \u{b7} 1 failed \u{b7} 1 skipped \u{b7} 0s";
const RUNS: &str = "Running tests of api\u{2026} 0s";
const WAITS: &str = "Tests wait for another run";
const NEW_TURN: &str = "Stopped: a new turn started";

fn edit(proj: &Path, file: &str) -> Step {
    Step::EditBehindBack {
        tool_call: format!("edit {file}"),
        path: proj.join(file),
        text: format!("// {file}\npub fn refund() {{}}\n#[test]\nfn it_works() {{}}\n"),
    }
}

/// `proj` as `setup` makes it, trusted, with the fake agent and a fake
/// `cargo` that ends at once with a failure. The agent edits on "break" and
/// only talks otherwise.
fn open_as(
    cx: &mut TestAppContext,
    setup: impl FnOnce(&Path),
    script: impl FnOnce(&Path) -> Script,
) -> (Opened, Script) {
    let o = open_proj(cx, |proj| {
        setup(proj);
        let settings = format!("{{ {} }}", agent::FAKE);
        write(proj.parent().unwrap(), "user/settings.json", &settings);
    });
    let script = script(&o.proj())
        .on_prompt("break", vec![edit(&o.proj(), "src/orders.rs")])
        .on_prompt("*", vec![Step::say("", &["ok"])]);
    agent::fake_agent(cx, &o, script.clone());
    cargo(&o, &orders(), "exit 101");
    use_cargo(cx, &o);
    cx.run_until_parked();
    (o, script)
}

fn turn_on(cx: &mut TestAppContext, o: &Opened, choice: Choice) {
    let proj = o.proj();
    act(cx, o, |s, w, cx| {
        s.set_tests_after_turn(&proj, choice, w, cx)
    });
}

/// The same with Changed Packages on, and an idle session.
fn open_on(
    cx: &mut TestAppContext,
    script: impl FnOnce(&Path) -> Script,
) -> (Opened, Script, SessionId) {
    let (o, script) = open_as(cx, api, script);
    turn_on(cx, &o, Choice::ChangedPackages);
    let id = idle(cx, &o);
    (o, script, id)
}

fn idle(cx: &mut TestAppContext, o: &Opened) -> SessionId {
    let id = agent::start(cx, o, "");
    agent::wait_idle(cx, o, &id);
    id
}

fn send(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
    let agents = agent::agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, cx| {
            a.send_message(id, text.into(), false, cx).unwrap()
        })
    });
    cx.run_until_parked();
}

/// Sends `text` and waits for the end of its turn.
fn turn(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
    send(cx, o, id, text);
    agent::wait_idle(cx, o, id);
}

fn runs(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
    wait_until(cx, "the turn to run", |cx| {
        agent::state(cx, o, id) == SessionState::Running
    });
}

/// A machine that is busy takes longer.
fn untimed(text: String) -> String {
    let secs = |word: &str| {
        word.strip_suffix('s')
            .is_some_and(|n| n.parse::<u64>().is_ok())
    };
    match text.rsplit_once(' ') {
        Some((before, last)) if secs(last) => format!("{before} 0s"),
        _ => text,
    }
}

/// The words of its lines, whose times all read "0s".
fn lines(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
    let entries = agent::entries(cx, o, id);
    let of = |entry| match entry {
        Entry::Tests(line) => Some(untimed(line.text(now_millis()))),
        _ => None,
    };
    entries.into_iter().filter_map(of).collect()
}

fn wait_lines(cx: &mut TestAppContext, o: &Opened, id: &SessionId, expected: &[&str]) {
    let start = std::time::Instant::now();
    while lines(cx, o, id) != expected {
        let now = lines(cx, o, id);
        if start.elapsed().as_secs() >= 5 {
            let turns = cx.update(|cx| format!("{:#?}", state(cx).turns));
            panic!("{now:?}, not {expected:?}: {turns}");
        }
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(5));
    }
}

/// Waits until no turn goes on, waits or is tested.
fn settled(cx: &mut TestAppContext) {
    wait_until(cx, "nothing to be left", |cx| {
        cx.update(|cx| {
            let state = state(cx);
            state.ended.is_empty() && state.runs.is_empty() && state.turns.sessions().is_empty()
        })
    });
}

/// Until `open_gate` tests go on; at most ten seconds, whatever happens. The
/// trap: a shell goes on when Ctrl-C comes as a `sleep` ends by itself.
fn slow(o: &Opened) -> String {
    let gate = o.dir.path().join("gate").display().to_string();
    format!(
        "trap 'exit 130' INT; n=0; while [ ! -e '{gate}' ] && [ $n -lt 500 ]; do sleep 0.02; n=$((n+1)); done\nexit 101"
    )
}

fn open_gate(o: &Opened) {
    write(o.dir.path(), "gate", "");
}

fn wait_asked(cx: &mut TestAppContext, o: &Opened, n: usize) {
    wait_until(cx, "cargo to start", |_| asked(o).len() == n);
}

/// The id of a part of the last line of the chat in front.
fn part(cx: &mut TestAppContext, o: &Opened, id: &SessionId, part: &str) -> String {
    let entries = agent::entries(cx, o, id);
    let at = entries.iter().rposition(|e| matches!(e, Entry::Tests(_)));
    format!("tests-line-{}{part}", at.expect("a line"))
}

fn has(cx: &mut TestAppContext, o: &Opened, id: &SessionId, action: &str) -> bool {
    let action = part(cx, o, id, action);
    present(cx, o.window, &action)
}

fn press(cx: &mut TestAppContext, o: &Opened, id: &SessionId, action: &str) {
    let action = part(cx, o, id, action);
    click(cx, o.window, &action);
}

fn row_note(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Option<String> {
    let note = format!("session-tests-{}", id.0);
    present(cx, o.window, &note).then(|| label(cx, o.window, &note))
}

fn composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
    let agents = agent::agents(cx, o);
    cx.update(|cx| {
        let session = agents.read(cx).session(id).unwrap();
        session.composer.read(cx).value().to_string()
    })
}

fn prompts(script: &Script) -> Vec<String> {
    let calls = script.calls().into_iter();
    calls
        .filter_map(|c| c.strip_prefix("session/prompt:").map(str::to_owned))
        .collect()
}

/// The independent test of user story 1; US1.1, US1.2, US1.5, FR-005,
/// FR-009, FR-011, SC-004.
#[gpui_kit::test]
fn a_turn_that_breaks_a_test_says_so_and_the_agent_hears_nothing(cx: &mut TestAppContext) {
    let (o, script, id) = open_on(cx, |_| Script::new());
    agent::focus_composer(cx, &o, &id);
    let place = |cx: &mut TestAppContext| {
        act(cx, &o, |s, w, cx| {
            (s.center, s.right, w.focused(cx).is_some())
        })
    };
    let before = place(cx);
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &[BROKEN]);
    settled(cx);
    assert_eq!(asked(&o), ["test -p api --tests --no-fail-fast"]);
    let line = part(cx, &o, &id, "");
    assert_eq!(untimed(label(cx, o.window, &line)), BROKEN);
    assert_eq!(row_note(cx, &o, &id).as_deref(), Some("1 test failed"));
    assert_eq!(place(cx), before, "no tab, no focus");
    assert!(toasts(cx, &o).is_empty());
    assert_eq!(prompts(&script), ["break"]);

    // It is a run like any other, and says where it comes from.
    click(cx, o.window, "right-tab-Tasks");
    let row = label(cx, o.window, "run-1");
    assert!(row.contains("after a turn"), "{row}");

    // "Send failures" fills the message box of this session, no more.
    press(cx, &o, &id, "-send");
    let text = composer(cx, &o, &id);
    assert!(text.contains(FAILS) && text.contains("expected 422, got 400"));
    assert_eq!(prompts(&script), ["break"]);
    // "Show" opens the Tests view with what failed.
    press(cx, &o, &id, "-show");
    assert!(present(cx, o.window, "test-row-0"));

    // The next turn changes nothing: nothing runs and the row is quiet.
    turn(cx, &o, &id, "talk");
    settled(cx);
    assert_eq!(asked(&o).len(), 1);
    assert_eq!(lines(cx, &o, &id).len(), 1);
    assert_eq!(row_note(cx, &o, &id), None);
}

/// US1.5, FR-008: another run takes the place of the results.
#[gpui_kit::test]
fn a_later_run_that_passes_ends_the_note_and_the_actions(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &[BROKEN]);
    assert!(has(cx, &o, &id, "-show") && has(cx, &o, &id, "-send"));
    let passes = program("unittests src/lib.rs", &[(FAILS, "ok")]);
    cargo(&o, &passes, "exit 0");
    let proj = o.proj();
    act(cx, &o, |s, w, cx| {
        s.run_tests(vec![Pick::Folder(proj.as_path().into())], w, cx)
    });
    wait_tests(cx, &o);
    assert_eq!(row_note(cx, &o, &id), None);
    assert!(!has(cx, &o, &id, "-show") && !has(cx, &o, &id, "-send"));
    assert_eq!(lines(cx, &o, &id), [BROKEN], "what it said stays");
}

/// FR-004: by a command, and not for a file that Git ignores.
#[gpui_kit::test]
fn files_count_however_they_were_changed(cx: &mut TestAppContext) {
    let (o, script, id) = open_on(cx, |_| {
        let wait = |name: &str| vec![Step::say("", &["on it"]), Step::WaitFor(name.into())];
        Script::new()
            .on_prompt("ignored", wait("one"))
            .on_prompt("command", wait("two"))
    });
    write(&o.proj(), ".gitignore", "target/\n");
    let changed = |cx: &mut TestAppContext, prompt: &str, gate: &str, file: &str| {
        send(cx, &o, &id, prompt);
        runs(cx, &o, &id);
        write(&o.proj(), file, "pub fn total() {}\n");
        script.release(gate);
        agent::wait_idle(cx, &o, &id);
    };
    changed(cx, "ignored", "one", "target/debug/out.rs");
    settled(cx);
    assert!(asked(&o).is_empty() && lines(cx, &o, &id).is_empty());
    changed(cx, "command", "two", "src/cart.rs");
    wait_lines(cx, &o, &id, &[BROKEN]);
    assert_eq!(asked(&o).len(), 1);
}

/// FR-001, FR-002, FR-014, SC-003.
#[gpui_kit::test]
fn nothing_runs_unless_the_user_turned_it_on_and_trusts_the_folder(cx: &mut TestAppContext) {
    let (o, _) = open_as(
        cx,
        |proj| {
            api(proj);
            // A repository that asks for it.
            let asks = r#"{ "tests": { "after_turn": "all", "run_after_each_turn": true } }"#;
            write(proj, ".coris/settings.json", asks);
        },
        |_| Script::new(),
    );
    let proj = o.proj();
    let id = idle(cx, &o);
    let quiet = |cx: &mut TestAppContext, why: &str| {
        write(&proj, "src/orders.rs", "pub fn refund() {}\n");
        turn(cx, &o, &id, "break");
        settled(cx);
        assert!(asked(&o).is_empty(), "{why}");
        assert!(lines(cx, &o, &id).is_empty(), "{why}");
    };
    let trust = |cx: &mut TestAppContext, on: bool| {
        cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, on).unwrap());
    };
    quiet(cx, "it is off at first");
    turn_on(cx, &o, Choice::AllTests);
    trust(cx, false);
    quiet(cx, "the trust was taken away");
    trust(cx, true);
    quiet(cx, "it stays off once trust is given again");
    turn_on(cx, &o, Choice::AllTests);
    turn_on(cx, &o, Choice::Off);
    quiet(cx, "it was turned off");
}

/// FR-001: trust that is taken while tests wait.
#[gpui_kit::test]
fn tests_that_wait_do_not_run_without_trust(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    cargo(&o, &orders(), &slow(&o));
    click(cx, o.window, "right-tab-Tests");
    cx.run_until_parked();
    pick(cx, &o, &[lib(&o, FAILS)]);
    wait_asked(cx, &o, 1);
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &[WAITS]);
    let proj = o.proj();
    cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, false).unwrap());
    open_gate(&o);
    wait_lines(cx, &o, &id, &["Tests stopped"]);
    assert_eq!(asked(&o).len(), 1);
}

/// What the menu of the folder's row offers, and which is in use.
fn choices(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
    right_click(cx, o.window, "test-row-0");
    let items = items(cx, o);
    let first = items.iter().position(|i| i == "Off").expect("the choices");
    items[first..].to_vec()
}

fn choice(cx: &mut TestAppContext, o: &Opened) -> Choice {
    let proj = o.proj();
    cx.update(|cx| o.shell.read(cx).tests_after_turn(&proj))
}

/// The independent test of user story 2; US2.1, US2.2, US2.4, US2.5.
#[gpui_kit::test]
fn it_is_on_only_after_the_question(cx: &mut TestAppContext) {
    let (o, _) = open_as(cx, api, |_| Script::new());
    click(cx, o.window, "right-tab-Tests");
    cx.run_until_parked();
    assert_eq!(
        choices(cx, &o),
        ["Off", "Changed Packages", "All Tests"],
        "at the end of the menu"
    );
    pick_item(cx, &o, "Changed Packages");
    assert_eq!(
        label(cx, o.window, "dialog-commands"),
        "cargo test -p api --tests --no-fail-fast"
    );
    click(cx, o.window, "dialog-cancel");
    assert_eq!(choice(cx, &o), Choice::Off);
    assert!(!present(cx, o.window, "tests-after-0"));

    choices(cx, &o);
    pick_item(cx, &o, "Changed Packages");
    click(cx, o.window, "dialog-confirm");
    assert_eq!(choice(cx, &o), Choice::ChangedPackages);
    assert_eq!(
        label(cx, o.window, "tests-after-0"),
        "Tests run after each turn: Changed Packages"
    );
    // From one to the other there is nothing new to know.
    choices(cx, &o);
    pick_item(cx, &o, "All Tests");
    assert!(!present(cx, o.window, "dialog"));
    assert_eq!(choice(cx, &o), Choice::AllTests);
    choices(cx, &o);
    pick_item(cx, &o, "Off");
    assert_eq!(choice(cx, &o), Choice::Off);
    assert!(!present(cx, o.window, "tests-after-0"));
}

/// US2.3.
#[gpui_kit::test]
fn a_folder_that_is_not_trusted_asks_for_trust_first(cx: &mut TestAppContext) {
    let o = open_proj(cx, api);
    cx.run_until_parked();
    let proj = o.proj();
    let turn_on = |cx: &mut TestAppContext| {
        act(cx, &o, |s, w, cx| {
            s.choose_tests_after_turn(&proj, Choice::AllTests, w, cx)
        });
        cx.run_until_parked();
    };
    turn_on(cx);
    assert!(present(cx, o.window, "dialog"));
    assert!(
        !present(cx, o.window, "dialog-commands"),
        "trust comes first"
    );
    assert!(present(cx, o.window, "brings-list"));
    click(cx, o.window, "dialog-cancel");
    assert!(!present(cx, o.window, "dialog"));
    turn_on(cx);
    click(cx, o.window, "dialog-confirm");
    // The folder is read before the question names its commands.
    wait_until(cx, "the second question", |cx| {
        present(cx, o.window, "dialog-commands")
    });
    assert_eq!(choice(cx, &o), Choice::Off);
    click(cx, o.window, "dialog-confirm");
    assert_eq!(choice(cx, &o), Choice::AllTests);
}

/// Spec, "Commands".
#[gpui_kit::test]
fn the_palette_asks_for_the_folder_and_the_choice(cx: &mut TestAppContext) {
    let (o, _) = open_as(cx, api, |_| Script::new());
    run(cx, &o, RunTestsAfterEachTurn);
    cx.run_until_parked();
    let rows: Vec<String> = (0..3)
        .map(|ix| label(cx, o.window, &format!("quick-pick-row-{ix}")))
        .collect();
    // In the order the palette gives them.
    for choice in ["Off \u{b7} in use", "Changed Packages", "All Tests"] {
        let row = format!("proj \u{203a} {choice}");
        assert!(rows.iter().any(|r| r.ends_with(&row)), "{rows:?}");
    }
    let changed = rows.iter().position(|r| r.ends_with("Changed Packages"));
    click(
        cx,
        o.window,
        &format!("quick-pick-row-{}", changed.unwrap()),
    );
    wait_until(cx, "the question", |cx| {
        present(cx, o.window, "dialog-commands")
    });
    click(cx, o.window, "dialog-confirm");
    assert_eq!(choice(cx, &o), Choice::ChangedPackages);

    let two = crate::general_view::tests::open_two(cx, "", serde_json::json!({}), "");
    let rows = cx.update(|cx| two.shell.read(cx).after_turn_commands());
    let names: Vec<&str> = rows.iter().map(|(_, row)| row.as_str()).collect();
    assert_eq!(names.len(), 6);
    assert!(names[0].contains("proj \u{203a} Off") && names[5].contains("other \u{203a} All"));
}

/// Edge cases: a stopped turn, whose files count for the next.
#[gpui_kit::test]
fn a_stopped_turn_runs_nothing_and_its_files_count_later(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |proj| {
        Script::new().on_prompt("hold", vec![edit(proj, "src/orders.rs"), Step::WaitCancel])
    });
    send(cx, &o, &id, "hold");
    let file = o.proj().join("src/orders.rs");
    wait_until(cx, "the edit", |_| {
        std::fs::read_to_string(&file).is_ok_and(|text| text.starts_with("// src"))
    });
    let agents = agent::agents(cx, &o);
    cx.update(|cx| agents.read(cx).cancel(&id));
    agent::wait_idle(cx, &o, &id);
    settled(cx);
    assert!(asked(&o).is_empty() && lines(cx, &o, &id).is_empty());
    turn(cx, &o, &id, "talk");
    wait_lines(cx, &o, &id, &[BROKEN]);
}

/// Edge cases: the last of the queue only.
#[gpui_kit::test]
fn tests_run_after_the_last_message_of_the_queue(cx: &mut TestAppContext) {
    let (o, script, id) = open_on(cx, |proj| {
        let first = vec![edit(proj, "src/orders.rs"), Step::WaitFor("one".into())];
        let second = vec![Step::say("", &["two"]), Step::WaitFor("two".into())];
        Script::new()
            .on_prompt("first", first)
            .on_prompt("second", second)
    });
    send(cx, &o, &id, "first");
    runs(cx, &o, &id);
    send(cx, &o, &id, "second");
    script.release("one");
    wait_until(cx, "the second turn", |_| prompts(&script).len() == 2);
    runs(cx, &o, &id);
    assert!(asked(&o).is_empty() && lines(cx, &o, &id).is_empty());
    script.release("two");
    wait_lines(cx, &o, &id, &[BROKEN]);
    settled(cx);
    assert_eq!(asked(&o).len(), 1);
}

/// Edge cases: a sub-agent that goes on after the turn.
#[gpui_kit::test]
fn tests_wait_for_sub_agents(cx: &mut TestAppContext) {
    let child = |state| Step::child("c1", "Look around", "Explore", state);
    let (o, script, id) = open_on(cx, |proj| {
        let on = serde_json::json!({ "state": "running" });
        let over = serde_json::json!({ "state": "idle", "stopReason": "end_turn" });
        Script::new()
            .on_prompt("start", vec![child(on), edit(proj, "src/orders.rs")])
            .after_prompt(vec![Step::WaitFor("child".into()), child(over)])
    });
    turn(cx, &o, &id, "start");
    let agents = agent::agents(cx, &o);
    let at_work = cx.update(|cx| {
        let session = agents.read(cx).session(&id).unwrap();
        session.conversation.running_subagents().len()
    });
    assert_eq!(at_work, 1);
    assert!(asked(&o).is_empty() && lines(cx, &o, &id).is_empty());
    script.release("child");
    wait_lines(cx, &o, &id, &[BROKEN]);
}

/// US3.2, SC-006, FR-015.
#[gpui_kit::test]
fn a_new_turn_stops_the_run_and_its_tests_come_after_it(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    cargo(&o, &orders(), &slow(&o));
    turn(cx, &o, &id, "break");
    wait_asked(cx, &o, 1);
    wait_lines(cx, &o, &id, &[RUNS]);
    assert_eq!(row_note(cx, &o, &id).as_deref(), Some("Testing\u{2026}"));
    // This turn changes nothing itself: the files of the first still count.
    cargo(&o, &orders(), "exit 101");
    turn(cx, &o, &id, "talk");
    wait_lines(cx, &o, &id, &[NEW_TURN, BROKEN]);
    settled(cx);
    assert_eq!(asked(&o).len(), 2);
}

/// Three worktrees beside `proj`, each with a session.
fn three(cx: &mut TestAppContext) -> (Opened, Vec<SessionId>) {
    const TREES: [&str; 3] = ["proj", "proj-b", "proj-c"];
    let (o, _) = open_as(
        cx,
        |proj| {
            api(proj);
            agent::repo(proj);
            for name in &TREES[1..] {
                let at = format!("../{name}");
                agent::git(proj, &["worktree", "add", "-q", "-b", name, &at]);
            }
        },
        |proj| {
            TREES.iter().fold(Script::new(), |script, name| {
                let steps = vec![edit(&proj.with_file_name(name), "src/orders.rs")];
                script.on_prompt(name, steps)
            })
        },
    );
    turn_on(cx, &o, Choice::ChangedPackages);
    wait_until(cx, "the worktrees", |cx| {
        cx.update(|cx| o.shell.read(cx).tests.roots.len() == 3)
    });
    let ids: Vec<SessionId> = TREES.iter().map(|_| idle(cx, &o)).collect();
    let agents = agent::agents(cx, &o);
    for (id, name) in ids.iter().zip(TREES).skip(1) {
        let workdir = SessionWorkdir::Worktree {
            project: o.proj(),
            worktree: o.proj().with_file_name(name),
            branch: name.into(),
            base: "main".into(),
        };
        cx.update(|cx| agents.update(cx, |a, _| a.session_mut(id).unwrap().info.workdir = workdir));
    }
    cargo(&o, &orders(), &slow(&o));
    for (id, name) in ids.iter().zip(TREES) {
        turn(cx, &o, id, name);
        // One after the other: they wait in the order they ended.
        wait_until(cx, "its line", |cx| lines(cx, &o, id).len() == 1);
    }
    wait_asked(cx, &o, 1);
    (o, ids)
}

fn count_running(cx: &mut TestAppContext, o: &Opened) -> usize {
    let running =
        |s: &coris_project::tasks::RunState| matches!(s, coris_project::tasks::RunState::Running);
    states(cx, o).iter().filter(|s| running(s)).count()
}

/// The independent test of user story 3; US3.1, FR-007, SC-005.
#[gpui_kit::test]
fn three_sessions_are_tested_one_after_the_other(cx: &mut TestAppContext) {
    let (o, ids) = three(cx);
    wait_lines(cx, &o, &ids[0], &[RUNS]);
    for id in &ids[1..] {
        wait_lines(cx, &o, id, &[WAITS]);
        assert_eq!(row_note(cx, &o, id).as_deref(), Some("Tests wait"));
    }
    let most = Cell::new(0);
    open_gate(&o);
    wait_until(cx, "all to be tested", |cx| {
        most.set(most.get().max(count_running(cx, &o)));
        asked(&o).len() == 3 && count_running(cx, &o) == 0
    });
    assert_eq!(most.get(), 1);
    for id in &ids {
        wait_lines(cx, &o, id, &[BROKEN]);
    }
    // Compare counts what these runs found (US3.3).
    let counts = cx.update(|cx| {
        let tree = o.proj().with_file_name("proj-b");
        o.shell.read(cx).last_test(&[], &tree).map(|(_, r)| r)
    });
    let (passed, failed) = (1, 1);
    let expected = coris_agent::attempts::TestCounts { passed, failed };
    assert_eq!(counts, Some(Ok(expected)));
}

/// US3.1: Run Now and Cancel; the runs of the user do not wait (FR-007).
#[gpui_kit::test]
fn what_waits_can_be_run_now_or_cancelled(cx: &mut TestAppContext) {
    let (o, ids) = three(cx);
    // The last session is the one in front.
    press(cx, &o, &ids[2], "-now");
    wait_asked(cx, &o, 2);
    wait_lines(cx, &o, &ids[2], &[RUNS]);
    assert_eq!(lines(cx, &o, &ids[1]), [WAITS]);
    click(cx, o.window, &format!("session-{}", ids[1].0));
    press(cx, &o, &ids[1], "-cancel");
    wait_lines(cx, &o, &ids[1], &["Tests stopped"]);
    let tree = o.proj().with_file_name("proj-b");
    press(cx, &o, &ids[1], "-again");
    wait_asked(cx, &o, 3);
    assert!(cx.update(|cx| o.shell.read(cx).tests.results.is_running(&tree)));
    open_gate(&o);
    wait_lines(cx, &o, &ids[0], &[BROKEN]);
    wait_lines(cx, &o, &ids[2], &[BROKEN]);
    settled(cx);
    assert_eq!(asked(&o).len(), 3);
}

/// Edge cases: the session is closed.
#[gpui_kit::test]
fn a_closed_session_stops_its_run_and_what_waits(cx: &mut TestAppContext) {
    const CLOSED: &str = "Tests stopped: the session was closed";
    let (o, ids) = three(cx);
    let agents = agent::agents(cx, &o);
    for id in &ids[..2] {
        cx.update(|cx| agents.update(cx, |a, cx| a.mark_done(id, cx)));
        cx.run_until_parked();
        wait_lines(cx, &o, id, &[CLOSED]);
    }
    wait_asked(cx, &o, 2);
    wait_lines(cx, &o, &ids[2], &[RUNS]);
    open_gate(&o);
    wait_lines(cx, &o, &ids[2], &[BROKEN]);
}

/// Edge cases: two sessions in one working copy.
#[gpui_kit::test]
fn two_sessions_in_one_folder_are_tested_once_for_both(cx: &mut TestAppContext) {
    let (o, script, first) = open_on(cx, |_| {
        Script::new().on_prompt("hold", vec![Step::WaitFor("go".into())])
    });
    let second = idle(cx, &o);
    send(cx, &o, &second, "hold");
    runs(cx, &o, &second);
    turn(cx, &o, &first, "break");
    wait_lines(cx, &o, &first, &["Tests wait for another turn"]);
    assert!(asked(&o).is_empty());
    script.release("go");
    wait_lines(cx, &o, &second, &[BROKEN]);
    wait_lines(cx, &o, &first, &[BROKEN]);
    settled(cx);
    assert_eq!(asked(&o).len(), 1);
}

/// Edge cases: a run of the user in that working copy.
#[gpui_kit::test]
fn a_run_of_the_user_goes_first(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    cargo(&o, &orders(), &slow(&o));
    click(cx, o.window, "right-tab-Tests");
    cx.run_until_parked();
    pick(cx, &o, &[lib(&o, FAILS)]);
    wait_asked(cx, &o, 1);
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &[WAITS]);
    assert_eq!(asked(&o).len(), 1);
    open_gate(&o);
    wait_lines(cx, &o, &id, &[BROKEN]);
    assert_eq!(asked(&o).len(), 2);
}

/// Edge cases: the code does not build.
#[gpui_kit::test]
fn code_that_does_not_build_is_told_and_can_be_sent(cx: &mut TestAppContext) {
    let (o, script, id) = open_on(cx, |_| Script::new());
    let error = "error[E0425]: cannot find value `total` in this scope\n --> src/orders.rs:2:5\n  \
                 |\n2 |     total\n  |     ^^^^^\n\nerror: could not compile `api` (lib test)\n";
    cargo(&o, error, "exit 101");
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &["Tests of api \u{b7} did not build"]);
    assert_eq!(
        row_note(cx, &o, &id).as_deref(),
        Some("Tests did not build")
    );
    press(cx, &o, &id, "-send");
    let text = composer(cx, &o, &id);
    assert!(text.contains("cannot find value"), "{text}");
    assert_eq!(prompts(&script), ["break"]);
}

/// Edge cases: tests that never end, and Stop.
#[gpui_kit::test]
fn a_run_is_stopped_by_the_user_or_after_ten_minutes(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    cargo(&o, &orders(), &slow(&o));
    turn(cx, &o, &id, "break");
    wait_asked(cx, &o, 1);
    press(cx, &o, &id, "-stop");
    wait_until(cx, "the run to stop", |cx| count_running(cx, &o) == 0);
    wait_until(cx, "its line", |cx| {
        lines(cx, &o, &id)[0].starts_with("Tests stopped")
    });
    assert!(has(cx, &o, &id, "-again"));
    settled(cx);

    write(&o.proj(), "src/orders.rs", "pub fn refund() {}\n");
    turn(cx, &o, &id, "break");
    wait_asked(cx, &o, 2);
    cx.executor().advance_clock(LONGEST);
    wait_until(cx, "its line", |cx| {
        lines(cx, &o, &id)[1] == "Stopped after 10 minutes"
    });
    settled(cx);
}

/// Edge cases: a worktree whose setup was left out.
#[gpui_kit::test]
fn a_worktree_that_is_not_set_up_is_not_tested(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    let config = WorktreeConfig {
        setup: vec!["install".into()],
        ..WorktreeConfig::default()
    };
    let mut setup = Setup::new(&config, true);
    let (ix, _) = setup.start_next().unwrap();
    setup.finish(ix, Err("boom".into()));
    setup.skip(ix);
    let agents = agent::agents(cx, &o);
    let not_set_up = !setup.is_complete();
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.session_mut(&id).unwrap().not_set_up = not_set_up
        })
    });
    turn(cx, &o, &id, "break");
    wait_lines(
        cx,
        &o,
        &id,
        &["Tests did not run: the worktree is not set up"],
    );
    settled(cx);
    assert!(asked(&o).is_empty());
}

/// Edge cases: the tool is missing.
#[gpui_kit::test]
fn a_missing_test_tool_is_told_and_nothing_is_downloaded(cx: &mut TestAppContext) {
    const CART: &str = "import { it } from 'vitest';\nit('adds', () => {});\n";
    let (o, _) = open_as(
        cx,
        |proj| {
            let package = r#"{ "name": "web", "devDependencies": { "vitest": "*" } }"#;
            write(proj, "package.json", package);
            write(proj, "src/cart.test.ts", CART);
        },
        |proj| {
            let edit = Step::EditBehindBack {
                tool_call: "edit".into(),
                path: proj.join("src/cart.test.ts"),
                text: format!("{CART}// More to come.\n"),
            };
            Script::new().on_prompt("cart", vec![edit])
        },
    );
    turn_on(cx, &o, Choice::ChangedPackages);
    let id = idle(cx, &o);
    turn(cx, &o, &id, "cart");
    wait_until(cx, "its line", |cx| {
        let lines = lines(cx, &o, &id);
        lines.len() == 1 && lines[0].contains("not installed")
    });
    settled(cx);
    assert!(states(cx, &o).is_empty() && toasts(cx, &o).is_empty());
}

/// FR-008, FR-010: the line in the chat after a restart.
#[gpui_kit::test]
fn a_line_is_saved_without_its_actions(cx: &mut TestAppContext) {
    let (o, _, id) = open_on(cx, |_| Script::new());
    turn(cx, &o, &id, "break");
    wait_lines(cx, &o, &id, &[BROKEN]);
    cx.update(|cx| state(cx).lines.clear());
    assert_eq!(lines(cx, &o, &id), [BROKEN]);
    assert!(!has(cx, &o, &id, "-show") && !has(cx, &o, &id, "-send"));
}
