//! The split view (`011-split-view`): the Chat tab shows two panes side by
//! side, each bound to one agent session.
//!
//! The focused pane's session is the selected session of
//! [`AgentSessions`](crate::agent_sessions::AgentSessions); [`Split`] holds
//! the other pane's (research R1).

use coris_agent::{RunMode, SessionId, SessionInfo, SessionState};
use coris_workspace::{Layout, SplitLayout};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, KeyBinding,
    MouseButton, NoAction, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, actions, div,
};

use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot};
use crate::{CenterTab, Shell, chat, editing, sessions};

actions!(split, [SplitRight]);

/// ⌘\ / Ctrl \, as in VS Code.
pub const SPLIT_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-\\"
} else {
    "ctrl-\\"
};

/// A focused terminal keeps the key: on Linux for its program (SIGQUIT,
/// `020` R13).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(SPLIT_KEY, SplitRight, Some(editing::CONTEXT)),
        KeyBinding::new(SPLIT_KEY, NoAction, Some(crate::terminal_view::CONTEXT)),
    ]);
}

/// A session dragged from the Chat or Terminal tab or the sidebar, to drop
/// on an edge of the center column (US2.1, research R8).
#[derive(Debug, Clone)]
pub struct DraggedSession {
    pub id: SessionId,
    pub title: SharedString,
}

impl DraggedSession {
    pub fn of(agents: &crate::agent_sessions::AgentSessions, id: &SessionId) -> Option<Self> {
        let session = agents.session(id)?;
        Some(Self {
            id: id.clone(),
            title: session.info.title.clone().into(),
        })
    }
}

impl Render for DraggedSession {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(size(theme::SPACE_10))
            .py(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_CHIP))
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::PRIMARY))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .text_size(theme::text(theme::TEXT_SM))
            .child(self.title.clone())
    }
}

/// An edge of the center column, under the tab bar, that takes a dragged
/// session: it lights up while one is over it.
pub(crate) fn drop_zone(right: bool, cx: &mut Context<Shell>) -> impl IntoElement {
    let side = if right { "right" } else { "left" };
    let mut tint = color(theme::PRIMARY);
    tint.a = theme::DROP_ZONE_ALPHA;
    div()
        .id(gpui_kit::ElementId::Name(
            format!("split-drop-{side}").into(),
        ))
        .absolute()
        .top(theme::height(theme::TAB_BAR_HEIGHT))
        .bottom_0()
        .w(gpui_kit::relative(theme::DROP_ZONE_SHARE))
        .map(|zone| if right { zone.right_0() } else { zone.left_0() })
        .drag_over::<DraggedSession>(move |style, _, _, _| style.bg(tint))
        .on_drop(cx.listener(move |this, drag: &DraggedSession, window, cx| {
            this.drop_session(&drag.id, right, window, cx);
        }))
        .test_support()
}

/// The split of the center column, while open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The session of the pane without focus.
    pub other: Option<SessionId>,
    pub right_focused: bool,
    /// The right sidebar is shown ("Show sidebar").
    pub sidebar: bool,
    /// The focused pane's session when the layout was last saved.
    pub saved_focus: Option<SessionId>,
}

impl Shell {
    /// The session a new right pane shows: the first not ended session after
    /// `after` in the sidebar's order, wrapping around (research R4).
    fn next_running(&self, after: Option<&SessionId>, cx: &App) -> Option<SessionId> {
        let agents = self.agents.read(cx);
        let open = agents.sessions().iter().filter(|s| !s.info.closed);
        let order: Vec<&SessionInfo> = sessions::groups(&sessions::roots(self), open, |s| &s.info)
            .into_iter()
            .flat_map(|(_, group)| group)
            .map(|s| &s.info)
            .collect();
        let start = after
            .and_then(|id| order.iter().position(|s| s.id == *id))
            .map_or(0, |i| i + 1);
        (0..order.len())
            .map(|k| order[(start + k) % order.len()])
            .find(|s| Some(&s.id) != after && !s.state.is_ended())
            .map(|s| s.id.clone())
    }

    /// Split right: the next running session on the right, focus on the left.
    pub(crate) fn split_right(&mut self, cx: &mut Context<Self>) {
        if self.split.is_none() {
            let selected = self.agents.read(cx).selected_id().cloned();
            let other = self
                .next_running(selected.as_ref(), cx)
                .or(selected.clone());
            self.split = Some(Split {
                other,
                right_focused: false,
                sidebar: false,
                saved_focus: selected,
            });
            self.save_layout(cx);
        }
        self.select_center(CenterTab::Chat, cx);
    }

    /// A session dropped on an edge: the split opens, or that side's pane
    /// changes, and the pane takes the focus (US2.1, research R8).
    pub(crate) fn drop_session(
        &mut self,
        id: &SessionId,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.agents.read(cx).selected_id().cloned();
        match &mut self.split {
            None => {
                // The other side keeps the selected session, else the next.
                let other = selected
                    .filter(|s| s != id)
                    .or_else(|| self.next_running(Some(id), cx))
                    .or(Some(id.clone()));
                self.split = Some(Split {
                    other,
                    right_focused: right,
                    sidebar: false,
                    saved_focus: Some(id.clone()),
                });
                self.agents
                    .update(cx, |a, cx| a.set_selected(Some(id.clone()), cx));
                self.save_layout(cx);
            }
            Some(split) if split.right_focused == right => {
                self.agents
                    .update(cx, |a, cx| a.set_selected(Some(id.clone()), cx));
            }
            Some(split) => {
                split.other = Some(id.clone());
                self.focus_pane(right, window, cx);
            }
        }
        self.select_center(CenterTab::Chat, cx);
    }

    /// Close session or Delete session. In the split, the focused pane stays
    /// on that session: a closed one keeps its conversation, a deleted one
    /// reads "This session was removed." (Edge Cases).
    pub(crate) fn remove_session(&mut self, id: &SessionId, delete: bool, cx: &mut Context<Self>) {
        self.stop_session_runs(id, cx);
        let keep = self.split.is_some() && self.agents.read(cx).selected_id() == Some(id);
        self.agents.update(cx, |a, cx| {
            if delete {
                a.delete(id, cx);
            } else {
                a.close(id, cx);
            }
            if keep {
                a.set_selected(Some(id.clone()), cx);
            }
        });
    }

    /// Close split: one pane with the focused session; no session stops. A
    /// focused session gone from the sidebar gives way to the other pane's,
    /// else to the newest.
    pub(crate) fn close_split(&mut self, cx: &mut Context<Self>) {
        let open = |id: &Option<SessionId>, cx: &App| {
            id.as_ref()
                .and_then(|id| self.agents.read(cx).session(id))
                .is_some_and(|s| !s.info.closed)
        };
        let focused = self.agents.read(cx).selected_id().cloned();
        if !open(&focused, cx) {
            let other = self.split.as_ref().and_then(|s| s.other.clone());
            let next = if open(&other, cx) {
                other
            } else {
                self.agents.read(cx).last_open()
            };
            self.agents.update(cx, |a, cx| a.set_selected(next, cx));
        }
        self.split = None;
        self.save_layout(cx);
        cx.notify();
    }

    pub(crate) fn show_split_sidebar(&mut self, cx: &mut Context<Self>) {
        if let Some(split) = &mut self.split {
            split.sidebar = true;
            self.save_layout(cx);
            cx.notify();
        }
    }

    /// Gives the focus to a pane: its session becomes the selected one, and
    /// the selected one moves to `Split::other`.
    /// The keys follow: to the pane's terminal, else to its composer (US3.3).
    pub(crate) fn focus_pane(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = &mut self.split else {
            return;
        };
        if split.right_focused == right {
            return;
        }
        let other = split.other.take();
        split.other = self.agents.read(cx).selected_id().cloned();
        split.right_focused = right;
        split.saved_focus = other.clone();
        self.agents
            .update(cx, |agents, cx| agents.set_selected(other.clone(), cx));
        self.save_layout(cx);
        let terminal = self
            .terminals
            .tabs
            .iter()
            .find(|t| !t.bound && t.session.is_some() && t.session == other)
            .map(|t| t.pane.clone());
        let composer = other
            .as_ref()
            .and_then(|id| self.agents.read(cx).session(id))
            .map(|s| s.composer.clone());
        if let Some(pane) = terminal {
            crate::terminal_view::TerminalPane::focus_pane(&pane, window, cx);
        } else if let Some(composer) = composer {
            composer.update(cx, |c, cx| c.focus(window, cx));
        }
        cx.notify();
    }

    /// Saves the layout when the focused pane's session changed since the
    /// last save: chosen in the sidebar, started, closed or deleted.
    pub(crate) fn save_split_on_focus_change(&mut self, cx: &mut Context<Self>) {
        let focused = self.agents.read(cx).selected_id().cloned();
        let Some(split) = &mut self.split else {
            return;
        };
        if split.saved_focus != focused {
            split.saved_focus = focused;
            self.save_layout(cx);
        }
    }

    /// The branch a session works on: its worktree's, else the current
    /// branch of the repository its folder is in.
    fn session_branch(&self, info: &SessionInfo, cx: &App) -> Option<String> {
        if let Some(branch) = info.workdir.branch() {
            return Some(branch.to_owned());
        }
        let git = self.git.read(cx);
        let repo = git.repos.iter().find(|r| r.folder == info.folder)?;
        Some(repo.status.as_ref()?.head.label().to_owned())
    }

    /// Each pane's branch, for the status bar, while split.
    pub(crate) fn pane_branches(&self, cx: &App) -> Option<[Option<String>; 2]> {
        let (left, right) = self.pane_sessions(cx)?;
        let branch = |id: Option<SessionId>| {
            let agents = self.agents.read(cx);
            let info = &agents.session(id.as_ref()?)?.info;
            self.session_branch(info, cx)
        };
        Some([branch(left), branch(right)])
    }

    /// The left and right panes' sessions, while split.
    pub(crate) fn pane_sessions(&self, cx: &App) -> Option<(Option<SessionId>, Option<SessionId>)> {
        let split = self.split.as_ref()?;
        let selected = self.agents.read(cx).selected_id().cloned();
        Some(if split.right_focused {
            (split.other.clone(), selected)
        } else {
            (selected, split.other.clone())
        })
    }

    /// The session is the selected one, or the other pane's while the Chat
    /// tab shows the panes.
    pub(crate) fn shows_session(&self, id: &SessionId, cx: &App) -> bool {
        self.agents.read(cx).selected_id() == Some(id)
            || (self.center == CenterTab::Chat
                && self
                    .split
                    .as_ref()
                    .is_some_and(|s| s.other.as_ref() == Some(id)))
    }

    pub(crate) fn save_split(&self, layout: &mut Layout, cx: &App) {
        layout.split = self.pane_sessions(cx).map(|(left, right)| {
            let split = self.split.as_ref().expect("pane_sessions is Some");
            SplitLayout {
                left: left.map(|id| id.0),
                right: right.map(|id| id.0),
                right_focused: split.right_focused,
                sidebar: split.sidebar,
            }
        });
    }

    /// Opens the saved split once the sessions are restored; a session no
    /// longer known leaves its pane without one.
    pub(crate) fn restore_split(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        let Some(saved) = &layout.split else {
            return;
        };
        let known = |id: &Option<String>| {
            id.as_ref()
                .map(|id| SessionId(id.clone()))
                .filter(|id| self.agents.read(cx).session(id).is_some())
        };
        let (left, right) = (known(&saved.left), known(&saved.right));
        let (focused, other) = if saved.right_focused {
            (right, left)
        } else {
            (left, right)
        };
        if focused.is_some() {
            let id = focused.clone();
            self.agents
                .update(cx, |agents, cx| agents.set_selected(id, cx));
        }
        self.split = Some(Split {
            other,
            right_focused: saved.right_focused,
            sidebar: saved.sidebar,
            saved_focus: focused,
        });
        cx.notify();
    }

    /// The two panes, for the Chat tab while split.
    pub(crate) fn split_body(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (left, right) = self.pane_sessions(cx)?;
        let right_focused = self.split.as_ref().is_some_and(|s| s.right_focused);
        // One terminal shows in one place: the focused pane.
        let same_terminal = left == right
            && left
                .as_ref()
                .and_then(|id| self.agents.read(cx).session(id))
                .is_some_and(|s| s.info.run_mode == RunMode::Terminal);
        let left_pane = self.pane(false, left, same_terminal && right_focused, cx);
        let right_pane = self.pane(true, right, same_terminal && !right_focused, cx);
        Some(
            div()
                .id("split")
                .flex_1()
                .min_h_0()
                .flex()
                .child(left_pane)
                .child(right_pane)
                .test_support()
                .into_any_element(),
        )
    }

    fn pane(
        &self,
        right: bool,
        id: Option<SessionId>,
        elsewhere: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let side = if right { "right" } else { "left" };
        let session = id.as_ref().and_then(|id| {
            let agents = self.agents.read(cx);
            agents.session(id).map(|s| s.info.clone())
        });
        let body = match (&id, &session) {
            (Some(_), None) => note(side, "This session was removed."),
            (_, Some(info)) if info.run_mode == RunMode::Terminal => {
                let tab = self
                    .terminals
                    .tabs
                    .iter()
                    .find(|t| !t.bound && t.session.as_ref() == Some(&info.id));
                match tab {
                    _ if elsewhere => note(side, "Shown in the other pane."),
                    Some(tab) => div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .py(size(theme::SPACE_14))
                        .px(size(theme::SPACE_18))
                        .bg(color(theme::BACKGROUND))
                        .font_family(Fonts::mono(cx))
                        .text_size(theme::code(theme::TEXT_BASE))
                        .line_height(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
                        .child(tab.pane.clone())
                        .into_any_element(),
                    None => note(side, "The session has ended."),
                }
            }
            _ => chat::chat(self.agents.clone(), id.as_ref(), chat::ChatKind::Pane, cx),
        };
        div()
            .id(gpui_kit::ElementId::Name(format!("pane-{side}").into()))
            .flex_1()
            .flex_basis(gpui_kit::px(0.))
            .min_w_0()
            .flex()
            .flex_col()
            .when(right, |pane| {
                pane.border_l_1().border_color(color(theme::BORDER))
            })
            .capture_any_mouse_down(cx.listener(
                move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                    if event.button == MouseButton::Left {
                        this.focus_pane(right, window, cx);
                    }
                },
            ))
            .child(header(
                side,
                session.as_ref(),
                session.as_ref().and_then(|s| self.session_branch(s, cx)),
                cx,
            ))
            .child(body)
            .test_support()
            .into_any_element()
    }
}

/// The pane's header: state dot, title, "<agent> · <folder>" and the branch.
fn header(
    side: &str,
    info: Option<&SessionInfo>,
    branch: Option<String>,
    cx: &App,
) -> impl IntoElement {
    let row = div()
        .id(gpui_kit::ElementId::Name(
            format!("pane-header-{side}").into(),
        ))
        .h(theme::height(theme::PANE_HEADER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_14))
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(theme::text(theme::TEXT_SM))
        .whitespace_nowrap();
    let Some(info) = info else {
        return row
            .text_color(color(theme::MUTED))
            .child("No session")
            .test_support();
    };
    let folder = info
        .folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let terminal = if info.run_mode == RunMode::Terminal {
        " \u{b7} terminal"
    } else {
        ""
    };
    row.child(dot(state_color(&info.state), theme::DOT_SIZE))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(info.title.clone()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(color(theme::MUTED))
                .child(format!("{} \u{b7} {folder}{terminal}", info.agent_name)),
        )
        .child(div().flex_1())
        .children(branch.map(|branch| {
            chip()
                .id(gpui_kit::ElementId::Name(
                    format!("pane-branch-{side}").into(),
                ))
                .flex_shrink_0()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_XS))
                .aria_label(branch.clone())
                .child(branch)
                .test_support()
        }))
        .test_support()
}

fn state_color(state: &SessionState) -> u32 {
    match state {
        SessionState::NeedsApproval => theme::WARNING,
        SessionState::Running | SessionState::Starting => theme::AGENT,
        SessionState::Done => theme::SUCCESS,
        SessionState::Failed { .. } => theme::DANGER,
        SessionState::Idle => theme::MUTED,
    }
}

fn note(side: &str, text: &'static str) -> AnyElement {
    div()
        .id(gpui_kit::ElementId::Name(
            format!("pane-note-{side}").into(),
        ))
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color(theme::MUTED))
        .child(text)
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use coris_agent::testing::{Script, Step};
    use coris_agent::{Entry, PermissionOptionKind};
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, WindowHandle, px};

    use super::*;
    use crate::agent_sessions::window_tests::{
        agents, asking, entries, focus_composer, open_with, repo, selected, send, start, state,
        wait_idle, wait_until,
    };
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};

    fn width(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, window, |w, _| w.find(id).bounds().size.width)
    }

    fn height(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, window, |w, _| w.find(id).bounds().size.height)
    }

    fn panes(cx: &mut TestAppContext, o: &Opened) -> (Option<SessionId>, Option<SessionId>) {
        cx.update(|cx| o.shell.read(cx).pane_sessions(cx).expect("split"))
    }

    /// Starts `n` idle sessions, in order.
    fn sessions(cx: &mut TestAppContext, o: &Opened, n: usize) -> Vec<SessionId> {
        (0..n)
            .map(|_| {
                let id = start(cx, o, "");
                wait_idle(cx, o, &id);
                id
            })
            .collect()
    }

    fn assert_equal_panes(cx: &mut TestAppContext, o: &Opened) {
        let (left, right) = (
            width(cx, o.window, "pane-left"),
            width(cx, o.window, "pane-right"),
        );
        assert!((left - right).abs() <= px(1.), "{left:?} vs {right:?}");
    }

    #[gpui_kit::test]
    fn split_right_shows_two_panes_and_close_split_brings_the_sidebar_back(
        cx: &mut TestAppContext,
    ) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 2);
        assert!(present(cx, o.window, "right-sidebar"));

        click(cx, o.window, "split-right");
        assert!(present(cx, o.window, "split"));
        assert!(!present(cx, o.window, "right-sidebar"));
        assert!(!present(cx, o.window, "split-right"));
        assert!(present(cx, o.window, "close-split"));
        assert!(present(cx, o.window, "show-sidebar"));
        assert!(present(cx, o.window, "status-panes"));
        assert!(!present(cx, o.window, "status-branch"));
        assert_equal_panes(cx, &o);
        for side in ["left", "right"] {
            assert_eq!(
                height(cx, o.window, &format!("pane-header-{side}")),
                theme::height(theme::PANE_HEADER_HEIGHT)
            );
        }
        // The newest is selected: it stays on the left, the other goes right.
        assert_eq!(panes(cx, &o), (Some(ids[1].clone()), Some(ids[0].clone())));
        // The panes fill the center column.
        let center = width(cx, o.window, "center");
        let both = width(cx, o.window, "pane-left") + width(cx, o.window, "pane-right");
        assert!((center - both).abs() <= px(1.), "{center:?} vs {both:?}");

        click(cx, o.window, "close-split");
        assert!(!present(cx, o.window, "split"));
        assert!(!present(cx, o.window, "status-panes"));
        assert!(present(cx, o.window, "right-sidebar"));
        assert!(present(cx, o.window, "split-right"));
        assert_eq!(selected(cx, &o), ids[1]);
        for id in &ids {
            assert_eq!(state(cx, &o, id), SessionState::Idle);
        }
    }

    #[gpui_kit::test]
    fn the_key_splits_and_one_session_shows_in_both_panes(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 1);
        // From the composer, which has the focus.
        focus_composer(cx, &o, &ids[0]);
        with(cx, o.window, |w, cx| w.press(SPLIT_KEY, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "split"));
        assert_eq!(panes(cx, &o), (Some(ids[0].clone()), Some(ids[0].clone())));
        // Both panes draw the chat.
        let chats = with(cx, o.window, |w, _| {
            ["pane-left", "pane-right"]
                .iter()
                .filter(|p| w.find(**p).bounds().size.height > px(0.))
                .count()
        });
        assert_eq!(chats, 2);
    }

    #[gpui_kit::test]
    fn a_focused_terminal_keeps_the_key(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        click(cx, o.window, "center-tab-Terminal");
        assert!(present(cx, o.window, "terminal-grid"));
        with(cx, o.window, |w, cx| w.press(SPLIT_KEY, cx));
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).split.is_none()));
    }

    #[gpui_kit::test]
    fn the_focused_pane_stays_on_a_closed_or_deleted_session(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 3);
        click(cx, o.window, "split-right");
        let (left, right) = (ids[2].clone(), ids[1].clone());
        assert_eq!(panes(cx, &o), (Some(left.clone()), Some(right.clone())));
        let shell = o.shell.clone();
        let remove = |cx: &mut TestAppContext, id: &SessionId, delete: bool| {
            let id = id.clone();
            cx.update(|cx| shell.update(cx, |s, cx| s.remove_session(&id, delete, cx)));
            cx.run_until_parked();
        };

        // Closed: out of the sidebar, its conversation still in the pane.
        remove(cx, &left, false);
        assert_eq!(panes(cx, &o), (Some(left.clone()), Some(right.clone())));
        assert!(!present(cx, o.window, &format!("session-{}", left.0)));
        assert!(!present(cx, o.window, "pane-note-left"));
        assert!(present(cx, o.window, "pane-header-left"));

        // Deleted: the pane says so.
        remove(cx, &left, true);
        assert_eq!(panes(cx, &o), (Some(left.clone()), Some(right.clone())));
        assert!(present(cx, o.window, "pane-note-left"));

        // Closing the split falls back to the other pane's session.
        click(cx, o.window, "close-split");
        assert_eq!(selected(cx, &o), right);
    }

    #[gpui_kit::test]
    fn a_session_in_the_folder_shows_the_folder_branch(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", repo);
        sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        wait_until(cx, "the repository's status", |cx| {
            present(cx, o.window, "pane-branch-left")
        });
        assert_eq!(label(cx, o.window, "pane-branch-left"), "main");
        assert_eq!(label(cx, o.window, "pane-branch-right"), "main");
        assert!(label(cx, o.window, "status-panes").contains("main"));
    }

    #[gpui_kit::test]
    fn dropping_a_session_on_an_edge_splits_or_changes_that_pane(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 3);
        // Without a split: dropped on the right, the selected one stays left.
        with(cx, o.window, |w, cx| {
            w.drag_to(format!("session-{}", ids[0].0), "split-drop-right", cx)
        });
        cx.run_until_parked();
        assert_eq!(panes(cx, &o), (Some(ids[2].clone()), Some(ids[0].clone())));
        assert_eq!(selected(cx, &o), ids[0], "the dropped pane has the focus");
        assert!(present(cx, o.window, "status-drag-hint"));

        // In the split: the left pane changes.
        with(cx, o.window, |w, cx| {
            w.drag_to(format!("session-{}", ids[1].0), "split-drop-left", cx)
        });
        cx.run_until_parked();
        assert_eq!(panes(cx, &o), (Some(ids[1].clone()), Some(ids[0].clone())));
        assert_eq!(selected(cx, &o), ids[1]);

        // The Chat tab carries the selected session.
        with(cx, o.window, |w, cx| {
            w.drag_to("center-tab-Chat", "split-drop-right", cx)
        });
        cx.run_until_parked();
        assert_eq!(panes(cx, &o), (Some(ids[1].clone()), Some(ids[1].clone())));
    }

    #[gpui_kit::test]
    fn the_terminal_tab_carries_its_session_and_a_plain_shell_none(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let chat = sessions(cx, &o, 1).remove(0);
        // A plain shell: nothing to drop.
        click(cx, o.window, "center-tab-Terminal");
        with(cx, o.window, |w, cx| {
            w.drag_to("center-tab-Terminal", "split-drop-right", cx)
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).split.is_none()));

        click(cx, o.window, "new-session");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-agent", "draft-agent-fake");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-run", "draft-run-terminal");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-where", "draft-where-folder");
        crate::agent_sessions::window_tests::send_draft(cx, &o);
        wait_until(cx, "the terminal", |cx| {
            present(cx, o.window, "terminal-view")
        });
        let terminal = selected(cx, &o);
        with(cx, o.window, |w, cx| {
            w.drag_to("center-tab-Terminal", "split-drop-right", cx)
        });
        cx.run_until_parked();
        let (left, right) = panes(cx, &o);
        assert_eq!(right, Some(terminal.clone()));
        assert_eq!(left, Some(chat));
        assert!(present(cx, o.window, "split"));
    }

    #[gpui_kit::test]
    fn show_sidebar_keeps_both_panes(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        let before = width(cx, o.window, "pane-left");
        click(cx, o.window, "show-sidebar");
        assert!(present(cx, o.window, "right-sidebar"));
        assert!(present(cx, o.window, "split"));
        assert!(!present(cx, o.window, "show-sidebar"));
        assert_equal_panes(cx, &o);
        assert!(width(cx, o.window, "pane-left") < before);
    }

    #[gpui_kit::test]
    fn the_focused_pane_takes_the_sidebar_selection(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 3);
        click(cx, o.window, "split-right");
        // The sidebar lists the newest first: the next one is the middle one.
        assert_eq!(panes(cx, &o), (Some(ids[2].clone()), Some(ids[1].clone())));

        click(cx, o.window, "pane-header-right");
        assert_eq!(selected(cx, &o), ids[1]);
        click(cx, o.window, &format!("session-{}", ids[0].0));
        assert_eq!(panes(cx, &o), (Some(ids[2].clone()), Some(ids[0].clone())));

        click(cx, o.window, "pane-header-left");
        click(cx, o.window, &format!("session-{}", ids[1].0));
        assert_eq!(panes(cx, &o), (Some(ids[1].clone()), Some(ids[0].clone())));
    }

    #[gpui_kit::test]
    fn a_request_in_the_other_pane_shows_there_and_goes_to_its_session(cx: &mut TestAppContext) {
        let script = asking();
        let log = script.clone();
        let o = open_with(cx, script, "", |_| {});
        let ids = sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        let (left, right) = (ids[1].clone(), ids[0].clone());
        assert_eq!(panes(cx, &o), (Some(left.clone()), Some(right.clone())));

        // Typing in the right pane's composer focuses it, as a click does.
        click(cx, o.window, "pane-header-right");
        send(cx, &o, &right, "go");
        click(cx, o.window, "pane-header-left");
        assert_eq!(selected(cx, &o), left);
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &right)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        // No dialog: the right pane shows the card.
        assert!(!present(cx, o.window, "dialog-open-session"));
        let ask = entries(cx, &o, &right)
            .iter()
            .position(|e| matches!(e, Entry::Permission(_)))
            .unwrap();
        assert!(present(cx, o.window, &format!("permission-{ask}-1")));

        focus_composer(cx, &o, &right);
        with(cx, o.window, |w, cx| w.press("1", cx));
        wait_idle(cx, &o, &right);
        let kind = format!("permission:{:?}", PermissionOptionKind::AllowOnce);
        assert_eq!(log.calls().iter().filter(|c| **c == kind).count(), 1);
        assert!(
            !entries(cx, &o, &left)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        );
    }

    #[gpui_kit::test]
    fn a_request_of_the_hidden_pane_raises_the_dialog(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("go", vec![Step::Sleep(300), Step::ask_command("t1", "ls")]);
        let o = open_with(cx, script, "", |_| {});
        let ids = sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        let right = ids[0].clone();
        click(cx, o.window, "pane-header-right");
        send(cx, &o, &right, "go");
        click(cx, o.window, "pane-header-left");
        // Another tab: no pane is on screen.
        click(cx, o.window, "center-tab-Graph");
        wait_until(cx, "the request", |cx| {
            entries(cx, &o, &right)
                .iter()
                .any(|e| matches!(e, Entry::Permission(_)))
        });
        assert!(present(cx, o.window, "dialog-open-session"));
    }

    #[gpui_kit::test]
    fn a_terminal_session_shows_its_terminal_in_a_pane(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let chat = sessions(cx, &o, 1).remove(0);
        click(cx, o.window, "new-session");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-agent", "draft-agent-fake");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-run", "draft-run-terminal");
        crate::agent_sessions::window_tests::pick(cx, &o, "draft-where", "draft-where-folder");
        crate::agent_sessions::window_tests::send_draft(cx, &o);
        wait_until(cx, "the terminal", |cx| {
            present(cx, o.window, "terminal-view")
        });
        let terminal = selected(cx, &o);

        click(cx, o.window, "split-right");
        assert_eq!(panes(cx, &o), (Some(terminal.clone()), Some(chat.clone())));
        assert!(!present(cx, o.window, "terminal-view"));
        assert!(!present(cx, o.window, "pane-note-left"));
        let agents = agents(cx, &o);
        let pane = cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert_eq!(
                agents.read(cx).session(&terminal).unwrap().info.run_mode,
                RunMode::Terminal
            );
            shell.terminals.tabs[0].session.clone()
        });
        assert_eq!(pane, Some(terminal.clone()));

        // US3.3: the keys follow the pane clicked.
        let (grid, composer) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let grid = shell.terminals.tabs[0].pane.read(cx).focus.clone();
            let composer = agents.read(cx).session(&chat).unwrap().composer.clone();
            (
                grid,
                gpui_kit::Focusable::focus_handle(composer.read(cx), cx),
            )
        });
        click(cx, o.window, "pane-header-right");
        assert_eq!(selected(cx, &o), chat);
        assert!(with(cx, o.window, |w, _| composer.is_focused(w)));
        assert!(!with(cx, o.window, |w, _| grid.is_focused(w)));
        click(cx, o.window, "pane-header-left");
        assert_eq!(selected(cx, &o), terminal);
        assert!(with(cx, o.window, |w, _| grid.is_focused(w)));
        assert!(!with(cx, o.window, |w, _| composer.is_focused(w)));
    }

    #[gpui_kit::test]
    fn both_panes_stream_at_once(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("go", vec![Step::say("m", &["streaming"]), Step::WaitCancel]);
        let o = open_with(cx, script, "", |_| {});
        let ids = sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        let (left, right) = (ids[1].clone(), ids[0].clone());
        send(cx, &o, &left, "go");
        send(cx, &o, &right, "go");
        let start = std::time::Instant::now();
        let said = |cx: &mut TestAppContext, id: &SessionId| {
            entries(cx, &o, id)
                .iter()
                .any(|e| matches!(e, Entry::Agent { text, .. } if text == "streaming"))
        };
        wait_until(cx, "both replies", |cx| said(cx, &left) && said(cx, &right));
        // SC-004: neither waited for the other's turn, which never ends.
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(state(cx, &o, &left), SessionState::Running);
        assert_eq!(state(cx, &o, &right), SessionState::Running);
        assert!(present(cx, o.window, "pane-left"));
        assert!(present(cx, o.window, "pane-right"));
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.read(cx).cancel(&left);
            agents.read(cx).cancel(&right);
        });
        wait_idle(cx, &o, &left);
        wait_idle(cx, &o, &right);
    }

    #[gpui_kit::test]
    fn choosing_a_session_for_the_focused_pane_saves_the_layout(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 3);
        click(cx, o.window, "split-right");
        click(cx, o.window, &format!("session-{}", ids[0].0));
        let shell = o.shell.clone();
        let saved = cx.update(|cx| {
            let s = shell.read(cx);
            let key = s.workspace.key().expect("a folder workspace");
            s.state.load_layout(&key).unwrap().unwrap().split.unwrap()
        });
        assert_eq!(saved.left, Some(ids[0].0.clone()));
        assert_eq!(saved.right, Some(ids[1].0.clone()));
    }

    #[gpui_kit::test]
    fn the_split_is_saved_with_the_layout_and_restored(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let ids = sessions(cx, &o, 2);
        click(cx, o.window, "split-right");
        click(cx, o.window, "pane-header-right");
        click(cx, o.window, "show-sidebar");
        let shell = o.shell.clone();
        let load = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let s = shell.read(cx);
                let key = s.workspace.key().expect("a folder workspace");
                s.state.load_layout(&key).unwrap().unwrap().split
            })
        };
        let saved = load(cx);
        assert_eq!(
            saved,
            Some(SplitLayout {
                left: Some(ids[1].0.clone()),
                right: Some(ids[0].0.clone()),
                right_focused: true,
                sidebar: true,
            })
        );

        // As after reopening: no split, another selection, then the layout.
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.split = None;
                s.agents
                    .update(cx, |a, cx| a.set_selected(Some(ids[1].clone()), cx));
            })
        });
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.apply_saved_layout(w, cx))
        });
        cx.run_until_parked();
        assert_eq!(panes(cx, &o), (Some(ids[1].clone()), Some(ids[0].clone())));
        assert_eq!(selected(cx, &o), ids[0]);
        assert!(present(cx, o.window, "right-sidebar"));
    }
}
