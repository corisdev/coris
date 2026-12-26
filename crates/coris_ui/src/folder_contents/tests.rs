//! `091`: which answers count for a folder's own rules, and the skills of
//! the folders below.

use std::path::Path;

use coris_agent::permissions::Mode;
use coris_project::{FsEvent, brings};
use gpui_kit::TestAppContext;

use super::answers_to;
use crate::agent_sessions::review_tests::{claude, open, prompts, script};
use crate::agent_sessions::window_tests::{agents, send, wait_idle, wait_until};
use crate::files::tests::{Opened, write};
use crate::tests::deliver;

const OWN: &str = ".coris/settings.json";

/// The user allows, or declines, everything `dir` brings now.
pub(crate) fn answer(cx: &mut TestAppContext, o: &Opened, dir: &Path, allowed: bool) {
    let contents = brings::read(dir, &o.proj(), &[]);
    let answers = answers_to(contents.runs(), allowed);
    let folder = o.proj();
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.state.answer_contents(&folder, &answers).unwrap();
            s.refresh_policies(cx);
        })
    });
    cx.run_until_parked();
}

fn mode(cx: &mut TestAppContext, o: &Opened) -> Mode {
    cx.update(|cx| o.shell.read(cx).default_mode(&o.proj()))
}

/// The watcher reports `dir`, and the disk rests.
pub(crate) fn changed(cx: &mut TestAppContext, o: &Opened, dir: &str) {
    let event = FsEvent::DirChanged(o.proj().join(dir));
    deliver(cx, o.window, &o.shell, event);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

/// US2.8.
#[gpui_kit::test]
fn a_folders_own_rules_only_tighten_until_they_are_allowed(cx: &mut TestAppContext) {
    const AUTO: &str = r#"{ "permissions": { "mode": "auto", "edit": "deny" } }"#;
    let o = open(cx, script(), |proj| write(proj, OWN, AUTO));
    let edit = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let policies = o.shell.read(cx).permission_policies();
            let values = &policies[&o.proj()].values;
            values.level(coris_agent::permissions::Action::Edit)
        })
    };
    let deny = coris_agent::permissions::Level::Deny;
    assert_eq!((mode(cx, &o), edit(cx)), (Mode::Ask, deny));
    answer(cx, &o, &o.proj(), true);
    assert_eq!((mode(cx, &o), edit(cx)), (Mode::Auto, deny));
    // Changed again, by whoever it was: also what was allowed waits.
    let more = r#"{ "permissions": { "mode": "auto", "command": "allow" } }"#;
    write(&o.proj(), OWN, more);
    changed(cx, &o, ".coris");
    assert_eq!(mode(cx, &o), Mode::Ask);
}

/// A skill that appears in a folder below is found, and its hook asks with
/// the next message.
#[gpui_kit::test]
fn a_skill_below_asks_with_the_next_message(cx: &mut TestAppContext) {
    const SKILL: &str = "---\nname: a\nhooks:\n  Stop:\n    - hooks:\n        \
        - type: command\n          command: ./run\n---\nText.\n";
    let script = script();
    let o = open(cx, script.clone(), |proj| write(proj, "web/a.txt", ""));
    let id = claude(cx, &o, "go");
    wait_idle(cx, &o, &id);
    write(&o.proj(), "web/.claude/skills/a/SKILL.md", SKILL);
    changed(cx, &o, "web");
    let found = |cx: &mut TestAppContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.update(|cx| !o.shell.read(cx).contents.below[&o.proj()].is_empty())
    };
    wait_until(cx, "the skill", found);
    send(cx, &o, &id, "more");
    cx.run_until_parked();
    let agents = agents(cx, &o);
    cx.update(|cx| {
        let session = agents.read(cx).session(&id).unwrap();
        assert!(session.waits_for_review());
    });
    assert_eq!(prompts(&script), ["go"]);
}
