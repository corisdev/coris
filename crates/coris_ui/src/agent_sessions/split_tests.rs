//! Splitting work in the window (`090`).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_agent::split::{Cannot, PartAgent, PartState, Phase, Results, Split};
use coris_agent::testing::{Script, Step};
use coris_agent::{Entry, SessionId, SessionInfo, SessionState, SessionWorkdir};
use gpui_kit::TestAppContext;
use gpui_kit::component::WindowExt as _;
use serde_json::{Value, json};

use super::Starter;
use super::between_tests::{TWO, a_moment, press, show, start_as, step_ix, told, turns, waits};
use super::split::split_agent;
use super::window_tests::{
    agents, entries, git, open_with, repo, send, state, trust_blocks, type_task, wait_idle,
    wait_until,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::{click, label, present, with};
use crate::menus::tests::dispatch;

#[test]
fn a_name_that_two_agents_have_means_the_one_that_asks() {
    let agent = |id: &str, name: &str| PartAgent {
        id: id.into(),
        name: name.into(),
        cannot: None,
    };
    let all = [
        agent("claude-code", "Claude Code"),
        agent("codex", "Codex"),
        agent("work", "Claude Code"),
    ];
    let id = |name: Option<&str>, own: &str| split_agent(&all, name, own).id;
    assert_eq!(id(Some("claude code"), "work"), "work");
    assert_eq!(id(Some("claude-code"), "work"), "claude-code");
    assert_eq!(id(Some("Claude Code"), "codex"), "claude-code");
    assert_eq!(id(None, "work"), "work");
    let gone = split_agent(&all, Some("Gemini"), "work");
    assert_eq!(gone.cannot, Some(Cannot::NotInstalled));
}

struct Lead {
    o: Opened,
    /// Where the worktrees go.
    _trees: tempfile::TempDir,
    id: SessionId,
    /// "Fake", the agent of the lead and of the parts without another.
    fake: Script,
}

/// "Refunds" of an agent that calls Coris's tools, and "Other" beside it.
fn lead(
    cx: &mut TestAppContext,
    settings: &str,
    setup: impl FnOnce(&Path),
    fake: impl FnOnce(Script) -> Script,
    other: Script,
) -> Lead {
    let trees = tempfile::tempdir().unwrap();
    let place = std::fs::canonicalize(trees.path()).unwrap();
    let place = json!({ "worktree_location": place });
    let settings = format!("{TWO}, \"sessions\": {place}{settings}");
    let mut script = Script::new().on_prompt("Refunds", vec![Step::say("m", &["Refunds done."])]);
    script.mcp_acp = true;
    let fake = fake(script);
    let o = open_with(cx, fake.clone(), &settings, setup);
    trust_blocks(cx, &o, true);
    let (one, two) = (fake.clone(), other.clone());
    let agents = agents(cx, &o);
    cx.update(|cx| {
        agents.update(cx, |a, _| {
            a.starter = Starter::Fake(Rc::new(move |def| match def.id.as_str() {
                "fake" => one.clone(),
                _ => two.clone(),
            }))
        })
    });
    let id = start_as(cx, &o, "fake", "folder", "Refunds");
    wait_idle(cx, &o, &id);
    Lead {
        o,
        _trees: trees,
        id,
        fake,
    }
}

fn part(title: &str, prompt: &str) -> Value {
    json!({ "title": title, "prompt": prompt })
}

fn split(id: &str, parts: &[Value]) -> Vec<Step> {
    let arguments = json!({ "reason": "They touch other files.", "parts": parts });
    Step::own_tool(id, "split_work", arguments, None)
}

/// "Refund API", "Refund button" and "Refund docs".
fn three() -> Vec<Value> {
    vec![
        part("Refund API", "Do the API."),
        part("Refund button", "Do the button."),
        part("Refund docs", "Do the docs."),
    ]
}

fn info(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> SessionInfo {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).session(id).unwrap().info.clone())
}

fn split_of(cx: &mut TestAppContext, l: &Lead) -> Split {
    info(cx, &l.o, &l.id).split.expect("a split")
}

/// The sessions of the parts, once all started or did not.
fn parts(cx: &mut TestAppContext, l: &Lead) -> Vec<SessionId> {
    wait_until(cx, "the parts", |cx| {
        info(cx, &l.o, &l.id).split.is_some_and(|s| {
            let mut parts = s.parts.iter();
            parts.all(|p| p.session.is_some() || p.not_started.is_some())
        })
    });
    let split = split_of(cx, l);
    split
        .parts
        .iter()
        .filter_map(|p| p.session.clone())
        .collect()
}

fn count(cx: &mut TestAppContext, o: &Opened) -> usize {
    let agents = agents(cx, o);
    cx.update(|cx| agents.read(cx).sessions().len())
}

fn prompts(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
    let all = entries(cx, o, id).into_iter();
    all.filter_map(|e| match e {
        Entry::User { message, .. } => Some(message.text),
        _ => None,
    })
    .collect()
}

fn done(text: &str) -> Vec<Step> {
    vec![Step::say("m", &[text])]
}

/// The independent test of US1, SC-002: asked in Auto too, an agent changed,
/// a prompt changed, a part removed, two sessions with the prompts of the
/// card; the agent learns what the user changed.
#[gpui_kit::test]
fn one_press_starts_the_parts_as_the_card_shows_them(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        r#", "permissions": { "mode": "auto" }"#,
        |root| {
            repo(root);
            std::fs::write(root.join("new.txt"), "x").unwrap();
        },
        |s| {
            s.on_prompt("go", split("c1", &three()))
                .on_prompt("*", done("Done."))
        },
        Script::new().on_prompt("*", done("Done.")),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-start");
    assert_eq!(state(cx, o, &l.id), SessionState::NeedsApproval);
    assert_eq!(label(cx, o.window, "split-start"), "Start 3 Sessions");
    let line = label(cx, o.window, "split-uncommitted");
    assert_eq!(line, "1 uncommitted file is not in these sessions.");
    assert_eq!(label(cx, o.window, "split-prompt-1"), "Do the API.");
    assert_eq!(count(cx, o), 1, "nothing before the press");

    click(cx, o.window, "split-prompt-1");
    type_task(cx, o.window, "First: ");
    press(cx, o, "escape");
    assert_eq!(label(cx, o.window, "split-prompt-1"), "First: Do the API.");
    click(cx, o.window, "split-agent-2");
    click(cx, o.window, "split-agent-2-other");
    click(cx, o.window, "split-remove-3");
    assert_eq!(label(cx, o.window, "split-start"), "Start 2 Sessions");
    click(cx, o.window, "split-undo-3");
    assert_eq!(label(cx, o.window, "split-start"), "Start 3 Sessions");
    click(cx, o.window, "split-remove-3");
    click(cx, o.window, "split-start");

    let started = parts(cx, &l);
    assert_eq!(started.len(), 2);
    assert_eq!(count(cx, o), 3);
    for id in &started {
        wait_idle(cx, o, id);
    }
    assert_eq!(prompts(cx, o, &started[0]), ["First: Do the API."]);
    assert_eq!(prompts(cx, o, &started[1]), ["Do the button."]);
    let second = info(cx, o, &started[1]);
    assert_eq!(
        (&*second.agent_id, &*second.title),
        ("other", "Refund button")
    );
    let SessionWorkdir::Worktree {
        worktree, branch, ..
    } = second.workdir
    else {
        panic!("its own worktree");
    };
    assert!(worktree.join("README.md").is_file());
    assert!(!worktree.join("new.txt").exists(), "from the last commit");
    assert_eq!(branch, split_of(cx, &l).parts[1].branch);

    let told = told(&l.fake);
    assert!(
        told[0].starts_with("split_work:ok:Started 2 parts."),
        "{told:?}"
    );
    assert!(
        told[0].contains("The user changed the prompt of"),
        "{told:?}"
    );
    let ix = step_ix(cx, o, &l.id);
    let step = label(cx, o.window, &format!("step-{ix}"));
    assert!(step.starts_with("Started 2 sessions"), "{step}");
    assert!(
        step.contains("removed \u{201c}Refund docs\u{201d}"),
        "{step}"
    );
    let agents = agents(cx, o);
    let selected = cx.update(|cx| agents.read(cx).selected_id().cloned());
    assert_eq!(selected, Some(l.id.clone()), "the lead stays on screen");
}

/// The results in the chat of `id`, by the entry they are.
fn results(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<(usize, Results)> {
    let all = entries(cx, o, id).into_iter().enumerate();
    all.filter_map(|(ix, e)| match e {
        Entry::User { message, .. } => Some((ix, *message.results?)),
        _ => None,
    })
    .collect()
}

fn worktree(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> PathBuf {
    info(cx, o, id).workdir.dir().to_path_buf()
}

fn part_state(cx: &mut TestAppContext, l: &Lead, part: usize) -> PartState {
    let agents = agents(cx, &l.o);
    cx.update(|cx| agents.read(cx).parts_of(&l.id)[part].clone())
}

/// Two parts, "API" and "Page", each at work until its name is released.
fn two_at_work(
    cx: &mut TestAppContext,
    more: impl FnOnce(Script) -> Script,
) -> (Lead, Vec<SessionId>) {
    let l = lead(
        cx,
        "",
        repo,
        |s| {
            let wait = |name: &str| {
                let say = Step::say("m", &[&format!("{name} is ready.")]);
                vec![Step::WaitFor(name.into()), say]
            };
            let two = [part("API", "Do the API."), part("Page", "Do the page.")];
            // The first script of a prompt counts: `more` goes before.
            more(s)
                .on_prompt("go", split("c1", &two))
                .on_prompt("Do the API.", wait("api"))
                .on_prompt("Do the page.", wait("page"))
                .on_prompt("*", done("Read."))
        },
        Script::new(),
    );
    send(cx, &l.o, &l.id, "go");
    waits(cx, &l.o, "split-start");
    click(cx, l.o.window, "split-start");
    let started = parts(cx, &l);
    assert_eq!(started.len(), 2);
    wait_idle(cx, &l.o, &l.id);
    for part in 0..2 {
        wait_until(cx, "the part to work", |cx| {
            part_state(cx, &l, part) == PartState::Working
        });
    }
    (l, started)
}

/// FR-002, FR-006: Deny is told, the same turn cannot ask again, nothing was
/// started, and the early Enter decides nothing. Tab goes through the card.
#[gpui_kit::test]
fn deny_starts_nothing_and_enter_waits_for_the_eyes(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        r#", "permissions": { "mode": "accept_edits" }"#,
        repo,
        |s| {
            let mut steps = split("c1", &three());
            steps.extend(split("c2", &three()));
            s.on_prompt("go", steps)
                .on_prompt("again", split("c3", &three()[..2]))
        },
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "call-deny");
    click(cx, o.window, "call-deny");
    wait_idle(cx, o, &l.id);
    let told = told(&l.fake);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].starts_with("split_work:error:"), "{told:?}");
    assert!(told[1].contains("already denied"), "{told:?}");
    assert_eq!(count(cx, o), 1);
    let ix = step_ix(cx, o, &l.id);
    let step = label(cx, o.window, &format!("step-{ix}"));
    assert!(
        step.starts_with("Wanted to split the work into 3 sessions"),
        "{step}"
    );
    assert!(step.contains("You denied it."), "{step}");

    send(cx, o, &l.id, "again");
    waits(cx, o, "split-start");
    with(cx, o.window, |w, cx| {
        let focus = o
            .shell
            .read(cx)
            .agents
            .read(cx)
            .waiting_call(&l.id)
            .unwrap();
        let focus = focus.focus.clone();
        w.focus(&focus, cx);
    });
    // Agent, remove and prompt of the first part; Delete removes it.
    for _ in 0..3 {
        press(cx, o, "tab");
    }
    press(cx, o, "delete");
    assert!(present(cx, o.window, "split-undo-1"));
    click(cx, o.window, "split-undo-1");
    with(cx, o.window, |w, cx| {
        let focus = o
            .shell
            .read(cx)
            .agents
            .read(cx)
            .waiting_call(&l.id)
            .unwrap();
        let focus = focus.focus.clone();
        w.focus(&focus, cx);
    });
    // Both parts, the mode, Start.
    for _ in 0..(2 * 3 + 1 + 1) {
        press(cx, o, "tab");
    }
    press(cx, o, "enter");
    assert!(present(cx, o.window, "split-start"), "too soon");
    assert_eq!(count(cx, o), 1);
    a_moment(cx);
    press(cx, o, "enter");
    assert_eq!(parts(cx, &l).len(), 2);
}

/// US1.6, US1.8, FR-005: a proposal that cannot be started has no card, and
/// an agent that cannot take a part holds the button back.
#[gpui_kit::test]
fn what_cannot_start_says_why(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        |_| {},
        |s| s.on_prompt("go", split("c1", &three())),
        Script::new(),
    );
    send(cx, &l.o, &l.id, "go");
    wait_idle(cx, &l.o, &l.id);
    assert!(!present(cx, l.o.window, "split-start"));
    let ix = step_ix(cx, &l.o, &l.id);
    let step = label(cx, l.o.window, &format!("step-{ix}"));
    assert!(
        step.contains("Not possible: this folder is not a git repository."),
        "{step}"
    );
    let told = told(&l.fake).remove(0);
    assert!(told.contains("not a git repository"), "{told}");
}

#[gpui_kit::test]
fn a_part_needs_an_agent_that_can_take_it(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        repo,
        |s| {
            let mut parts = three();
            parts[2]["agent"] = json!("Nobody");
            s.on_prompt("go", split("c1", &parts))
                .on_prompt("*", done("Done."))
        },
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-problem-3");
    let why = label(cx, o.window, "split-problem-3");
    assert_eq!(
        why,
        "Nobody is not installed. Choose another agent or remove this part."
    );
    click(cx, o.window, "split-start");
    assert_eq!(count(cx, o), 1);
    assert!(present(cx, o.window, "split-start"));
    click(cx, o.window, "split-agent-3");
    click(cx, o.window, "split-agent-3-fake");
    assert!(!present(cx, o.window, "split-problem-3"));
    click(cx, o.window, "split-start");
    assert_eq!(parts(cx, &l).len(), 3);
}

/// FR-022: another session is on screen: a dialog leads to the card and
/// cannot start anything.
#[gpui_kit::test]
fn a_dialog_over_another_session_only_opens_the_card(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        repo,
        |s| {
            let mut steps = vec![Step::WaitFor("go".into())];
            steps.extend(split("c1", &three()));
            s.on_prompt("go", steps)
        },
        Script::new().on_prompt("*", done("Done.")),
    );
    let o = &l.o;
    let other = start_as(cx, o, "other", "folder", "Orders");
    wait_idle(cx, o, &other);
    show(cx, o, &l.id);
    send(cx, o, &l.id, "go");
    show(cx, o, &other);
    l.fake.release("go");
    wait_until(cx, "the dialog", |cx| {
        with(cx, o.window, |w, cx| w.has_active_dialog(cx))
    });
    assert!(!present(cx, o.window, "dialog-allow"));
    assert!(!present(cx, o.window, "split-start"));
    click(cx, o.window, "dialog-open-session");
    waits(cx, o, "split-start");
    assert_eq!(count(cx, o), 2);
}

/// FR-007: the commands of `.coris/worktree.toml` are asked about once, and
/// then both worktrees are set up.
#[gpui_kit::test]
fn the_setup_of_two_worktrees_asks_once(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        |root| {
            std::fs::create_dir_all(root.join(".coris")).unwrap();
            let commands = "[setup]\nrun = [\"echo ok > marker\"]\n";
            std::fs::write(root.join(".coris/worktree.toml"), commands).unwrap();
            repo(root);
        },
        |s| {
            s.on_prompt("go", split("c1", &three()[..2]))
                .on_prompt("*", done("Done."))
        },
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-start");
    click(cx, o.window, "split-start");
    let started = parts(cx, &l);
    waits(cx, o, "dialog-commands");
    assert_eq!(part_state(cx, &l, 0), PartState::NeedsUser);
    click(cx, o.window, "dialog-confirm");
    for id in &started {
        wait_until(cx, "the answer", |cx| entries(cx, o, id).len() > 1);
        wait_idle(cx, o, id);
        assert!(worktree(cx, o, id).join("marker").is_file());
    }
}

/// The independent test of US2: nothing after the first part, one message
/// after the second, one turn. The chat says what each did, that a file is
/// not committed and that both changed another.
#[gpui_kit::test]
fn the_results_come_once_when_all_are_over(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s);
    let o = &l.o;
    let before = turns(&l.fake);
    for (n, id) in started.iter().enumerate() {
        let tree = worktree(cx, o, id);
        std::fs::write(tree.join("shared.txt"), format!("{n}\n")).unwrap();
        git(&tree, &["add", "-A"]);
        git(
            &tree,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-qm",
                "x",
            ],
        );
    }
    std::fs::write(worktree(cx, o, &started[1]).join("late.txt"), "1\n2\n").unwrap();
    l.fake.release("api");
    wait_until(cx, "the first part", |cx| {
        part_state(cx, &l, 0) == PartState::Done
    });
    a_moment(cx);
    assert!(results(cx, o, &l.id).is_empty());
    assert_eq!(
        label(cx, o.window, "split-line"),
        "2 parts \u{b7} 1 done, 1 working"
    );

    l.fake.release("page");
    wait_until(cx, "the results", |cx| !results(cx, o, &l.id).is_empty());
    wait_idle(cx, o, &l.id);
    a_moment(cx);
    let all = results(cx, o, &l.id);
    assert_eq!(all.len(), 1);
    assert_eq!(turns(&l.fake), before + 1, "one turn");
    let (ix, sent) = &all[0];
    assert_eq!(sent.parts[0].answer, "api is ready.");
    assert_eq!(sent.parts[1].size.files, 2);
    let title = label(cx, o.window, &format!("results-{ix}"));
    assert_eq!(title, "Results of 2 parts");
    let shared = label(cx, o.window, &format!("results-{ix}-shared-0"));
    assert_eq!(
        shared,
        "shared.txt was changed by \u{201c}API\u{201d} and \u{201c}Page\u{201d}."
    );
    let left = label(cx, o.window, &format!("results-{ix}-uncommitted-2"));
    assert_eq!(left, "1 file is not committed");
    assert!(
        !present(cx, o.window, "split-line"),
        "nothing is left to do"
    );

    // Each part is a link, and leads back.
    click(cx, o.window, &format!("results-{ix}-open-1"));
    let of = label(cx, o.window, "part-of");
    assert_eq!(of, "Part 1 of 2 of \u{201c}Refunds\u{201d}");
    let prompt = label(cx, o.window, "part-prompt");
    assert_eq!(prompt, "Prompt by Fake, started by you. Do the API.");
    click(cx, o.window, "part-lead");
    click(cx, o.window, &format!("results-{ix}-review-1"));
    let agents = agents(cx, o);
    let selected = cx.update(|cx| agents.read(cx).selected_id().cloned());
    assert_eq!(selected.as_ref(), Some(&started[0]));
}

/// US2.5, US2.7: "Send Results Now" sends what is over; what still works is
/// named and does not come by itself.
#[gpui_kit::test]
fn sent_early_the_rest_does_not_come_by_itself(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s);
    let o = &l.o;
    assert!(!present(cx, o.window, "split-send"), "nothing to send");
    l.fake.release("api");
    waits(cx, o, "split-send");
    click(cx, o.window, "split-send");
    wait_until(cx, "the results", |cx| !results(cx, o, &l.id).is_empty());
    wait_idle(cx, o, &l.id);
    let (ix, _) = results(cx, o, &l.id)[0];
    let title = label(cx, o.window, &format!("results-{ix}"));
    assert_eq!(title, "Results of 1 of 2 parts \u{b7} sent by you");
    let rest = label(cx, o.window, &format!("results-{ix}-working"));
    assert_eq!(
        rest,
        "Page still works. Its result will not come by itself."
    );
    l.fake.release("page");
    wait_idle(cx, o, &started[1]);
    a_moment(cx);
    assert_eq!(results(cx, o, &l.id).len(), 1);
    // By hand it still goes.
    click(cx, o.window, "split-send");
    wait_until(cx, "the second", |cx| results(cx, o, &l.id).len() == 2);
}

/// US2.4, US2.6: a busy session gets them after its turn; taken out of the
/// queue they can still be sent.
#[gpui_kit::test]
fn results_wait_in_the_queue_and_can_be_taken_out(cx: &mut TestAppContext) {
    let (l, _) = two_at_work(cx, |s| {
        s.on_prompt(
            "busy",
            vec![Step::WaitFor("lead".into()), Step::say("b", &["ok"])],
        )
    });
    let o = &l.o;
    send(cx, o, &l.id, "busy");
    l.fake.release("api");
    l.fake.release("page");
    waits(cx, o, "queue-row-0");
    assert_eq!(label(cx, o.window, "queue-kind-0"), "After this turn");
    assert!(!present(cx, o.window, "split-send"));
    click(cx, o.window, "queue-remove-0");
    assert!(!present(cx, o.window, "queue-row-0"));
    waits(cx, o, "split-send");
    l.fake.release("lead");
    wait_idle(cx, o, &l.id);
    a_moment(cx);
    assert!(results(cx, o, &l.id).is_empty(), "not by themselves");
    click(cx, o.window, "split-send");
    wait_until(cx, "the results", |cx| results(cx, o, &l.id).len() == 1);
    let title = split_of(cx, &l).phase;
    assert_eq!(title, Phase::Sent);
}

/// US2.2, US3.2: a part that asks holds the results back and is named; one
/// that is written to again is not over.
#[gpui_kit::test]
fn a_part_that_asks_or_works_again_holds_them_back(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| {
        s.on_prompt(
            "more",
            vec![Step::ask_command("t", "ls"), Step::say("n", &["More."])],
        )
    });
    let o = &l.o;
    l.fake.release("api");
    wait_until(cx, "the first part", |cx| {
        part_state(cx, &l, 0) == PartState::Done
    });
    show(cx, o, &started[0]);
    send(cx, o, &started[0], "more");
    wait_until(cx, "the question", |cx| {
        part_state(cx, &l, 0) == PartState::NeedsUser
    });
    show(cx, o, &l.id);
    l.fake.release("page");
    wait_until(cx, "the second part", |cx| {
        part_state(cx, &l, 1) == PartState::Done
    });
    a_moment(cx);
    assert!(results(cx, o, &l.id).is_empty());
    let line = label(cx, o.window, "split-line");
    assert_eq!(line, "2 parts \u{b7} 1 done, 1 needs you");
    let needs = label(cx, o.window, &format!("split-needs-{}", l.id.0));
    assert_eq!(needs, "1 needs you");
    click(cx, o.window, "split-line");
    assert_eq!(
        label(cx, o.window, "split-row-1"),
        "API: Wants to run a command"
    );
    click(cx, o.window, "split-open-1");
    let list = agents(cx, o);
    cx.update(|cx| {
        let agents = list.read(cx);
        let request = agents
            .session(&started[0])
            .unwrap()
            .pending_request()
            .unwrap();
        agents.decide(&started[0], request.id, &request.options[0].id.clone());
    });
    show(cx, o, &l.id);
    wait_until(cx, "the results", |cx| !results(cx, o, &l.id).is_empty());
    let (_, sent) = results(cx, o, &l.id).remove(0);
    assert_eq!(sent.parts[0].answer, "More.");
}

/// The independent test of US3: every turn ends, the worktrees stay and
/// nothing goes back; the fold keeps the parts out of the list.
#[gpui_kit::test]
fn stop_all_parts_ends_the_turns_and_sends_nothing(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| {
        s.on_prompt("Do the API.", vec![Step::WaitCancel])
            .on_prompt("Do the page.", vec![Step::WaitCancel])
    });
    let o = &l.o;
    let row = |id: &SessionId| format!("session-{}", id.0);
    assert!(present(cx, o.window, &row(&started[1])));
    click(cx, o.window, &format!("split-fold-{}", l.id.0));
    assert!(!present(cx, o.window, &row(&started[1])));
    click(cx, o.window, &format!("split-fold-{}", l.id.0));

    click(cx, o.window, "split-stop");
    for (n, id) in started.iter().enumerate() {
        wait_until(cx, "the part to stop", |cx| {
            part_state(cx, &l, n) == PartState::Stopped
        });
        assert!(worktree(cx, o, id).is_dir());
        let state = label(cx, o.window, &format!("split-state-{}", id.0));
        assert_eq!(state, "Stopped");
    }
    a_moment(cx);
    assert!(results(cx, o, &l.id).is_empty());
    assert_eq!(
        label(cx, o.window, "split-line"),
        "2 parts \u{b7} 2 stopped"
    );
    assert!(!present(cx, o.window, "split-stop"));
    assert!(present(cx, o.window, "split-send"));
}

/// US1.9: a part that did not start says why under its lead and starts by
/// "Try Again"; the others did not wait for it.
#[gpui_kit::test]
fn a_part_that_did_not_start_can_be_tried_again(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        |root| {
            repo(root);
        },
        |s| {
            s.on_prompt("go", split("c1", &three()[..2]))
                .on_prompt("*", done("Done."))
        },
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-start");
    let folder = info(cx, o, &l.id).folder;
    let agents = agents(cx, o);
    let branch = cx.update(|cx| {
        let call = agents.read(cx).waiting_call(&l.id).unwrap();
        call.split.draft.as_ref().unwrap().parts[0].branch.clone()
    });
    // Made after the card looked.
    git(&folder, &["branch", &branch]);
    click(cx, o.window, "split-start");
    assert_eq!(parts(cx, &l).len(), 1);
    waits(cx, o, "split-try-1");
    let why = label(cx, o.window, "split-reason-1");
    assert!(why.starts_with("Not started: "), "{why}");
    let told = told(&l.fake).remove(0);
    assert!(told.contains("Started 1 of 2 parts."), "{told}");
    wait_until(cx, "the results", |cx| !results(cx, o, &l.id).is_empty());

    git(&folder, &["branch", "-D", &branch]);
    click(cx, o.window, "split-try-1");
    let started = parts(cx, &l);
    assert_eq!(started.len(), 2);
    wait_idle(cx, o, &started[0]);
    assert_eq!(prompts(cx, o, &started[0]), ["Do the API."]);
    assert_eq!(results(cx, o, &l.id).len(), 1, "sent by hand from now on");
}

/// US3.6: what is merged goes with its branch, what is not keeps it, what
/// has uncommitted files is not ticked. The commands of the menu are there
/// while they do something.
#[gpui_kit::test]
fn archive_parts_lists_what_each_would_lose(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s);
    let o = &l.o;
    let trees: Vec<PathBuf> = started.iter().map(|id| worktree(cx, o, id)).collect();
    std::fs::write(trees[0].join("new.txt"), "x").unwrap();
    git(&trees[0], &["add", "-A"]);
    git(
        &trees[0],
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@e",
            "commit",
            "-qm",
            "x",
        ],
    );
    std::fs::write(trees[1].join("late.txt"), "x").unwrap();
    l.fake.release("api");
    wait_until(cx, "the first part", |cx| {
        part_state(cx, &l, 0) == PartState::Done
    });

    dispatch(cx, o, crate::menus::ArchiveParts);
    waits(cx, o, "dialog-part-1");
    assert_eq!(label(cx, o.window, "dialog-part-1"), "API: worktree");
    let note = label(cx, o.window, "dialog-part-note-1");
    assert!(note.contains("is not merged, the branch stays"), "{note}");
    let note = label(cx, o.window, "dialog-part-note-2");
    assert!(
        note.starts_with("1 uncommitted file would be lost"),
        "{note}"
    );
    assert!(
        note.ends_with("It is working. The turn is stopped."),
        "{note}"
    );
    click(cx, o.window, "dialog-confirm");
    for id in &started {
        wait_until(cx, "the archive", |cx| info(cx, o, id).done);
    }
    assert!(!trees[0].exists());
    assert!(trees[1].join("late.txt").is_file(), "not ticked");
    let branch = info(cx, o, &started[0])
        .workdir
        .branch()
        .unwrap()
        .to_owned();
    git(
        &info(cx, o, &l.id).folder,
        &["rev-parse", "--verify", &branch],
    );
    assert!(info(cx, o, &l.id).split.is_none());
    assert!(results(cx, o, &l.id).is_empty());
}

/// FR-015: archiving the lead asks and leaves the parts alone.
#[gpui_kit::test]
fn archiving_the_lead_leaves_its_parts_at_work(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s);
    let o = &l.o;
    dispatch(cx, o, super::MarkSessionDone);
    waits(cx, o, "dialog-confirm");
    assert!(!info(cx, o, &l.id).done);
    click(cx, o.window, "dialog-confirm");
    wait_until(cx, "the archive", |cx| info(cx, o, &l.id).done);
    l.fake.release("api");
    l.fake.release("page");
    for id in &started {
        wait_idle(cx, o, id);
        assert!(present(cx, o.window, &format!("session-{}", id.0)));
    }
    a_moment(cx);
    assert!(results(cx, o, &l.id).is_empty());
}

/// US3.3: each command stands in the menu of the session while it does
/// something, and in no other session.
#[gpui_kit::test]
fn the_menu_of_the_lead_has_what_can_be_done(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s.on_prompt("Do the page.", vec![Step::WaitCancel]));
    let o = &l.o;
    let items = ["send-results", "stop-parts", "archive-parts"];
    let there = |cx: &mut TestAppContext| {
        click(cx, o.window, "session-more");
        let found = items.map(|i| present(cx, o.window, &format!("session-menu-{i}")));
        click(cx, o.window, "session-more");
        found
    };
    assert_eq!(there(cx), [false, true, true]);
    l.fake.release("api");
    waits(cx, o, "split-send");
    assert_eq!(there(cx), [true, true, true]);
    show(cx, o, &started[0]);
    assert_eq!(there(cx), [false; 3]);
    // The menu of the lead's row has them too, whichever chat is shown.
    let (shell, lead) = (o.shell.clone(), l.id.clone());
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.toggle_session_menu(&lead, Default::default(), cx)
        })
    });
    cx.run_until_parked();
    assert!(present(cx, o.window, "session-menu-archive-parts"));
    click(cx, o.window, "session-menu-backdrop");
    show(cx, o, &l.id);
    dispatch(cx, o, crate::menus::StopAllParts);
    wait_until(cx, "the parts to stop", |cx| {
        part_state(cx, &l, 1) == PartState::Stopped
    });
}

/// The independent test of US4: after a restart the split is there, nothing
/// starts and nothing is sent until the user does.
#[gpui_kit::test]
fn after_a_restart_the_split_waits_for_the_user(cx: &mut TestAppContext) {
    let (l, started) = two_at_work(cx, |s| s);
    let o = &l.o;
    l.fake.release("api");
    wait_until(cx, "the first part", |cx| {
        part_state(cx, &l, 0) == PartState::Done
    });
    let before = turns(&l.fake);
    super::window_tests::forget_sessions(cx, o);
    let (shell, lead) = (o.shell.clone(), l.id.clone());
    with(cx, o.window, move |w, cx| {
        shell.update(cx, |s, cx| {
            s.restore_sessions(w, cx);
            s.select_session(&lead, w, cx)
        })
    });
    cx.run_until_parked();
    let line = label(cx, o.window, "split-line");
    assert_eq!(line, "2 parts \u{b7} 1 done, 1 stopped when Coris closed");
    assert!(present(cx, o.window, &format!("session-{}", started[1].0)));
    assert!(!present(cx, o.window, "split-stop"));
    a_moment(cx);
    assert_eq!(turns(&l.fake), before, "no turn by itself");
    assert!(results(cx, o, &l.id).is_empty());
    click(cx, o.window, "split-send");
    wait_until(cx, "the results", |cx| results(cx, o, &l.id).len() == 1);
}

/// US4.3: a card nobody answered reads as closed and starts nothing.
#[gpui_kit::test]
fn a_card_does_not_outlive_coris(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        repo,
        |s| s.on_prompt("go", split("c1", &three())),
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-start");
    super::window_tests::forget_sessions(cx, o);
    let (shell, lead) = (o.shell.clone(), l.id.clone());
    with(cx, o.window, move |w, cx| {
        shell.update(cx, |s, cx| {
            s.restore_sessions(w, cx);
            s.select_session(&lead, w, cx)
        })
    });
    cx.run_until_parked();
    assert!(!present(cx, o.window, "split-start"));
    let ix = step_ix(cx, o, &l.id);
    let step = label(cx, o.window, &format!("step-{ix}"));
    assert!(
        step.contains("Coris was closed before you answered. Nothing was started."),
        "{step}"
    );
    assert_eq!(count(cx, o), 1);
}

/// FR-012, FR-014: a long answer is shortened, with the way to all of it; a
/// closed session keeps the results until the user starts the turn.
#[gpui_kit::test]
fn a_closed_lead_keeps_the_results(cx: &mut TestAppContext) {
    let long = "a word ".repeat(1000);
    let (l, started) = two_at_work(cx, |s| {
        s.on_prompt(
            "Do the page.",
            vec![Step::WaitFor("page".into()), Step::say("m", &[&long])],
        )
    });
    let o = &l.o;
    let list = agents(cx, o);
    let before = turns(&l.fake);
    cx.update(|cx| list.update(cx, |a, cx| a.close(&l.id, cx)));
    l.fake.release("api");
    l.fake.release("page");
    wait_until(cx, "the results", |cx| !info(cx, o, &l.id).queue.is_empty());
    a_moment(cx);
    assert_eq!(turns(&l.fake), before, "no turn by itself");
    let (shell, lead) = (o.shell.clone(), l.id.clone());
    with(cx, o.window, move |w, cx| {
        shell.update(cx, |s, cx| s.select_session(&lead, w, cx))
    });
    cx.run_until_parked();
    let kept = label(cx, o.window, "kept-0");
    assert_eq!(
        kept,
        "Results of 2 parts. It came while this session was closed."
    );
    click(cx, o.window, "kept-start-0");
    wait_until(cx, "the turn", |cx| !results(cx, o, &l.id).is_empty());
    wait_idle(cx, o, &l.id);
    let (ix, sent) = results(cx, o, &l.id).remove(0);
    assert!(sent.parts[1].cut && !sent.parts[0].cut);
    assert!(!present(cx, o.window, &format!("results-{ix}-whole-1")));
    click(cx, o.window, &format!("results-{ix}-whole-2"));
    let selected = cx.update(|cx| list.read(cx).selected_id().cloned());
    assert_eq!(selected.as_ref(), Some(&started[1]));
}

/// US3.3: a part whose worktree is still set up stops too, and its prompt
/// does not go out.
#[gpui_kit::test]
fn a_part_whose_setup_waits_stops_with_the_others(cx: &mut TestAppContext) {
    let l = lead(
        cx,
        "",
        |root| {
            std::fs::create_dir_all(root.join(".coris")).unwrap();
            let commands = "[setup]\ncopy = [\"missing.txt\"]\n";
            std::fs::write(root.join(".coris/worktree.toml"), commands).unwrap();
            repo(root);
        },
        |s| s.on_prompt("go", split("c1", &three()[..2])),
        Script::new(),
    );
    let o = &l.o;
    send(cx, o, &l.id, "go");
    waits(cx, o, "split-start");
    click(cx, o.window, "split-start");
    let started = parts(cx, &l);
    wait_until(cx, "the setup to fail", |cx| {
        part_state(cx, &l, 1) == PartState::NeedsUser
    });
    let line = label(cx, o.window, "split-line");
    assert_eq!(line, "2 parts \u{b7} 2 need you");
    let before = turns(&l.fake);
    click(cx, o.window, "split-stop");
    for (n, id) in started.iter().enumerate() {
        assert_eq!(part_state(cx, &l, n), PartState::Stopped);
        assert!(worktree(cx, o, id).is_dir());
    }
    a_moment(cx);
    assert_eq!(turns(&l.fake), before);
    assert!(results(cx, o, &l.id).is_empty());
}
