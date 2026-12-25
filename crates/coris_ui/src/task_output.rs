//! The output of a background task in a read-only center tab (`073` US4;
//! `BackgroundTasks.dc.html` @ `b882446`, card 3).

use coris_agent::{OutputPlace, SessionId, TaskId};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClickEvent, ClipboardItem, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};

use crate::agent_sessions::AgentSessions;
use crate::background_tasks::Shown;
use crate::icons::Codicon;
use crate::subagents::icon_button;
use crate::terminal_view::{PaneEvent, TerminalPane};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

/// An open output tab, for as long as the window runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputId(pub u64);

/// The open output tabs, in the order they were opened.
#[derive(Default)]
pub(crate) struct TaskOutputs {
    tabs: Vec<(OutputId, Entity<TaskOutputView>)>,
    next: u64,
}

impl TaskOutputs {
    pub fn set_font_size(&self, px: f32, cx: &mut App) {
        for (_, view) in &self.tabs {
            let pane = view.read(cx).pane.clone();
            pane.update(cx, |pane, cx| pane.set_font_size(px, cx));
        }
    }

    pub fn recolor(&self, cx: &mut App) {
        for (_, view) in &self.tabs {
            let pane = view.read(cx).pane.clone();
            pane.update(cx, |pane, cx| pane.recolor(cx));
        }
    }
}

pub struct OutputTabInfo {
    pub id: OutputId,
    /// The command, on one line.
    pub title: String,
}

/// One task's output: its state and buttons, and the text as a terminal
/// shows it.
pub(crate) struct TaskOutputView {
    agents: Entity<AgentSessions>,
    session: SessionId,
    task: TaskId,
    pane: Entity<TerminalPane>,
    /// How far the pane has the output.
    read: Option<OutputPlace>,
}

impl TaskOutputView {
    fn new(
        agents: Entity<AgentSessions>,
        (session, task): (SessionId, TaskId),
        pane: Entity<TerminalPane>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&agents, |this, _, cx| this.follow(cx)).detach();
        // Scrolled, the way back to the end comes or goes.
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            agents,
            session,
            task,
            pane,
            read: None,
        };
        this.follow(cx);
        this
    }

    pub fn pane(&self) -> &Entity<TerminalPane> {
        &self.pane
    }

    /// Shows what the task wrote since the last time.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let agents = self.agents.clone();
        let read = self.read;
        self.pane.update(cx, |pane, cx| {
            let (anew, bytes, end) = {
                let task = agents
                    .read(cx)
                    .session(&self.session)
                    .and_then(|s| s.tasks.get(&self.task));
                let Some(output) = task.map(|t| &t.output) else {
                    return;
                };
                let (anew, bytes) = output.since(read);
                (anew, bytes.to_vec(), output.end())
            };
            pane.show(anew, &bytes, cx);
            self.read = Some(end);
        });
    }

    fn copy_all(&self, cx: &mut Context<Self>) {
        let text = self.pane.read(cx).terminal.all_text();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn shown(&self, cx: &App) -> Option<Shown> {
        let agents = self.agents.read(cx);
        let session = agents.session(&self.session)?;
        Some(Shown::of(agents, session, session.tasks.get(&self.task)?))
    }

    fn header(&self, task: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let heading = SharedString::from(task.heading());
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(task.icon())
            .child(
                div()
                    .id("task-output-state")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::text(theme::TEXT_TAB))
                    .text_color(color(theme::MUTED))
                    .aria_label(heading.clone())
                    .child(heading)
                    .test_support(),
            )
            .when(task.shared, |header| {
                header
                    .child(
                        icon_button(
                            "task-output-find".into(),
                            Codicon::Search,
                            theme::TASK_ICON,
                            "Find",
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.pane.update(cx, |pane, cx| pane.open_find(window, cx));
                        }))
                        .test_support(),
                    )
                    .child(
                        icon_button(
                            "task-output-copy".into(),
                            Codicon::Copy,
                            theme::TASK_ICON,
                            "Copy all",
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_all(cx)))
                        .test_support(),
                    )
            })
            .when(task.stoppable(), |header| {
                header.child(
                    div()
                        .id("task-output-stop")
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .h(size(theme::OUTPUT_STOP_HEIGHT))
                        .px(size(theme::SPACE_12))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::ELEVATED))
                        .hover(|s| s.bg(color(theme::BORDER_STRONG)))
                        .text_size(theme::text(theme::TEXT_BASE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .cursor_pointer()
                        .child("Stop")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.agents.read(cx).stop_task(&this.session, &this.task);
                        }))
                        .test_support(),
                )
            })
    }

    /// The text, and the way back to its end when it is scrolled back.
    fn text(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let back = self.pane.read(cx).terminal.scrolled_back();
        div()
            .id("task-output-text")
            .relative()
            .flex_1()
            .min_h_0()
            .font_family(Fonts::mono(cx))
            .text_size(theme::code(theme::TEXT_BASE))
            .line_height(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
            .child(self.pane.clone())
            .when(back, |text| {
                text.child(
                    div()
                        .absolute()
                        .bottom(size(theme::SPACE_8))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .id("task-output-end")
                                .occlude()
                                .py(size(theme::SPACE_4))
                                .px(size(theme::SPACE_12))
                                .rounded(size(theme::RADIUS_BUTTON))
                                .border_1()
                                .border_color(color(theme::BORDER_STRONG))
                                .bg(color(theme::ELEVATED))
                                .shadow_lg()
                                .font_family(cx.global::<Fonts>().ui.clone())
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .cursor_pointer()
                                .child("Jump to the end")
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.pane.update(cx, |pane, cx| {
                                        pane.terminal.scroll_to_bottom();
                                        cx.notify();
                                    });
                                }))
                                .test_support(),
                        ),
                )
            })
            .test_support()
    }
}

impl Render for TaskOutputView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its tab closes when the task is gone.
        let Some(task) = self.shown(cx) else {
            return div();
        };
        let cut = task.cut || self.pane.read(cx).terminal.history_is_full();
        let muted = |id: &'static str, text: String| {
            div()
                .id(id)
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(text.clone())
                .child(text)
                .test_support()
        };
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .py(size(theme::SPACE_8))
            .px(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN));
        let body = if task.shared {
            body.when(cut, |body| {
                body.child(muted(
                    "task-output-cut",
                    "Earlier output is not kept".into(),
                ))
            })
            .child(self.text(cx))
        } else {
            let command = SharedString::from(task.name.clone());
            body.child(muted(
                "task-output-none",
                format!("{} does not share this task\u{2019}s output", task.agent),
            ))
            .child(
                div()
                    .id("task-output-command")
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .aria_label(command.clone())
                    .child(command)
                    .test_support(),
            )
            .children(task.time().map(|time| muted("task-output-time", time)))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_10))
            .p(size(theme::SPACE_14))
            .child(self.header(&task, cx))
            .child(body)
    }
}

impl Shell {
    pub(crate) fn task_output(&self, id: OutputId) -> Option<&Entity<TaskOutputView>> {
        let tab = self.task_outputs.tabs.iter().find(|(o, _)| *o == id);
        tab.map(|(_, view)| view)
    }

    pub(crate) fn output_tabs(&self, cx: &App) -> Vec<OutputTabInfo> {
        let agents = self.agents.read(cx);
        let tabs = self.task_outputs.tabs.iter();
        tabs.map(|(id, view)| {
            let view = view.read(cx);
            let task = agents
                .session(&view.session)
                .and_then(|s| s.tasks.get(&view.task));
            OutputTabInfo {
                id: *id,
                title: task
                    .map(|t| coris_agent::one_line(t.name.trim()))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "Background task".into()),
            }
        })
        .collect()
    }

    /// "Open output": the task's tab, opened or selected (US4.1).
    pub(crate) fn open_task_output(
        &mut self,
        session: &SessionId,
        task: &TaskId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_composer_menu(session, cx);
        let open = self.task_outputs.tabs.iter().find(|(_, view)| {
            let view = view.read(cx);
            view.session == *session && view.task == *task
        });
        let (id, view) = match open {
            Some(open) => open.clone(),
            None => {
                let agents = self.agents.read(cx);
                let Some(s) = agents
                    .session(session)
                    .filter(|s| s.tasks.get(task).is_some())
                else {
                    return;
                };
                let folder = s.info.workdir.dir().to_path_buf();
                let pane = TerminalPane::output(folder, window, cx);
                let font_size = f32::from(self.settings.resolve(None).terminal.font_size.px());
                pane.update(cx, |pane, cx| pane.set_font_size(font_size, cx));
                cx.subscribe_in(&pane, window, |this, _, event, window, cx| match event {
                    PaneEvent::Open(target) => this.open_link(target, window, cx),
                    PaneEvent::Split => {}
                })
                .detach();
                let of = (session.clone(), task.clone());
                let agents = self.agents.clone();
                let view = cx.new(|cx| TaskOutputView::new(agents, of, pane, cx));
                self.task_outputs.next += 1;
                let id = OutputId(self.task_outputs.next);
                self.task_outputs.tabs.push((id, view.clone()));
                (id, view)
            }
        };
        self.select_center(CenterTab::TaskOutput(id), cx);
        let pane = view.read(cx).pane.clone();
        TerminalPane::focus_pane(&pane, window, cx);
    }

    pub(crate) fn close_task_output(&mut self, id: OutputId, cx: &mut Context<Self>) {
        self.task_outputs.tabs.retain(|(o, _)| *o != id);
        self.outputs_closed(cx);
    }

    /// A tab goes with its session, or with its task.
    pub(crate) fn task_outputs_follow(&mut self, cx: &mut Context<Self>) {
        let agents = self.agents.read(cx);
        let before = self.task_outputs.tabs.len();
        self.task_outputs.tabs.retain(|(_, view)| {
            let view = view.read(cx);
            agents
                .session(&view.session)
                .is_some_and(|s| !s.info.closed && s.tasks.get(&view.task).is_some())
        });
        if self.task_outputs.tabs.len() != before {
            self.outputs_closed(cx);
        }
    }

    fn outputs_closed(&mut self, cx: &mut Context<Self>) {
        if self.live_tab(self.center, cx) != self.center {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use coris_agent::{StoppedBy, TaskChange, TaskState, now_millis};
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::agent_sessions::window_tests::{agents, forget_sessions};
    use crate::background_tasks::tests::{at_work, ended, output, task, told, with_calls};
    use crate::edit_commands::tests::{act, press, type_in};
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present};
    use crate::terminal_commands::tests::{follow, in_front, place};
    use crate::terminals::tests::{screen_text, wait_until};

    /// A session with the task `t`, which wrote `text`, if it shares it, and
    /// its output opened from the card.
    fn opened(cx: &mut TestAppContext, text: Option<&str>) -> (Opened, SessionId) {
        let (o, id) = with_calls(cx, &["t"]);
        told(cx, &o, &id, TaskChange::Started(task("t", 5)));
        if let Some(text) = text {
            told(cx, &o, &id, output("t", text));
        }
        click(cx, o.window, "task-open-t");
        (o, id)
    }

    fn view(cx: &mut TestAppContext, o: &Opened) -> Entity<TaskOutputView> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let CenterTab::TaskOutput(id) = shell.center else {
                panic!("{:?} is in front", shell.center);
            };
            shell.task_output(id).unwrap().clone()
        })
    }

    fn pane(cx: &mut TestAppContext, o: &Opened) -> Entity<TerminalPane> {
        let view = view(cx, o);
        cx.update(|cx| view.read(cx).pane.clone())
    }

    fn all(cx: &mut TestAppContext, p: &Entity<TerminalPane>) -> String {
        cx.update(|cx| p.read(cx).terminal.all_text())
    }

    fn titles(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let tabs = o.shell.read(cx).output_tabs(cx);
            tabs.into_iter().map(|t| t.title).collect()
        })
    }

    fn copied(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
    }

    /// The agent wrote `text` after what it wrote before.
    fn more(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
        let TaskChange::Output {
            id: task, bytes, ..
        } = output("t", text)
        else {
            unreachable!()
        };
        let change = TaskChange::Output {
            id: task,
            bytes,
            replace: false,
        };
        told(cx, o, id, change);
    }

    fn lines(from: usize, to: usize) -> String {
        (from..to).map(|n| format!("line {n}\n")).collect()
    }

    /// US4.1: the tab, its header, and the same tab again.
    #[gpui_kit::test]
    fn the_output_opens_once_from_the_card_and_the_list(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, Some("ready\n"));
        let first = cx.update(|cx| o.shell.read(cx).center);
        assert_eq!(titles(cx, &o), ["run t"]);
        assert_eq!(
            label(cx, o.window, "task-output-state"),
            "Running \u{b7} 5s \u{b7} started by Fake"
        );
        for button in ["find", "copy", "stop"] {
            assert!(present(cx, o.window, &format!("task-output-{button}")));
        }
        assert!(!present(cx, o.window, "task-output-cut"));
        assert!(!present(cx, o.window, "task-output-none"));
        let p = pane(cx, &o);
        assert!(act(cx, &o, |_, w, cx| p.read(cx).focus.is_focused(w)));

        act(cx, &o, |s, _, cx| s.select_center(CenterTab::Chat, cx));
        click(cx, o.window, "composer-tasks");
        click(cx, o.window, "task-row-open-0");
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), first);
        assert_eq!(titles(cx, &o).len(), 1);
        assert!(!present(cx, o.window, "task-list"), "the list closed");

        // Its end shows, and Stop goes; the text stays.
        let started = cx.update(|cx| {
            let agents = o.shell.read(cx).agents.read(cx);
            agents
                .session(&id)
                .unwrap()
                .tasks
                .of_call("t")
                .unwrap()
                .started_at
        });
        let end = ended(
            "t",
            TaskState::Failed,
            Some("exit code 1"),
            started + 63_000,
        );
        told(cx, &o, &id, end);
        let state = label(cx, o.window, "task-output-state");
        assert!(
            state.contains("Failed") && state.contains("1m 3s"),
            "{state}"
        );
        assert!(!present(cx, o.window, "task-output-stop"));
        assert_eq!(all(cx, &p), "ready");
    }

    /// US4.1: Find and Copy all.
    #[gpui_kit::test]
    fn the_buttons_of_the_header_work(cx: &mut TestAppContext) {
        let (o, _) = opened(cx, Some("\u{1b}[31mone\u{1b}[0m two\none\n"));
        click(cx, o.window, "task-output-copy");
        assert_eq!(copied(cx).as_deref(), Some("one two\none"));
        click(cx, o.window, "task-output-find");
        assert!(present(cx, o.window, "terminal-find"));
        type_in(cx, &o, "one");
        wait_until(cx, "the matches", |cx| {
            label(cx, o.window, "terminal-find-count") == "2 of 2"
        });
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "terminal-find"));
        press(cx, &o, crate::terminal_find::FIND_KEY);
        assert!(present(cx, o.window, "terminal-find"), "the key too");
    }

    /// US4.1: Stop in the tab ends the task, over the protocol.
    #[gpui_kit::test]
    fn stop_in_the_tab_ends_the_task(cx: &mut TestAppContext) {
        let (o, _) = at_work(cx, false, true);
        click(cx, o.window, "task-open-t");
        assert_eq!(titles(cx, &o), ["pnpm dev"]);
        click(cx, o.window, "task-output-stop");
        wait_until(cx, "the end", |cx| {
            label(cx, o.window, "task-output-state").starts_with("Stopped \u{b7} ")
        });
        assert!(!present(cx, o.window, "task-output-stop"));
    }

    /// US4.2: at the end it follows, scrolled up it stays.
    #[gpui_kit::test]
    fn the_view_follows_only_at_the_end(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, Some(&lines(0, 200)));
        let p = pane(cx, &o);
        assert!(screen_text(cx, &p).contains("line 199"));
        assert!(!present(cx, o.window, "task-output-end"));
        more(cx, &o, &id, &lines(200, 210));
        assert!(screen_text(cx, &p).contains("line 209"));

        press(cx, &o, crate::terminal_view::SCROLL_KEYS[0]);
        assert!(present(cx, o.window, "task-output-end"));
        let before = screen_text(cx, &p);
        more(cx, &o, &id, &lines(210, 300));
        assert_eq!(screen_text(cx, &p), before);
        click(cx, o.window, "task-output-end");
        assert!(screen_text(cx, &p).contains("line 299"));
        assert!(!present(cx, o.window, "task-output-end"));
        assert_eq!(all(cx, &p), lines(0, 300).trim_end(), "each line once");
    }

    /// US4.3: a progress line reads as its last state, and links open as in a
    /// terminal, from the session's folder.
    #[gpui_kit::test]
    fn the_text_reads_as_in_a_terminal(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, Some(" 10%\r 50%"));
        write(&o.proj(), "src/a.rs", "one\ntwo\nthree\n");
        more(cx, &o, &id, "\r100%\nsrc/a.rs:2:1 https://x.dev/a\n");
        let p = pane(cx, &o);
        assert_eq!(all(cx, &p), "100%\nsrc/a.rs:2:1 https://x.dev/a");
        follow(cx, &o, &p, "https");
        assert_eq!(cx.opened_url().as_deref(), Some("https://x.dev/a"));
        follow(cx, &o, &p, "src/");
        assert_eq!(in_front(cx, &o), Some(("a.rs".into(), 1, 0)));
    }

    /// US4.4: output that the agent does not share.
    #[gpui_kit::test]
    fn output_that_is_not_shared_is_said_to_be(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, None);
        assert_eq!(
            label(cx, o.window, "task-output-none"),
            "Fake does not share this task\u{2019}s output"
        );
        assert_eq!(label(cx, o.window, "task-output-command"), "run t");
        assert_eq!(label(cx, o.window, "task-output-time"), "5s");
        for gone in ["find", "copy", "text"] {
            assert!(!present(cx, o.window, &format!("task-output-{gone}")));
        }
        // It comes after all.
        told(cx, &o, &id, output("t", "late\n"));
        assert!(!present(cx, o.window, "task-output-none"));
        let p = pane(cx, &o);
        assert_eq!(all(cx, &p), "late");
    }

    /// US4.5: more than is kept, in bytes or in lines, shows its end.
    #[gpui_kit::test]
    fn output_that_was_cut_says_so(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, Some(&lines(0, 9_000)));
        assert!(!present(cx, o.window, "task-output-cut"));
        more(cx, &o, &id, &lines(9_000, 12_000));
        assert_eq!(
            label(cx, o.window, "task-output-cut"),
            "Earlier output is not kept"
        );
        let p = pane(cx, &o);
        assert!(screen_text(cx, &p).contains("line 11999"));

        // A new output is short again; then one line longer than a megabyte
        // of them.
        told(cx, &o, &id, output("t", "new\n"));
        assert_eq!(all(cx, &p), "new");
        assert!(!present(cx, o.window, "task-output-cut"));
        let wide = format!("{}\n", "x".repeat(999)).repeat(1_200);
        more(cx, &o, &id, &wide);
        more(cx, &o, &id, "the end\n");
        assert!(present(cx, o.window, "task-output-cut"));
        assert!(all(cx, &p).ends_with("the end"));
    }

    /// Typing, pasting and the menu change nothing (FR-010).
    #[gpui_kit::test]
    fn nothing_is_typed_into_the_output(cx: &mut TestAppContext) {
        let (o, _) = opened(cx, Some("ready\n"));
        let p = pane(cx, &o);
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
        type_in(cx, &o, "typed");
        for key in [
            "enter",
            "backspace",
            "ctrl-c",
            "cmd-v",
            "ctrl-shift-v",
            "cmd-k",
        ] {
            press(cx, &o, key);
        }
        assert_eq!(all(cx, &p), "ready");
        assert_eq!(copied(cx).as_deref(), Some("pasted"));

        let at = place(cx, &p, "ready");
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        mouse.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        wait_until(cx, "the menu", |cx| present(cx, o.window, "terminal-menu"));
        assert!(present(cx, o.window, "terminal-menu-copy"));
        for gone in ["paste", "clear", "split"] {
            assert!(!present(cx, o.window, &format!("terminal-menu-{gone}")));
        }
    }

    /// The tab closes with its session or by itself, and is not restored; the
    /// output of a restored session opens again.
    #[gpui_kit::test]
    fn the_tab_goes_with_its_session_and_opens_after_a_restart(cx: &mut TestAppContext) {
        let (o, id) = opened(cx, Some(&lines(0, 300)));
        let CenterTab::TaskOutput(tab) = cx.update(|cx| o.shell.read(cx).center) else {
            panic!("no output in front");
        };
        act(cx, &o, |s, _, cx| s.close_task_output(tab, cx));
        assert!(titles(cx, &o).is_empty());
        assert!(present(cx, o.window, "task-card-t"), "back in the chat");

        click(cx, o.window, "task-open-t");
        assert_eq!(titles(cx, &o).len(), 1);
        forget_sessions(cx, &o);
        act(cx, &o, |s, _, cx| s.agents.update(cx, |_, cx| cx.notify()));
        assert!(titles(cx, &o).is_empty(), "gone with the session");

        act(cx, &o, |s, w, cx| s.restore_sessions(w, cx));
        assert!(titles(cx, &o).is_empty(), "not restored");
        let agents = agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.select(&id, cx)));
        act(cx, &o, |s, _, cx| s.select_center(CenterTab::Chat, cx));
        click(cx, o.window, "task-open-t");
        let state = label(cx, o.window, "task-output-state");
        assert!(state.starts_with("Stopped when Coris closed"), "{state}");
        assert!(present(cx, o.window, "task-output-cut"));
        let p = pane(cx, &o);
        assert!(all(cx, &p).ends_with("line 299"));

        cx.update(|cx| agents.update(cx, |a, cx| a.delete(&id, cx)));
        cx.run_until_parked();
        assert!(titles(cx, &o).is_empty());
        let front = cx.update(|cx| o.shell.read(cx).center);
        assert!(!matches!(front, CenterTab::TaskOutput(_)));
    }

    /// An open output takes the colours of a new theme, as a terminal does.
    #[gpui_kit::test]
    fn an_open_output_follows_the_theme(cx: &mut TestAppContext) {
        let (o, _) = opened(cx, Some("ready\n"));
        let p = pane(cx, &o);
        act(cx, &o, |s, w, cx| s.open_theme_picker(w, cx));
        type_in(cx, &o, "nord");
        let drawn = cx.update(|cx| p.read(cx).terminal.screen().rows[0][0].bg);
        assert_eq!(drawn, coris_terminal::Rgb::new(0x2e, 0x34, 0x40));
    }

    /// Two tasks have two tabs; a stopped one keeps its text.
    #[gpui_kit::test]
    fn each_task_has_its_own_tab(cx: &mut TestAppContext) {
        let (o, id) = with_calls(cx, &["t", "u"]);
        for call in ["t", "u"] {
            told(cx, &o, &id, TaskChange::Started(task(call, 5)));
            told(cx, &o, &id, output(call, &format!("from {call}\n")));
        }
        click(cx, o.window, "task-open-t");
        let t = pane(cx, &o);
        act(cx, &o, |s, _, cx| s.select_center(CenterTab::Chat, cx));
        click(cx, o.window, "task-open-u");
        let u = pane(cx, &o);
        assert_eq!(titles(cx, &o), ["run t", "run u"]);
        assert_eq!(
            (all(cx, &t), all(cx, &u)),
            ("from t".into(), "from u".into())
        );
        let stopped = TaskState::Stopped(StoppedBy::User);
        told(cx, &o, &id, ended("u", stopped, None, now_millis()));
        assert_eq!(all(cx, &u), "from u");
        assert!(label(cx, o.window, "task-output-state").starts_with("Stopped"));
    }
}
