//! Background tasks in the chat (`073`; `BackgroundTasks.dc.html` @
//! `b882446`): the card where a command went to the background, and the
//! composer's chip with the list of the session's tasks.

use coris_agent::{BackgroundTask, SessionId, StoppedBy, TaskId, TaskKind, TaskList, TaskState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, WeakEntity, deferred, div,
};

use crate::Shell;
use crate::agent_sessions::{AgentSessions, SessionView, duration_text};
use crate::composer::{ComposerMenu, control, popup};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::spinning;

/// Lines of output on a card.
const CARD_LINES: usize = 2;

/// What a card and a row of the list show of a task, read from it before
/// drawing; its whole output is never copied.
#[derive(Clone)]
pub(crate) struct Shown {
    id: TaskId,
    /// The command as the agent gave it.
    pub name: String,
    kind: TaskKind,
    pub call: Option<String>,
    state: TaskState,
    can_stop: bool,
    stop_failed: bool,
    reason: Option<String>,
    /// How long it has run or ran; `None` when nobody knows.
    secs: Option<u64>,
    /// The last lines it wrote, oldest first.
    tail: Vec<String>,
    /// The agent shares what it writes.
    pub shared: bool,
    /// The start of its output is not kept.
    pub cut: bool,
    /// The agent's name.
    pub agent: String,
}

impl Shown {
    pub fn of(agents: &AgentSessions, session: &SessionView, task: &BackgroundTask) -> Self {
        let running = task.state.is_running();
        if running {
            agents.count_task_time();
        }
        let until = task
            .ended_at
            .or_else(|| running.then(coris_agent::now_millis));
        Shown {
            id: task.id.clone(),
            name: if task.name.trim().is_empty() {
                "Background task".into()
            } else {
                task.name.trim().to_owned()
            },
            kind: task.kind,
            call: task.call.clone(),
            state: task.state,
            can_stop: task.can_stop,
            stop_failed: task.stop_failed,
            reason: task
                .reason
                .as_deref()
                .map(coris_agent::one_line)
                .filter(|r| !r.trim().is_empty()),
            secs: until.map(|at| at.saturating_sub(task.started_at) / 1000),
            tail: coris_terminal::plain_tail(task.output.bytes(), CARD_LINES),
            shared: task.output.is_shared(),
            cut: task.output.is_cut(),
            agent: session.info.agent_name.clone(),
        }
    }

    /// The color of its state.
    pub fn token(&self) -> u32 {
        match self.state {
            TaskState::Running | TaskState::Stopping => theme::PRIMARY,
            TaskState::Finished => theme::SUCCESS,
            TaskState::Failed => theme::DANGER,
            TaskState::Ended | TaskState::Stopped(_) | TaskState::NotKnown => theme::MUTED,
        }
    }

    pub fn icon(&self) -> AnyElement {
        let glyph = match self.state {
            TaskState::Running if self.kind == TaskKind::Monitor => Codicon::Eye,
            TaskState::Running | TaskState::Stopping => Codicon::Loading,
            TaskState::Finished => Codicon::Pass,
            // No tick: nobody said that it went well.
            TaskState::Ended => Codicon::CircleLarge,
            TaskState::Failed => Codicon::Error,
            TaskState::Stopped(_) => Codicon::CircleSlash,
            TaskState::NotKnown => Codicon::Question,
        };
        let icon = codicon(glyph, theme::TASK_ICON, self.token());
        if glyph == Codicon::Loading {
            spinning(icon, "task-spinner")
        } else {
            icon.into_any_element()
        }
    }

    /// How it ended, or that it runs, in a word or two.
    fn word(&self) -> &'static str {
        match self.state {
            TaskState::Running if self.stop_failed => "Could not be stopped",
            TaskState::Running => "In background",
            TaskState::Stopping => "Stopping\u{2026}",
            TaskState::Finished => "Finished",
            TaskState::Failed => "Failed",
            TaskState::Ended => "Ended",
            TaskState::Stopped(StoppedBy::CorisClosed) => "Stopped when Coris closed",
            TaskState::Stopped(StoppedBy::User | StoppedBy::Agent) => "Stopped",
            TaskState::NotKnown => "Not known",
        }
    }

    /// The right end of a card: "In background · 4m 12s", "Failed · 48s ·
    /// exit code 3".
    fn status(&self) -> String {
        let word = self.word().to_owned();
        let timed = match self.state {
            TaskState::Running => !self.stop_failed,
            TaskState::Stopping | TaskState::NotKnown => false,
            _ => true,
        };
        let time = self.secs.filter(|_| timed).map(time_text);
        [Some(word), time, self.reason.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }

    /// Over its output: "Running · 4m 12s · started by Claude Code".
    pub fn heading(&self) -> String {
        let word = match self.state {
            TaskState::Running if !self.stop_failed => "Running",
            _ => self.word(),
        };
        [Some(word.to_owned()), self.time(), self.reason.clone()]
            .into_iter()
            .flatten()
            .chain([format!("started by {}", self.agent)])
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }

    /// How long it has run or ran.
    pub fn time(&self) -> Option<String> {
        self.secs.map(time_text)
    }

    /// Its Stop can be pressed.
    pub fn stoppable(&self) -> bool {
        self.state == TaskState::Running && self.can_stop
    }

    /// Under the name when the agent went away.
    fn gone(&self) -> Option<String> {
        (self.state == TaskState::NotKnown)
            .then(|| format!("{} has gone; it may still run", self.agent))
    }

    /// The second line of a row: what a running task does, how another
    /// ended.
    fn detail(&self) -> String {
        match self.state {
            TaskState::Running if self.stop_failed => self.word().into(),
            TaskState::Running if self.kind == TaskKind::Monitor => "Monitor \u{b7} waiting".into(),
            TaskState::Running => self.tail.last().cloned().unwrap_or("Running".into()),
            TaskState::Stopping => self.word().into(),
            TaskState::NotKnown => {
                format!("{} \u{b7} {}", self.word(), self.gone().unwrap_or_default())
            }
            TaskState::Stopped(StoppedBy::CorisClosed) => self.status(),
            _ => {
                let time = self.secs.map(time_text).unwrap_or_default();
                let reason = self.reason.as_ref().map(|r| format!(" \u{b7} {r}"));
                format!("{} in {time}{}", self.word(), reason.unwrap_or_default())
            }
        }
    }

    /// The lines a card shows: what it does now, or the last one of a task
    /// whose end says nothing.
    fn lines(&self) -> &[String] {
        match self.state {
            TaskState::Running | TaskState::Stopping => &self.tail,
            TaskState::Ended => &self.tail[self.tail.len().saturating_sub(1)..],
            _ => &[],
        }
    }

    /// Its Stop, while the agent can stop it alone.
    fn stop(
        &self,
        id: String,
        shell: &WeakEntity<Shell>,
        session: &SessionId,
    ) -> Option<AnyElement> {
        if !self.stoppable() {
            return None;
        }
        let (session, task) = (session.clone(), self.id.clone());
        let button =
            crate::subagents::icon_button(id.into(), Codicon::DebugStop, theme::TASK_ICON, "Stop")
                .on_click(crate::chat::act(shell, move |this, _, cx| {
                    this.agents.read(cx).stop_task(&session, &task);
                }));
        Some(button.test_support().into_any_element())
    }

    /// Opens the tab with its output.
    fn opens(
        &self,
        shell: &WeakEntity<Shell>,
        session: &SessionId,
    ) -> impl Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static {
        let (session, task) = (session.clone(), self.id.clone());
        crate::chat::act(shell, move |this, window, cx| {
            this.open_task_output(&session, &task, window, cx)
        })
    }

    /// Why a running task has no Stop.
    fn no_stop(&self) -> Option<&'static str> {
        (self.state == TaskState::Running && !self.can_stop).then_some("The agent ends this itself")
    }

    /// Its name on one line, all of it on hover.
    fn name(&self, id: String, mono: &SharedString) -> gpui_kit::Stateful<Div> {
        let whole = SharedString::from(self.name.clone());
        div()
            .id(SharedString::from(id))
            .min_w_0()
            .truncate()
            .when(self.kind == TaskKind::Command, |d| {
                d.font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
            })
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .aria_label(whole.clone())
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            .child(coris_agent::one_line(&self.name))
    }
}

/// "48s", "4m 12s", "2h 10m": how long a task ran.
fn time_text(secs: u64) -> String {
    if secs < 3600 {
        duration_text(secs)
    } else {
        short_time(secs)
    }
}

/// "45s", "4m", "2h 10m": the time of a row, which has little room.
fn short_time(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

/// Whether a tool call is drawn as the card of its task. A monitor's keeps
/// its ordinary row, which runs until the monitor ends.
pub(crate) fn has_card(tasks: &TaskList, call: &str) -> bool {
    tasks
        .of_call(call)
        .is_some_and(|t| t.kind != TaskKind::Monitor)
}

/// The card of the task a tool call started, if it started one.
pub(crate) fn card_of(agents: &AgentSessions, session: &SessionView, call: &str) -> Option<Shown> {
    let task = session
        .tasks
        .of_call(call)
        .filter(|t| t.kind != TaskKind::Monitor)?;
    Some(Shown::of(agents, session, task))
}

/// The card in the chat: its state, its time, its Stop and the end of its
/// output.
pub(crate) fn card(
    task: &Shown,
    shell: &WeakEntity<Shell>,
    session: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let key = task.call.as_deref().unwrap_or_default();
    let id = |part: &str| SharedString::from(format!("task-{part}-{key}"));
    let status = SharedString::from(task.status());
    let tip = status.clone();
    let lines = task.lines();
    div()
        .id(id("card"))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::PANEL))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(task.icon())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .child(task.name(format!("task-name-{key}"), mono).test_support()),
                )
                .child(
                    div()
                        .id(id("state"))
                        .max_w(gpui_kit::relative(0.6))
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .aria_label(status.clone())
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .child(status)
                        .test_support(),
                )
                .children(task.stop(format!("task-stop-{key}"), shell, session)),
        )
        .children(task.gone().map(|text| {
            div()
                .id(id("gone"))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(text.clone())
                .child(text)
                .test_support()
        }))
        .when(!lines.is_empty(), |card| {
            card.child(
                div()
                    .id(id("tail"))
                    .py(size(theme::SPACE_8))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::SUNKEN))
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .line_height(gpui_kit::relative(1.6))
                    .text_color(color(theme::FOREGROUND))
                    .aria_label(lines.join("\n"))
                    .children(lines.iter().map(|l| div().truncate().child(l.clone())))
                    .test_support(),
            )
        })
        .child(
            div().flex().child(
                div()
                    .id(id("open"))
                    .text_size(theme::text(theme::TEXT_TAB))
                    .text_color(color(theme::PRIMARY))
                    .cursor_pointer()
                    .child("Open output")
                    .on_click(task.opens(shell, session))
                    .test_support(),
            ),
        )
        .test_support()
        .into_any_element()
}

/// "2 running" in the composer: opens the list.
pub(crate) fn chip(
    id: &SessionId,
    running: usize,
    open: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = id.clone();
    control()
        .id("composer-tasks")
        .cursor_pointer()
        .aria_label(if running == 1 {
            "1 background task running".to_owned()
        } else {
            format!("{running} background tasks running")
        })
        .tooltip(|window, cx| Tooltip::new("Background tasks").build(window, cx))
        .when(open, |c| c.bg(color(theme::ELEVATED)))
        .hover(|c| c.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::Terminal,
            theme::ICON_SIZE_SMALL,
            theme::PRIMARY,
        ))
        .child(format!("{running} running"))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.toggle_composer_menu(&id, ComposerMenu::Tasks, cx)
        }))
        .test_support()
        .into_any_element()
}

/// Where a click on a row's name goes.
#[derive(Clone)]
enum Goes {
    /// To its card, or a monitor's call, in the chat.
    Call(String),
    /// To the transcript of the sub-agent whose task it is.
    Subagent(String),
}

/// One row of the list.
struct Row {
    task: Shown,
    /// The sub-agent whose task it is.
    owner: Option<String>,
    goes: Option<Goes>,
}

impl Row {
    fn of(agents: &AgentSessions, session: &SessionView, task: &BackgroundTask) -> Self {
        let owner = task
            .owner
            .as_deref()
            .and_then(|id| session.conversation.tool_call(id))
            .and_then(|call| crate::subagents::Subagent::of(call, &session.conversation, false));
        let goes = match &owner {
            Some(agent) => Some(Goes::Subagent(agent.id.clone())),
            None => task
                .call
                .clone()
                .filter(|c| session.conversation.tool_call(c).is_some())
                .map(Goes::Call),
        };
        Row {
            task: Shown::of(agents, session, task),
            owner: owner.map(|agent| agent.line()),
            goes,
        }
    }
}

/// The tasks of a session over its composer: what runs, then the last ones
/// that ended.
pub(crate) fn list(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    mono: &SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (running, ended): (Vec<Row>, Vec<Row>) = {
        let a = agents.read(cx);
        let Some(s) = a.session(id) else {
            return div().into_any_element();
        };
        let rows = |tasks: Vec<&BackgroundTask>| -> Vec<Row> {
            tasks.into_iter().map(|t| Row::of(a, s, t)).collect()
        };
        (rows(s.tasks.running()), rows(s.tasks.ended()))
    };
    let count = format!("{} running", running.len());
    let caption = |text: &'static str| {
        div()
            .px(size(theme::SPACE_12))
            .py(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_XS))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(theme::MUTED))
            .child(text)
    };
    let close = id.clone();
    let header = div()
        .pt(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .pb(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Background tasks"),
        )
        .child(
            div()
                .id("task-list-count")
                .flex_1()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(count.clone())
                .child(count)
                .test_support(),
        )
        .child(
            crate::subagents::icon_button(
                "task-list-close".into(),
                Codicon::Close,
                theme::TASK_ICON,
                "Close",
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.close_composer_menu(&close, cx);
            }))
            .test_support(),
        );
    let ended_at = running.len();
    let mut rows = div()
        .id("task-list-rows")
        .max_h(size(theme::SUBAGENTS_MENU_MAX_HEIGHT))
        .overflow_y_scroll()
        .pb(size(theme::SPACE_6))
        .flex()
        .flex_col();
    if !running.is_empty() {
        rows = rows.child(caption("RUNNING"));
        for (n, task) in running.iter().enumerate() {
            rows = rows.child(row(n, task, id, mono, cx));
        }
    }
    if !ended.is_empty() {
        rows = rows.child(
            caption("ENDED")
                .pt(size(theme::SPACE_8))
                .when(ended_at > 0, |c| {
                    c.border_t_1().border_color(color(theme::BORDER_STRONG))
                }),
        );
        for (n, task) in ended.iter().enumerate() {
            rows = rows.child(row(ended_at + n, task, id, mono, cx));
        }
    }
    deferred(
        popup("task-list", theme::AGENT_MAP_WIDTH)
            .left_0()
            .bottom_full()
            .mb(size(theme::COMPOSER_MENU_GAP))
            .py_0()
            .child(header)
            .child(rows)
            .test_support(),
    )
    .into_any_element()
}

fn row(
    n: usize,
    row: &Row,
    id: &SessionId,
    mono: &SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let task = &row.task;
    let detail = match &row.owner {
        Some(owner) => format!("{owner} \u{b7} {}", task.detail()),
        None => task.detail(),
    };
    let time = task.secs.filter(|_| task.state.is_running());
    let shell = cx.entity().downgrade();
    let mut name = task.name(format!("task-row-name-{n}"), mono);
    if let Some(goes) = row.goes.clone() {
        let id = id.clone();
        name = name
            .cursor_pointer()
            .hover(|s| s.text_color(color(theme::PRIMARY)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.agents.update(cx, |a, cx| match &goes {
                    Goes::Call(call) => a.reveal_call(&id, call, cx),
                    Goes::Subagent(child) => a.open_subagent(&id, child, cx),
                });
            }));
    }
    div()
        .id(SharedString::from(format!("task-row-{n}")))
        .py(size(theme::SPACE_7))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .child(task.icon())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().flex().min_w_0().child(name.test_support()))
                .child(
                    div()
                        .id(SharedString::from(format!("task-row-detail-{n}")))
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .aria_label(detail.clone())
                        .when_some(task.no_stop(), |d, tip| {
                            d.tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                        })
                        .child(detail)
                        .test_support(),
                ),
        )
        .children(time.map(|secs| {
            div()
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(short_time(secs))
        }))
        .child(
            crate::subagents::icon_button(
                format!("task-row-open-{n}").into(),
                Codicon::Output,
                theme::TASK_ICON,
                "Open output",
            )
            .on_click(task.opens(&shell, id))
            .test_support(),
        )
        .children(task.stop(format!("task-row-stop-{n}"), &shell, id))
        .test_support()
        .into_any_element()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::{Cell, RefCell};
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use coris_agent::testing::{Script, Step};
    use coris_agent::{
        AgentEvent, BackgroundTask, Entry, SessionEvent, SessionId, SessionState, StoppedBy,
        TaskChange, TaskId, TaskKind, TaskOutput, TaskState, ToolKind, ToolStatus, now_millis,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use crate::agent_sessions::window_tests::{
        agents, entries, fake_agent, focus_composer, forget_sessions, index_of, open_with, repo,
        send, start, state, wait_idle, wait_until,
    };
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};

    /// A session of an agent of version 2 that answered "go" with `steps`.
    fn went(cx: &mut TestAppContext, mut script: Script) -> (Opened, SessionId) {
        script.v2 = true;
        let o = open_with(cx, script, "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        (o, id)
    }

    /// A session whose transcript has the calls `ids`, ended at once.
    pub(crate) fn with_calls(cx: &mut TestAppContext, ids: &[&str]) -> (Opened, SessionId) {
        let mut steps: Vec<Step> = Vec::new();
        for id in ids {
            steps.push(Step::in_background(id, &format!("run {id}")));
        }
        steps.push(Step::say("", &["ok"]));
        let (o, id) = went(cx, Script::new().on_prompt("*", steps));
        let last = ids.last().map(|s| s.to_string());
        wait_until(cx, "the calls", |cx| {
            last.as_ref().is_none_or(|last| {
                entries(cx, &o, &id)
                    .iter()
                    .any(|e| matches!(e, Entry::Tool(t) if t.id == *last))
            })
        });
        wait_idle(cx, &o, &id);
        (o, id)
    }

    pub(crate) fn task(id: &str, secs: u64) -> BackgroundTask {
        BackgroundTask {
            id: TaskId(id.into()),
            owner: None,
            name: format!("run {id}"),
            kind: TaskKind::Command,
            call: Some(id.into()),
            can_stop: true,
            state: TaskState::Running,
            // Half a second, so the label does not turn during the test.
            started_at: now_millis() - secs * 1000 - 200,
            ended_at: None,
            reason: None,
            stop_failed: false,
            output: TaskOutput::default(),
        }
    }

    fn event(id: &SessionId, change: TaskChange) -> AgentEvent {
        AgentEvent::Session {
            session: id.clone(),
            event: SessionEvent::Task(change),
        }
    }

    /// A session that has `pnpm dev` in the background.
    pub(crate) fn give_task(cx: &mut TestAppContext, o: &Opened, id: &SessionId) {
        let mut dev = task("t", 5);
        dev.name = "pnpm dev".into();
        told(cx, o, id, TaskChange::Started(dev));
    }

    /// The agent reports `change`.
    pub(crate) fn told(cx: &mut TestAppContext, o: &Opened, id: &SessionId, change: TaskChange) {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.on_event("fake", 0, event(id, change), cx);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    pub(crate) fn output(id: &str, text: &str) -> TaskChange {
        TaskChange::Output {
            id: TaskId(id.into()),
            bytes: text.into(),
            replace: true,
        }
    }

    pub(crate) fn ended(id: &str, state: TaskState, reason: Option<&str>, at: u64) -> TaskChange {
        TaskChange::Ended {
            id: TaskId(id.into()),
            state,
            reason: reason.map(str::to_owned),
            at,
        }
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &'static str) {
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
    }

    /// US1.1 to US1.4 and US1.7, over the protocol.
    #[gpui_kit::test]
    fn a_command_in_the_background_shows_until_it_ends(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "go",
                vec![
                    Step::in_background("t1", "pnpm dev"),
                    Step::in_background("t2", "pnpm e2e"),
                    Step::background(&["t1", "t2"]),
                    Step::say("", &["Both run."]),
                ],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])])
            .after_prompt(vec![
                Step::task_output("t1", "one\ntwo\n\u{1b}[32mthree\u{1b}[0m\n"),
                Step::WaitFor("fail".into()),
                Step::task_exit("t2", Some(3)),
                Step::background(&["t1"]),
                Step::WaitFor("finish".into()),
                Step::task_exit("t1", Some(0)),
                Step::background(&[]),
            ]);
        let log = script.clone();
        let (o, id) = went(cx, script);
        wait_until(cx, "the output", |cx| {
            // Output alone is drawn a moment later.
            cx.executor().advance_clock(Duration::from_millis(100));
            present(cx, o.window, "task-tail-t1")
        });
        wait_idle(cx, &o, &id);
        // The last two lines, as plain text; none for a task that wrote none.
        assert_eq!(label(cx, o.window, "task-tail-t1"), "two\nthree");
        assert!(!present(cx, o.window, "task-tail-t2"));
        for call in ["t1", "t2"] {
            let status = label(cx, o.window, &format!("task-state-{call}"));
            assert!(status.starts_with("In background \u{b7} "), "{status}");
        }
        assert_eq!(label(cx, o.window, "task-name-t1"), "pnpm dev");
        assert_eq!(
            label(cx, o.window, "composer-tasks"),
            "2 background tasks running"
        );
        // Idle, and it says so in the sidebar.
        let row = format!("session-tasks-{}", id.0);
        assert_eq!(label(cx, o.window, &row), "2 background tasks");
        assert_eq!(state(cx, &o, &id), SessionState::Idle);

        // Another turn leaves the cards where they are.
        send(cx, &o, &id, "more");
        wait_idle(cx, &o, &id);
        assert!(present(cx, o.window, "task-card-t1"));
        log.release("fail");
        wait_until(cx, "the failure", |cx| {
            label(cx, o.window, "task-state-t2").starts_with("Failed")
        });
        let status = label(cx, o.window, "task-state-t2");
        assert!(status.ends_with(" \u{b7} exit code 3"), "{status}");
        assert_eq!(label(cx, o.window, &row), "1 background task");
        log.release("finish");
        wait_until(cx, "the end", |cx| {
            label(cx, o.window, "task-state-t1").starts_with("Finished \u{b7} ")
        });
        // Nothing runs: the chip and the sidebar's number go.
        assert!(!present(cx, o.window, "task-tail-t1"));
        assert!(!present(cx, o.window, "composer-tasks"));
        assert!(!present(cx, o.window, &row));
    }

    #[test]
    fn times_leave_the_seconds_out_after_an_hour() {
        let times = [48, 252, 7_800].map(|s| (super::time_text(s), super::short_time(s)));
        let want = [("48s", "48s"), ("4m 12s", "4m"), ("2h 10m", "2h 10m")];
        assert_eq!(times, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
    }

    /// Every state on the card (US1.3 and the texts of `contracts/ui.md`).
    #[gpui_kit::test]
    fn the_card_says_how_a_task_stands(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["t"]);
        let mut now = task("t", 252);
        let card = |cx: &mut TestAppContext| label(cx, o.window, "task-state-t");
        told(cx, &o, &id, TaskChange::Started(now.clone()));
        told(cx, &o, &id, output("t", "first\nlast\n"));
        assert_eq!(card(cx), "In background \u{b7} 4m 12s");
        told(cx, &o, &id, TaskChange::Stopping(now.id.clone()));
        assert_eq!(card(cx), "Stopping\u{2026}");
        told(cx, &o, &id, TaskChange::StopFailed(now.id.clone()));
        assert_eq!(card(cx), "Could not be stopped");

        let at = now.started_at + 48_000;
        let states = [
            (TaskState::Finished, None, "Finished \u{b7} 48s"),
            (
                TaskState::Failed,
                Some("exit\ncode 3"),
                "Failed \u{b7} 48s \u{b7} exit code 3",
            ),
            (TaskState::Ended, None, "Ended \u{b7} 48s"),
            (
                TaskState::Stopped(StoppedBy::User),
                None,
                "Stopped \u{b7} 48s",
            ),
            (
                TaskState::Stopped(StoppedBy::CorisClosed),
                None,
                "Stopped when Coris closed \u{b7} 48s",
            ),
            (TaskState::NotKnown, None, "Not known"),
        ];
        for (state, reason, text) in states {
            let agents = agents(cx, &o);
            now.state = state;
            now.reason = reason.map(str::to_owned);
            now.ended_at = Some(at);
            now.output.set(b"first\nlast\n");
            cx.update(|cx| {
                agents.update(cx, |a, cx| {
                    let s = a.session_mut(&id).unwrap();
                    s.tasks = Default::default();
                    s.tasks.apply(TaskChange::Started(now.clone()));
                    cx.notify();
                })
            });
            cx.run_until_parked();
            assert_eq!(card(cx), text);
            // The last line tells how an end nobody explains went.
            let ended = state == TaskState::Ended;
            assert_eq!(present(cx, o.window, "task-tail-t"), ended, "{state:?}");
            if ended {
                assert_eq!(label(cx, o.window, "task-tail-t"), "last");
            }
        }
        assert_eq!(
            label(cx, o.window, "task-gone-t"),
            "Fake has gone; it may still run"
        );
    }

    /// A card stands apart from the calls around it, and a folded turn keeps
    /// it in sight (US1.2).
    #[gpui_kit::test]
    fn a_card_leaves_its_group_and_stays_when_the_turn_folds(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["a", "t", "b"]);
        let at = |cx: &mut TestAppContext, call: &str| {
            index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(t) if t.id == call))
        };
        let (a, b) = (at(cx, "a"), at(cx, "b"));
        assert!(present(cx, o.window, &format!("tool-group-{a}")));
        assert!(!present(cx, o.window, &format!("tool-group-{b}")));
        // A command that was in the foreground: its card changes in place.
        told(cx, &o, &id, TaskChange::Started(task("t", 1)));
        assert!(present(cx, o.window, "task-card-t"));
        assert!(present(cx, o.window, &format!("tool-group-{a}")));
        assert!(present(cx, o.window, &format!("tool-group-{b}")));
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |s, cx| {
                s.session_mut(&id).unwrap().folded.insert(a);
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, &format!("tool-group-{b}")));
        assert!(present(cx, o.window, "task-card-t"));
    }

    /// US1.5 and US1.8: the list, its order, its rows and what closes it.
    #[gpui_kit::test]
    fn the_list_shows_what_runs_and_what_ended(cx: &mut TestAppContext) {
        let ids = ["old", "new", "x", "y"];
        let (o, id) = with_calls(cx, &ids);
        for (n, call) in ids.iter().enumerate() {
            let mut task = task(call, 500 - n as u64 * 100);
            if *call == "new" {
                task.name = "for i in 1 2\ndo echo $i\ndone".into();
            }
            told(cx, &o, &id, TaskChange::Started(task));
        }
        told(cx, &o, &id, output("old", "page reload\n"));
        let start = |cx: &mut TestAppContext, call: &str| {
            let agents = agents(cx, &o);
            cx.update(|cx| {
                let s = agents.read(cx).session(&id).unwrap();
                s.tasks.of_call(call).unwrap().started_at
            })
        };
        let (x, y) = (start(cx, "x"), start(cx, "y"));
        let done = ended("x", TaskState::Finished, None, x + 363_000);
        told(cx, &o, &id, done);
        let failed = ended("y", TaskState::Failed, Some("exit code 1"), y + 2_000);
        told(cx, &o, &id, failed);

        click(cx, o.window, "composer-tasks");
        assert_eq!(label(cx, o.window, "task-list-count"), "2 running");
        let row = |cx: &mut TestAppContext, n: usize| {
            (
                label(cx, o.window, &format!("task-row-name-{n}")),
                label(cx, o.window, &format!("task-row-detail-{n}")),
            )
        };
        // Newest first; the whole of a name of several lines on hover.
        assert_eq!(
            row(cx, 0),
            ("for i in 1 2\ndo echo $i\ndone".into(), "Running".into())
        );
        assert_eq!(row(cx, 1), ("run old".into(), "page reload".into()));
        let mut last = [row(cx, 2), row(cx, 3)];
        last.sort();
        assert_eq!(
            last,
            [
                ("run x".into(), "Finished in 6m 3s".into()),
                ("run y".into(), "Failed in 2s \u{b7} exit code 1".into()),
            ]
        );
        assert!(!present(cx, o.window, "task-row-4"));
        // Same height for one line and for several.
        let heights: Vec<_> = (0..2)
            .map(|n| {
                with(cx, o.window, |w, _| {
                    w.find(format!("task-row-name-{n}")).bounds().size.height
                })
            })
            .collect();
        assert_eq!(heights[0], heights[1]);

        // ×, Esc and a click outside close it.
        click(cx, o.window, "task-list-close");
        assert!(!present(cx, o.window, "task-list"));
        click(cx, o.window, "composer-tasks");
        focus_composer(cx, &o, &id);
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "task-list"));
        click(cx, o.window, "composer-tasks");
        with(cx, o.window, |w, cx| {
            let corner = gpui_kit::point(gpui_kit::px(4.), gpui_kit::px(4.));
            w.click_at("composer-menu-backdrop", corner, cx)
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, "task-list"));

        // It stays when the last one ends, until it is closed.
        click(cx, o.window, "composer-tasks");
        for call in ["old", "new"] {
            let done = ended(call, TaskState::Finished, None, now_millis());
            told(cx, &o, &id, done);
        }
        assert!(!present(cx, o.window, "composer-tasks"));
        assert_eq!(label(cx, o.window, "task-list-count"), "0 running");
    }

    /// US1.8: a click on a name brings its card into view.
    #[gpui_kit::test]
    fn a_name_in_the_list_scrolls_to_its_card(cx: &mut TestAppContext) {
        let mut steps = vec![Step::in_background("t", "pnpm dev")];
        steps.push(Step::background(&["t"]));
        for n in 0..60 {
            steps.push(Step::say(&format!("m{n}"), &["A line of the reply."]));
            steps.push(Step::think(&["Thinking."]));
        }
        let (o, id) = went(cx, Script::new().on_prompt("*", steps));
        wait_until(cx, "the task", |cx| present(cx, o.window, "composer-tasks"));
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "task-card-t"));
        click(cx, o.window, "composer-tasks");
        click(cx, o.window, "task-row-name-0");
        assert!(present(cx, o.window, "task-card-t"));
    }

    /// US1.6: a monitor has no card; its call runs in the chat.
    #[gpui_kit::test]
    fn a_monitor_is_in_the_list_only(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "*",
            vec![
                Step::tool("w", ToolKind::Other, "Monitor", ToolStatus::Running),
                Step::Background {
                    commands: Vec::new(),
                    calls: vec!["w".into()],
                    agents: Vec::new(),
                },
                Step::say("", &["Watching."]),
            ],
        );
        let (o, id) = went(cx, script);
        wait_until(cx, "the monitor", |cx| {
            present(cx, o.window, "composer-tasks")
        });
        let agents = agents(cx, &o);
        let kind = cx.update(|cx| {
            let s = agents.read(cx).session(&id).unwrap();
            s.tasks.of_call("w").unwrap().kind
        });
        assert_eq!(kind, TaskKind::Monitor);
        assert!(!present(cx, o.window, "task-card-w"));
        let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Tool(_)));
        assert!(present(cx, o.window, &format!("tool-group-{ix}")));
        click(cx, o.window, "composer-tasks");
        assert_eq!(
            label(cx, o.window, "task-row-detail-0"),
            "Monitor \u{b7} waiting"
        );
    }

    /// A sub-agent's task: in the list with its name, its card in the
    /// sub-agent's transcript.
    #[gpui_kit::test]
    fn a_sub_agents_task_opens_its_transcript(cx: &mut TestAppContext) {
        let running = serde_json::json!({ "state": "running" });
        let script = Script::new().on_prompt(
            "*",
            vec![
                Step::child("c1", "Run the tests", "Explore", running),
                Step::in_background("t9", "cargo test").on("c1"),
                Step::background(&["t9"]).on("c1"),
                Step::WaitCancel,
            ],
        );
        let (o, id) = went(cx, script);
        wait_until(cx, "the task", |cx| present(cx, o.window, "composer-tasks"));
        assert!(!present(cx, o.window, "task-card-t9"));
        click(cx, o.window, "composer-tasks");
        assert_eq!(
            label(cx, o.window, "task-row-detail-0"),
            "Explore \u{b7} Run the tests \u{b7} Running"
        );
        click(cx, o.window, "task-row-name-0");
        assert!(!present(cx, o.window, "task-list"));
        assert!(present(cx, o.window, "subagent-pane"));
        assert!(label(cx, o.window, "task-state-t9").starts_with("In background"));
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
    }

    /// The conversation goes back to before the task: the card goes, and the
    /// list keeps what still runs.
    #[gpui_kit::test]
    fn a_task_stays_in_the_list_when_its_card_is_rewound(cx: &mut TestAppContext) {
        let mut script = Script::new()
            .on_prompt(
                "*",
                vec![
                    Step::in_background("t", "pnpm dev"),
                    Step::background(&["t"]),
                    Step::say("", &["ok"]),
                ],
            )
            .caps(false, false, true, true, false)
            .echo_ids(true)
            .supports_load(true, Vec::new());
        script.rewind = true;
        script.v2 = true;
        let o = open_with(cx, script, "", repo);
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        wait_until(cx, "the task and the checkpoint", |cx| {
            present(cx, o.window, "task-card-t")
                && entries(cx, &o, &id).iter().any(|e| {
                    matches!(
                        e,
                        Entry::User {
                            checkpoint: Some(_),
                            rewind_cursor: Some(_),
                            ..
                        }
                    )
                })
        });
        wait_idle(cx, &o, &id);
        let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::User { .. }));
        click(cx, o.window, &format!("restore-checkpoint-{ix}"));
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-restore-conversation")
        });
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the cut", |cx| !present(cx, o.window, "task-card-t"));
        assert_eq!(
            label(cx, o.window, "composer-tasks"),
            "1 background task running"
        );
        click(cx, o.window, "composer-tasks");
        assert_eq!(label(cx, o.window, "task-row-name-0"), "pnpm dev");
        // There is nothing to scroll to.
        click(cx, o.window, "task-row-name-0");
        assert!(present(cx, o.window, "task-list"));
    }

    /// Another session with the same calls, as a fork has, shows them as
    /// ordinary calls; after a restart the first one's cards say what
    /// happened (US3.5).
    #[gpui_kit::test]
    fn tasks_belong_to_their_session_and_come_back_stopped(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["t"]);
        let other = start(cx, &o, "go");
        wait_until(cx, "the other session's call", |cx| {
            entries(cx, &o, &other)
                .iter()
                .any(|e| matches!(e, Entry::Tool(_)))
        });
        wait_idle(cx, &o, &other);
        told(cx, &o, &id, TaskChange::Started(task("t", 5)));
        told(cx, &o, &id, output("t", "ready\n"));
        assert!(!present(cx, o.window, "task-card-t"));
        assert!(!present(cx, o.window, "composer-tasks"));
        assert!(present(cx, o.window, &format!("session-tasks-{}", id.0)));
        assert!(!present(
            cx,
            o.window,
            &format!("session-tasks-{}", other.0)
        ));

        forget_sessions(cx, &o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.restore_sessions(w, cx))
        });
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.select(&id, cx)));
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "task-state-t"),
            "Stopped when Coris closed"
        );
        assert!(!present(cx, o.window, "composer-tasks"));
    }

    /// Clear: the tasks go with the conversation into its copy.
    #[gpui_kit::test]
    fn clear_moves_the_tasks_to_the_copy(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["t"]);
        told(cx, &o, &id, TaskChange::Started(task("t", 5)));
        let agents = agents(cx, &o);
        let copy_composer = with(cx, o.window, |w, cx| {
            gpui_kit::AppContext::new(cx, |cx| {
                gpui_kit::component::input::TextareaState::new(w, cx)
            })
        });
        let copy = cx.update(|cx| agents.update(cx, |a, cx| a.clear(&id, copy_composer, cx)));
        cx.run_until_parked();
        let states = |cx: &mut TestAppContext, id: &SessionId| {
            cx.update(|cx| {
                let s = agents.read(cx).session(id).unwrap();
                s.tasks.of_call("t").map(|t| t.state)
            })
        };
        assert_eq!(states(cx, &id), None);
        assert_eq!(
            states(cx, &copy.unwrap()),
            Some(TaskState::Stopped(StoppedBy::User))
        );
    }

    /// FR-008: output alone redraws at most ten times a second, and the
    /// times count only while one is on screen.
    #[gpui_kit::test]
    fn output_redraws_ten_times_a_second_at_most(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "*",
                vec![
                    Step::in_background("t", "yes"),
                    Step::background(&["t"]),
                    Step::say("", &["ok"]),
                ],
            )
            .after_prompt(
                std::iter::once(Step::WaitFor("write".into()))
                    .chain((0..300).map(|n| Step::task_output("t", &format!("line {n}\n"))))
                    .collect(),
            );
        let log = script.clone();
        let (o, id) = went(cx, script);
        wait_until(cx, "the task", |cx| present(cx, o.window, "task-card-t"));
        wait_idle(cx, &o, &id);
        let agents = agents(cx, &o);
        let redraws = Rc::new(Cell::new(0));
        let seen = redraws.clone();
        let _watch = cx.update(|cx| cx.observe(&agents, move |_, _| seen.set(seen.get() + 1)));
        log.release("write");
        // The clock stands still: nothing is drawn, whatever arrives.
        wait_until(cx, "the output", |cx| {
            cx.update(|cx| {
                let s = agents.read(cx).session(&id).unwrap();
                s.tasks.of_call("t").unwrap().output.bytes() == b"line 299\n"
            })
        });
        assert_eq!(redraws.get(), 0);
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert_eq!(redraws.get(), 1);
        assert_eq!(label(cx, o.window, "task-tail-t"), "line 299");

        // On screen its time counts each second; in another session not.
        let ticks = |cx: &mut TestAppContext| {
            let before = redraws.get();
            for _ in 0..3 {
                cx.executor().advance_clock(Duration::from_secs(1));
                cx.run_until_parked();
                with(cx, o.window, |_, _| ());
            }
            redraws.get() - before
        };
        assert!(ticks(cx) >= 3);
        let other = start(cx, &o, "");
        wait_idle(cx, &o, &other);
        ticks(cx);
        assert_eq!(ticks(cx), 0);
    }

    /// SC-004, over the protocol: 10,000 lines a second for a minute, with the
    /// card on screen, the tab closed and someone typing.
    #[gpui_kit::test]
    #[ignore = "timing; run with --release -- --ignored --nocapture"]
    fn output_time(cx: &mut TestAppContext) {
        const SECS: u64 = 60;
        // More than 10,000 a second: the pauses come out longer than asked.
        const LINES: usize = 260;
        let text: String = (0..LINES)
            .map(|n| format!("[vite] page reload src/pages/cart-{n}.tsx\n"))
            .collect();
        let chunk = Step::TaskOutput {
            id: "t".into(),
            text,
            replace: false,
        };
        let chunks = SECS as usize * 50;
        let writes = vec![
            Step::WaitFor("write".into()),
            Step::Repeat(chunks, vec![chunk, Step::Sleep(20)]),
            Step::task_exit("t", Some(0)),
            Step::background(&[]),
        ];
        let script = Script::new()
            .on_prompt(
                "*",
                vec![
                    Step::in_background("t", "pnpm dev"),
                    Step::background(&["t"]),
                    Step::say("", &["ok"]),
                ],
            )
            .after_prompt(writes);
        let log = script.clone();
        let (o, id) = went(cx, script);
        wait_until(cx, "the task", |cx| present(cx, o.window, "task-card-t"));
        wait_idle(cx, &o, &id);
        focus_composer(cx, &o, &id);

        let memory = || -> u64 {
            let ps = std::process::Command::new("ps")
                .args(["-o", "rss=", "-p", &std::process::id().to_string()])
                .output()
                .unwrap();
            let kb = String::from_utf8(ps.stdout).unwrap();
            kb.trim().parse::<u64>().unwrap() * 1024
        };
        // About 60 frames a second, each with what came since and one key;
        // the time they hold the interface's thread.
        let mut last = Instant::now();
        let mut frame = |cx: &mut TestAppContext, n: usize| {
            let begun = Instant::now();
            cx.executor().advance_clock(begun - last);
            last = begun;
            cx.run_until_parked();
            press(
                cx,
                &o,
                if n.is_multiple_of(2) {
                    "a"
                } else {
                    "backspace"
                },
            );
            let held = begun.elapsed();
            std::thread::sleep(Duration::from_millis(16).saturating_sub(held));
            held
        };
        let report = |what: &str, mut held: Vec<Duration>| {
            held.sort();
            let ms = |part: usize| held[(held.len() - 1) * part / 100].as_secs_f64() * 1e3;
            println!(
                "{what}: median {:.2} ms, 99% {:.2} ms, longest {:.2} ms, {} frames",
                ms(50),
                ms(99),
                ms(100),
                held.len()
            );
        };
        let quiet = (0..300).map(|n| frame(cx, n)).collect();
        report("typing alone", quiet);

        let before = memory();
        let mut most = before;
        let begun = Instant::now();
        log.release("write");
        let mut held = Vec::new();
        while task_state(cx, &o, &id, "t").is_running() {
            assert!(begun.elapsed() < Duration::from_secs(3 * SECS), "no end");
            held.push(frame(cx, held.len()));
            if held.len().is_multiple_of(60) {
                most = most.max(memory());
            }
        }
        let rate = (chunks * LINES) as f64 / begun.elapsed().as_secs_f64();
        let mb = |bytes: u64| bytes as f64 / f64::from(1 << 20);
        let grown = most.max(memory()) - before;
        report("typing while it writes", held);
        println!(
            "{rate:.0} lines a second for {:.0} s; memory {:.1} MB, at most {:.1} MB more",
            begun.elapsed().as_secs_f64(),
            mb(before),
            mb(grown)
        );
        assert!(rate >= 10_000., "too slow to count");
        assert!(grown <= 5 << 20);
    }

    /// A session with a turn, with `pnpm dev` in the background, with both
    /// or with neither.
    pub(crate) fn at_work(cx: &mut TestAppContext, turn: bool, task: bool) -> (Opened, SessionId) {
        let mut steps = Vec::new();
        if task {
            steps.push(Step::in_background("t", "pnpm dev"));
            steps.push(Step::background(&["t"]));
        }
        steps.push(Step::say("", &["ok"]));
        if turn {
            steps.push(Step::WaitCancel);
        }
        let (o, id) = went(cx, Script::new().on_prompt("*", steps));
        if task {
            wait_until(cx, "the task", |cx| present(cx, o.window, "task-card-t"));
        }
        if turn {
            wait_until(cx, "the turn", |cx| state(cx, &o, &id).is_live_turn());
        } else {
            wait_idle(cx, &o, &id);
        }
        (o, id)
    }

    fn task_state(cx: &mut TestAppContext, o: &Opened, id: &SessionId, call: &str) -> TaskState {
        let agents = agents(cx, o);
        cx.update(|cx| {
            let s = agents.read(cx).session(id).unwrap();
            s.tasks.of_call(call).unwrap().state
        })
    }

    fn stops(log: &Script) -> Vec<String> {
        let calls = log.calls().into_iter();
        calls.filter(|c| c.starts_with("task/stop:")).collect()
    }

    /// US2.1 and US2.4: Stop ends that task; the turn and the other go on.
    /// Stop of the turn leaves the other.
    #[gpui_kit::test]
    fn stop_on_a_card_ends_that_task_only(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt(
            "*",
            vec![
                Step::in_background("a", "pnpm dev"),
                Step::in_background("b", "pnpm e2e"),
                Step::background(&["a", "b"]),
                Step::WaitCancel,
            ],
        );
        let log = script.clone();
        let (o, id) = went(cx, script);
        wait_until(cx, "the tasks", |cx| present(cx, o.window, "task-stop-b"));
        click(cx, o.window, "task-stop-a");
        wait_until(cx, "the end", |cx| {
            label(cx, o.window, "task-state-a").starts_with("Stopped \u{b7} ")
        });
        assert!(!present(cx, o.window, "task-stop-a"));
        assert!(state(cx, &o, &id).is_live_turn());
        assert_eq!(task_state(cx, &o, &id, "b"), TaskState::Running);
        assert_eq!(stops(&log).len(), 1);
        assert!(stops(&log)[0].ends_with(":a"));

        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        assert_eq!(task_state(cx, &o, &id, "b"), TaskState::Running);
        assert!(present(cx, o.window, "task-stop-b"));
        assert_eq!(stops(&log).len(), 1);
    }

    /// US2.1 and US2.3 in the list.
    #[gpui_kit::test]
    fn stop_in_the_list_waits_and_says_when_it_failed(cx: &mut TestAppContext) {
        use coris_agent::testing::StopTask;
        for how in [StopTask::NoAnswer, StopTask::Refuses] {
            let mut script = Script::new().on_prompt(
                "*",
                vec![
                    Step::in_background("t", "pnpm dev"),
                    Step::background(&["t"]),
                    Step::say("", &["ok"]),
                ],
            );
            script.stop_task = how;
            let (o, id) = went(cx, script);
            wait_until(cx, "the task", |cx| present(cx, o.window, "composer-tasks"));
            wait_idle(cx, &o, &id);
            click(cx, o.window, "composer-tasks");
            click(cx, o.window, "task-row-stop-0");
            let text = if how == StopTask::NoAnswer {
                "Stopping\u{2026}"
            } else {
                "Could not be stopped"
            };
            wait_until(cx, text, |cx| {
                label(cx, o.window, "task-row-detail-0") == text
            });
            assert_eq!(label(cx, o.window, "task-state-t"), text);
            // It can be asked again only once it failed.
            let again = how == StopTask::Refuses;
            for button in ["task-row-stop-0", "task-stop-t"] {
                assert_eq!(present(cx, o.window, button), again, "{how:?}");
            }
        }
    }

    /// US2.2.
    #[gpui_kit::test]
    fn a_task_that_cannot_be_stopped_alone_has_no_stop(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["t"]);
        let mut alone = task("t", 5);
        alone.can_stop = false;
        told(cx, &o, &id, TaskChange::Started(alone));
        click(cx, o.window, "composer-tasks");
        assert!(present(cx, o.window, "task-row-0"));
        assert!(!present(cx, o.window, "task-row-stop-0"));
        assert!(!present(cx, o.window, "task-stop-t"));
        let agents = agents(cx, &o);
        let tip = cx.update(|cx| {
            let a = agents.read(cx);
            super::card_of(a, a.session(&id).unwrap(), "t")
                .unwrap()
                .no_stop()
        });
        assert_eq!(tip, Some("The agent ends this itself"));
    }

    /// US3.6: the agent's process ends by itself.
    #[gpui_kit::test]
    fn a_task_whose_agent_went_is_not_known(cx: &mut TestAppContext) {
        let script = Script::new()
            .on_prompt(
                "*",
                vec![
                    Step::in_background("t", "pnpm dev"),
                    Step::background(&["t"]),
                    Step::say("", &["ok"]),
                ],
            )
            .after_prompt(vec![Step::WaitFor("die".into()), Step::Exit(1)]);
        let log = script.clone();
        let (o, id) = went(cx, script);
        wait_until(cx, "the task", |cx| present(cx, o.window, "composer-tasks"));
        wait_idle(cx, &o, &id);
        click(cx, o.window, "composer-tasks");
        log.release("die");
        let gone = "Fake has gone; it may still run";
        wait_until(cx, "the end", |cx| present(cx, o.window, "task-gone-t"));
        assert_eq!(label(cx, o.window, "task-gone-t"), gone);
        assert_eq!(label(cx, o.window, "task-state-t"), "Not known");
        assert_eq!(
            label(cx, o.window, "task-row-detail-0"),
            format!("Not known \u{b7} {gone}")
        );
        // Nothing left to ask about.
        let agents = agents(cx, &o);
        assert_eq!(cx.update(|cx| agents.read(cx).task_count()), 0);
    }

    type Act = fn(&mut TestAppContext, &Opened, &SessionId);
    type Done = fn(&mut TestAppContext, &Opened, &SessionId) -> bool;

    fn row_item(cx: &mut TestAppContext, o: &Opened, id: &SessionId, item: &'static str) {
        with(cx, o.window, |w, cx| {
            w.right_click(format!("session-{}", id.0), cx)
        });
        cx.run_until_parked();
        click(cx, o.window, item);
    }

    fn more_item(cx: &mut TestAppContext, o: &Opened, item: &'static str) {
        click(cx, o.window, "session-more");
        click(cx, o.window, item);
    }

    /// `act` on a session with and without a turn and a task: it asks once,
    /// with `text` and the task's name, or not at all when `text` is `None`;
    /// Cancel changes nothing.
    fn asks(
        cx: &mut TestAppContext,
        (turn, task): (bool, bool),
        text: Option<&str>,
        act: Act,
        done: Done,
    ) {
        let (o, id) = at_work(cx, turn, task);
        act(cx, &o, &id);
        if let Some(text) = text {
            assert!(present(cx, o.window, "dialog-confirm"), "{turn} {task}");
            assert_eq!(present(cx, o.window, "dialog-text"), !text.is_empty());
            if !text.is_empty() {
                assert_eq!(label(cx, o.window, "dialog-text"), text);
            }
            assert_eq!(present(cx, o.window, "dialog-tasks"), task);
            if task {
                assert_eq!(
                    label(cx, o.window, "dialog-tasks"),
                    "1 background task will stop: pnpm dev."
                );
            }
            click(cx, o.window, "dialog-cancel");
            assert!(!done(cx, &o, &id));
            assert_eq!(state(cx, &o, &id).is_live_turn(), turn);
            if task {
                assert_eq!(task_state(cx, &o, &id, "t"), TaskState::Running);
            }
            act(cx, &o, &id);
            click(cx, o.window, "dialog-confirm");
        }
        assert!(!present(cx, o.window, "dialog-confirm"), "asked once");
        wait_until(cx, "the action", |cx| done(cx, &o, &id));
        let agents = agents(cx, &o);
        wait_until(cx, "the task's end", |cx| {
            cx.update(|cx| agents.read(cx).task_count()) == 0
        });
    }

    /// The rows of `research.md` R10 that end one session (US3.2).
    #[gpui_kit::test]
    fn end_session_asks_when_a_task_runs(cx: &mut TestAppContext) {
        let act: Act = |cx, o, id| row_item(cx, o, id, "menu-end");
        let done: Done = |cx, o, id| state(cx, o, id) == SessionState::Done;
        asks(cx, (false, false), None, act, done);
        asks(cx, (true, false), None, act, done);
        asks(cx, (false, true), Some(""), act, done);
        asks(cx, (true, true), Some("It is still working."), act, done);
    }

    #[gpui_kit::test]
    fn mark_as_done_asks_about_the_turn_and_the_tasks_at_once(cx: &mut TestAppContext) {
        let act: Act = |cx, o, _| click(cx, o.window, "session-mark-done");
        let done: Done = |cx, o, id| {
            let agents = agents(cx, o);
            cx.update(|cx| agents.read(cx).session(id).unwrap().info.done)
        };
        let works = "go is still working. Marking it done ends the session.";
        asks(cx, (false, false), None, act, done);
        asks(cx, (true, false), Some(works), act, done);
        let ends = "Marking it done ends the session.";
        asks(cx, (false, true), Some(ends), act, done);
        asks(cx, (true, true), Some(works), act, done);
    }

    #[gpui_kit::test]
    fn close_and_archive_ask_when_a_task_runs(cx: &mut TestAppContext) {
        let done: Done = |cx, o, id| {
            let agents = agents(cx, o);
            cx.update(|cx| agents.read(cx).session(id).unwrap().info.closed)
        };
        let acts: [Act; 2] = [
            |cx, o, id| row_item(cx, o, id, "menu-close"),
            |cx, o, _| more_item(cx, o, "session-menu-archive"),
        ];
        for act in acts {
            asks(cx, (false, false), None, act, done);
            asks(cx, (false, true), Some(""), act, done);
        }
        // During a turn the session is not closed, so nothing is asked.
        let (o, id) = at_work(cx, true, true);
        more_item(cx, &o, "session-menu-archive");
        assert!(!present(cx, o.window, "dialog-confirm"));
        assert!(!done(cx, &o, &id));
        assert_eq!(task_state(cx, &o, &id, "t"), TaskState::Running);
    }

    #[gpui_kit::test]
    fn clear_names_the_tasks_in_its_own_question(cx: &mut TestAppContext) {
        let act: Act = |cx, o, _| more_item(cx, o, "session-menu-clear");
        let done: Done = |cx, o, id| entries(cx, o, id).is_empty();
        let text = "Fake starts again with an empty context. Files, the branch and the worktree \
                    are kept.";
        asks(cx, (false, false), Some(text), act, done);
        asks(cx, (false, true), Some(text), act, done);
    }

    // Turns the agent starts by itself (US5).

    type Sent = Rc<RefCell<Vec<crate::general_view::Notice>>>;

    /// "go" leaves "secret-job" running and ends; once "job" is released the
    /// task ends, and the agent goes on by itself with `steps`. The window
    /// is not the active one, and what is notified is kept.
    fn goes_on(
        cx: &mut TestAppContext,
        steps: impl FnOnce(&Path) -> Option<Vec<Step>>,
    ) -> (Opened, SessionId, Script, Sent) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let steps = steps(&o.proj());
        let mut after = vec![
            Step::WaitFor("job".into()),
            Step::task_exit("t", Some(0)),
            Step::background(&[]),
        ];
        after.extend(steps.map(Step::SelfTurn));
        let mut script = Script::new()
            .on_prompt(
                "go",
                vec![
                    Step::in_background("t", "secret-job"),
                    Step::background(&["t"]),
                    Step::say("a1", &["It runs."]),
                    Step::suggest(&["And now?"]),
                ],
            )
            .on_prompt("*", vec![Step::say("a9", &["Sure."])])
            .after_prompt(after);
        script.v2 = true;
        fake_agent(cx, &o, script.clone());
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "go");
        wait_until(cx, "the suggestion", |cx| {
            present(cx, o.window, "composer-suggestion")
        });
        let sent = Sent::default();
        let log = sent.clone();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.general.notifier = Rc::new(move |n| log.borrow_mut().push(n));
            })
        });
        gpui_kit::VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
        script.release("job");
        (o, id, script, sent)
    }

    fn line(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
        wait_until(cx, "the line", |cx| {
            entries(cx, o, id)
                .iter()
                .any(|e| matches!(e, Entry::SelfStarted { .. }))
        });
        index_of(cx, o, id, |e| matches!(e, Entry::SelfStarted { .. }))
    }

    /// US5.1, US5.2 and US5.4: the line, a running session whose messages
    /// wait and that suggests nothing, and one notification at its end.
    #[gpui_kit::test]
    fn a_turn_the_agent_starts_is_a_turn_like_any_other(cx: &mut TestAppContext) {
        let (o, id, script, sent) = goes_on(cx, |proj| {
            Some(vec![
                Step::say("a2", &["The job is done."]),
                Step::EditBehindBack {
                    tool_call: "e1".into(),
                    path: proj.join("b.txt"),
                    text: "new\n".into(),
                },
                Step::suggest(&["Not now"]),
                Step::WaitFor("end".into()),
            ])
        });
        let ix = line(cx, &o, &id);
        assert_eq!(
            label(cx, o.window, &format!("self-started-{ix}")),
            "Went on by itself"
        );
        wait_until(cx, "the reply", |cx| entries(cx, &o, &id).len() > ix + 2);
        assert_eq!(state(cx, &o, &id), SessionState::Running);
        assert!(present(cx, o.window, "chat-status"));
        assert!(!present(cx, o.window, "composer-suggestion"));
        assert!(sent.borrow().is_empty());
        send(cx, &o, &id, "next");
        assert!(present(cx, o.window, "queue-title"));
        script.release("end");
        wait_until(cx, "the queued message", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "Sure."))
        });
        wait_idle(cx, &o, &id);
        let of_turn = entries(cx, &o, &id)[ix..]
            .iter()
            .position(|e| matches!(e, Entry::TurnEnd { .. }))
            .unwrap();
        assert!(matches!(
            entries(cx, &o, &id)[ix + of_turn],
            Entry::TurnEnd { ref record, .. } if record.steps == 1
        ));
        let agents = agents(cx, &o);
        let pending = cx.update(|cx| agents.read(cx).session(&id).unwrap().review.pending(2));
        assert_eq!(pending, 1, "the file it changed is to be reviewed");
        // Its own turn and the one of "next".
        wait_until(cx, "the notifications", |_| sent.borrow().len() == 2);
        for notice in sent.borrow().iter() {
            assert_eq!(notice.title, "Fake finished a turn");
            assert!(!format!("{notice:?}").contains("secret-job"));
        }
    }

    /// US5.2: a request is asked, and notified, as in any turn.
    #[gpui_kit::test]
    fn a_turn_the_agent_starts_asks_for_permission(cx: &mut TestAppContext) {
        let steps = vec![Step::ask_command("p", "rm -r dist")];
        let (o, id, _, sent) = goes_on(cx, |_| Some(steps));
        wait_until(cx, "the request", |cx| {
            state(cx, &o, &id) == SessionState::NeedsApproval
        });
        let ix = index_of(cx, &o, &id, |e| matches!(e, Entry::Permission(_)));
        assert!(present(cx, o.window, &format!("permission-{ix}")));
        assert_eq!(sent.borrow()[0].title, "Fake needs your approval");
        assert!(!format!("{:?}", sent.borrow()).contains("secret-job"));
    }

    /// US5.3: Stop ends that work and nothing else.
    #[gpui_kit::test]
    fn stop_ends_a_turn_the_agent_started(cx: &mut TestAppContext) {
        let steps = vec![Step::say("a2", &["Looking."]), Step::WaitCancel];
        let (o, id, script, _) = goes_on(cx, |_| Some(steps));
        line(cx, &o, &id);
        click(cx, o.window, "composer-send");
        wait_idle(cx, &o, &id);
        let cancels = |c: &&String| c.starts_with("session/cancel");
        assert_eq!(script.calls().iter().filter(cancels).count(), 1);
        assert!(entries(cx, &o, &id).contains(&Entry::Notice(coris_agent::Notice::Stopped)));
        send(cx, &o, &id, "next");
        wait_until(cx, "the session to go on", |cx| {
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "Sure."))
        });
    }

    /// US5.5: a task that ends, with nothing done after it, tells no one.
    #[gpui_kit::test]
    fn a_task_that_ends_alone_does_not_notify(cx: &mut TestAppContext) {
        let (o, id, _, sent) = goes_on(cx, |_| None);
        wait_until(cx, "the task's end", |cx| {
            task_state(cx, &o, &id, "t") == TaskState::Finished
        });
        cx.run_until_parked();
        assert_eq!(state(cx, &o, &id), SessionState::Idle);
        assert!(sent.borrow().is_empty());
        assert!(
            !entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::SelfStarted { .. }))
        );
    }
}
