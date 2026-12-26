//! The line under a turn about the tests that ran after it, with what can be
//! done from there (`specs/082-tests-after-turn`, `TestsAfterTurn.dc.html`
//! cards 1, 4 and 5). Its words are `coris_agent::TestsLine`'s.

use std::path::PathBuf;

use coris_agent::{SessionId, TestsLine, TestsState, TestsStopped, Tone, now_millis};
use coris_project::tasks::TaskKey;
use coris_project::testing::{Pick, TestRunId};
use coris_terminal::TerminalId;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity, Window, div,
};

use crate::Shell;
use crate::after_turn::live_line;
use crate::chat::{act, eid, link};
use crate::icons::{Codicon, codicon};
use crate::tasking::RunIn;
use crate::theme::{self, color, size};
use crate::widgets::spinning;

/// What a line can still do in this window.
#[derive(Clone, Default)]
pub(crate) struct CardState {
    /// It waits or runs in this run of Coris.
    live: bool,
    root: PathBuf,
    picks: Vec<Pick>,
    /// Its run, while nothing ran in the working copy since.
    run: Option<TestRunId>,
    failed: bool,
    /// Another run took the place of its results.
    replaced: bool,
    problems: bool,
    output: Option<TerminalId>,
    install: Option<TaskKey>,
}

impl CardState {
    pub(crate) fn of(shell: &Entity<Shell>, line: &TestsLine, cx: &App) -> Self {
        let Some(live) = live_line(line.id, cx) else {
            return Self::default();
        };
        let run = live.run_in(shell, cx);
        let shell = shell.read(cx);
        Self {
            live: true,
            root: live.root.clone(),
            picks: live.picks.clone(),
            run,
            failed: !shell.tests.failed_in(&live.picks).is_empty(),
            replaced: live.has_run() && run.is_none(),
            problems: run.is_some_and(|run| !shell.build_errors(run, cx).is_empty()),
            output: run.and_then(|run| shell.test_run_terminal(run)),
            install: live.install.clone(),
        }
    }
}

type Act = Box<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// The actions of a line: an id, the label, whether it goes to the agent,
/// and what it does.
fn actions(
    line: &TestsLine,
    state: CardState,
    session: &SessionId,
) -> Vec<(&'static str, &'static str, bool, Act)> {
    let mut out: Vec<(&'static str, &'static str, bool, Act)> = Vec::new();
    if !state.live {
        return out;
    }
    let (id, session) = (line.id, session.clone());
    let CardState {
        root, picks, run, ..
    } = state;
    let output = state.output.map(|terminal| -> (_, _, _, Act) {
        let show = move |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            shell.show_test_terminal(terminal, window, cx)
        };
        ("output", "Show Output", false, Box::new(show))
    });
    match line.state {
        TestsState::Waiting { .. } => {
            let now: Act = Box::new(move |shell, _, cx| shell.run_line_now(id, cx));
            out.push(("now", "Run Now", false, now));
            let cancel: Act = Box::new(move |shell, _, cx| shell.cancel_line(id, cx));
            out.push(("cancel", "Cancel", false, cancel));
        }
        TestsState::Running { .. } => {
            let stop: Act = Box::new(move |shell, _, cx| shell.stop_line(id, cx));
            out.push(("stop", "Stop", false, stop));
        }
        TestsState::Done { failed, .. } if run.is_some() => {
            let show: Act =
                Box::new(move |shell, window, cx| shell.show_tests_of_run(failed > 0, window, cx));
            out.push(("show", "Show", false, show));
            if failed > 0 && state.failed {
                let send: Act = Box::new(move |shell, window, cx| {
                    let failed = shell.tests.failed_in(&picks);
                    shell.send_tests_to(&session, &root, failed, window, cx)
                });
                out.push(("send", "Send failures", true, send));
            }
        }
        TestsState::DidNotBuild | TestsState::DidNotStart => {
            if state.problems {
                let show: Act =
                    Box::new(move |shell, _, cx| shell.show_run_problems(root.clone(), cx));
                out.push(("problems", "Show Problems", false, show));
            } else {
                out.extend(output);
            }
            if let Some(run) = run {
                let send: Act = Box::new(move |shell, window, cx| {
                    shell.send_build_to(&session, run, window, cx)
                });
                out.push(("send", "Send to agent", true, send));
            }
        }
        TestsState::Stopped {
            why: TestsStopped::ByUser,
            ..
        } if !state.replaced => {
            let again: Act =
                Box::new(move |shell, window, cx| shell.run_tests(picks.clone(), window, cx));
            out.push(("again", "Run Again", false, again));
        }
        TestsState::Stopped {
            why: TestsStopped::TooLong,
            ..
        } => out.extend(output),
        TestsState::NotRun(_) => {
            if let Some(task) = state.install {
                let install: Act = Box::new(move |shell, window, cx| {
                    shell.run_task(&task, RunIn::NewTerminal, window, cx)
                });
                out.push(("install", "Run install", false, install));
            }
        }
        _ => {}
    }
    out
}

fn icon(state: &TestsState) -> AnyElement {
    let (icon, token) = match state {
        TestsState::Running { .. } => {
            let ring = codicon(Codicon::Loading, theme::TASK_ROW_ICON, theme::PRIMARY);
            return spinning(ring, "tests-line-spinner");
        }
        TestsState::Waiting { .. } => (Codicon::Clockface, theme::MUTED),
        TestsState::Done { failed: 0, .. } => (Codicon::Pass, theme::SUCCESS),
        TestsState::Done { .. } | TestsState::DidNotBuild | TestsState::DidNotStart => {
            (Codicon::Error, theme::DANGER)
        }
        TestsState::Stopped { .. } => (Codicon::CircleSlash, theme::MUTED),
        TestsState::NotRun(_) => (Codicon::Warning, theme::WARNING),
    };
    codicon(icon, theme::TASK_ROW_ICON, token).into_any_element()
}

pub(crate) fn tone(tone: Tone) -> u32 {
    match tone {
        Tone::Plain => theme::FOREGROUND,
        Tone::Good => theme::SUCCESS,
        Tone::Bad => theme::DANGER,
        Tone::Muted => theme::MUTED,
    }
}

pub(crate) fn element(
    ix: usize,
    line: &TestsLine,
    state: CardState,
    shell: &WeakEntity<Shell>,
    session: &SessionId,
) -> AnyElement {
    let now = now_millis();
    let words = (line.parts(now).into_iter())
        .map(|(text, of)| div().text_color(color(tone(of))).child(text));
    let names: Option<SharedString> = line.all_names().map(Into::into);
    let links = (actions(line, state, session).into_iter()).map(|(id, label, agent, run)| {
        link(
            gpui_kit::ElementId::Name(format!("tests-line-{ix}-{id}").into()),
            label,
        )
        .role(Role::Button)
        .aria_label(label)
        .flex_shrink_0()
        .when(agent, |link| link.text_color(color(theme::AGENT)))
        .on_click(act(shell, move |shell, window, cx| run(shell, window, cx)))
        .test_support()
    });
    div()
        .id(eid("tests-line", ix))
        .role(Role::Status)
        .aria_label(line.text(now))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_14))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::ELEVATED))
        .text_size(theme::text(theme::TEXT_BASE))
        .child(div().flex_shrink_0().child(icon(&line.state)))
        .child(
            // Spaces at the ends of the parts are kept: each is its own text.
            div().flex_1().min_w_0().flex().flex_wrap().children(words),
        )
        .children(links)
        .when_some(names, |this, names| {
            this.tooltip(move |window, cx| Tooltip::new(names.clone()).build(window, cx))
        })
        .test_support()
        .into_any_element()
}
