//! The session history popover of the sessions header (`027` User Story 7,
//! `Main.dc.html` @ `4ec2942`): Coris's sessions and those running agents
//! list, newest first, for this folder or the whole workspace.

use std::path::PathBuf;

use coris_agent::{ListedSession, SessionId, SessionState, now_millis};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    anchored, deferred, div, relative,
};

use crate::Shell;
use crate::agent_sessions::UNTITLED;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::dot;

/// The open popover: its tab and its search field.
pub struct History {
    pub tab: HistoryTab,
    pub query: Entity<InputState>,
    _changes: Subscription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryTab {
    Folder,
    Workspace,
}

/// What a row opens.
#[derive(Clone)]
enum Target {
    Coris(SessionId),
    Listed {
        agent: String,
        folder: PathBuf,
        session: ListedSession,
    },
}

struct Row {
    target: Target,
    title: String,
    agent: String,
    folder: String,
    /// Unix milliseconds the age counts from.
    at: u64,
    state: Option<SessionState>,
    selected: bool,
    /// Closed by the user (or a copy from before Clear).
    archived: bool,
    /// A copy from before Clear: no Unarchive.
    read_only: bool,
}

/// The age of a row: "now", "4m", "1h", "yesterday", "3d", "2w".
pub fn age(now: u64, then: u64) -> String {
    let minutes = now.saturating_sub(then) / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        1440..2880 => "yesterday".into(),
        2880..10080 => format!("{}d", minutes / 1440),
        _ => format!("{}w", minutes / 10080),
    }
}

impl Shell {
    /// The history button: opens the popover, asking running agents for
    /// their sessions (FR-020), or closes it.
    pub(crate) fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.take().is_some() {
            cx.notify();
            return;
        }
        let folders: Vec<PathBuf> = self
            .workspace
            .projects
            .iter()
            .map(|p| p.root.clone())
            .collect();
        self.agents.read(cx).request_listings(&folders);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions\u{2026}"));
        let changes = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let handle = gpui_kit::Focusable::focus_handle(query.read(cx), cx);
        window.focus(&handle, cx);
        self.history = Some(History {
            tab: HistoryTab::Folder,
            query,
            _changes: changes,
        });
        self.session_menu = None;
        cx.notify();
    }

    pub(crate) fn close_history(&mut self, cx: &mut Context<Self>) {
        if self.history.take().is_some() {
            cx.notify();
        }
    }

    fn open_history_row(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.history = None;
        match target {
            Target::Coris(id) => self.select_session(&id, window, cx),
            Target::Listed {
                agent,
                folder,
                session,
            } => {
                let name = self
                    .agents
                    .read(cx)
                    .registry()
                    .get(&agent)
                    .map(|e| e.definition.name.clone())
                    .unwrap_or_default();
                let composer = self.new_composer(&name, window, cx);
                let result = self
                    .agents
                    .update(cx, |a, cx| a.import(&agent, folder, session, composer, cx));
                match result {
                    Ok(id) => self.select_session(&id, window, cx),
                    Err(message) => {
                        crate::toast::show(crate::toast::Toast::error(message), window, cx)
                    }
                }
            }
        }
        cx.notify();
    }

    /// The folder "This folder" means: the selected session's, else the
    /// workspace's first.
    fn history_folder(&self, cx: &App) -> Option<PathBuf> {
        self.agents
            .read(cx)
            .selected()
            .map(|s| s.info.folder.clone())
            .or_else(|| self.workspace.projects.first().map(|p| p.root.clone()))
    }

    fn history_rows(&self, history: &History, cx: &App) -> Vec<Row> {
        let folder = self.history_folder(cx);
        let in_tab =
            |f: &PathBuf| history.tab == HistoryTab::Workspace || Some(f) == folder.as_ref();
        let folder_name = |f: &PathBuf| {
            self.workspace
                .projects
                .iter()
                .find(|p| p.root == *f)
                .map(|p| p.name.clone())
                .or_else(|| f.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default()
        };
        let agents = self.agents.read(cx);
        let selected = agents.selected_id();
        let now = now_millis();
        let mut rows: Vec<Row> = agents
            .sessions()
            .iter()
            .filter(|s| in_tab(&s.info.folder))
            .map(|s| Row {
                target: Target::Coris(s.info.id.clone()),
                title: s.info.title.clone(),
                agent: s.info.agent_name.clone(),
                folder: folder_name(&s.info.folder),
                at: if s.info.state.is_live_turn() {
                    now
                } else {
                    s.info.created_at
                },
                state: Some(s.info.state.clone()),
                selected: selected == Some(&s.info.id),
                archived: s.info.closed,
                read_only: s.info.read_only,
            })
            .collect();
        for (agent, folder, session) in agents.listed() {
            if !in_tab(&folder) {
                continue;
            }
            rows.push(Row {
                title: session.title.clone().unwrap_or_else(|| UNTITLED.into()),
                agent: agents
                    .registry()
                    .get(&agent)
                    .map_or_else(|| agent.clone(), |e| e.definition.name.clone()),
                folder: folder_name(&folder),
                at: session.updated_at.unwrap_or(0),
                state: None,
                selected: false,
                archived: false,
                read_only: false,
                target: Target::Listed {
                    agent,
                    folder,
                    session,
                },
            });
        }
        let query = history.query.read(cx).value().trim().to_lowercase();
        if !query.is_empty() {
            rows.retain(|r| {
                format!("{} {} {}", r.title, r.agent, r.folder)
                    .to_lowercase()
                    .contains(&query)
            });
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.at));
        rows
    }
}

/// The history button.
pub fn button(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let open = shell.history.is_some();
    div()
        .id("session-history")
        .size(size(theme::SESSIONS_ICON_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .when(open, |b| b.bg(color(theme::ELEVATED)))
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::History,
            theme::ICON_SIZE_SMALL,
            if open {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            },
        ))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_history(window, cx)))
        .test_support()
        .into_any_element()
}

/// The open popover, 12 from the sidebar's left and just under its header
/// (a child of the header, which is `relative`).
pub fn popover_anchor(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let history = shell.history.as_ref()?;
    Some(
        div()
            .absolute()
            .left(size(theme::SPACE_12))
            .top(size(theme::HISTORY_TOP))
            .child(deferred(anchored().child(popover(shell, history, cx))))
            .into_any_element(),
    )
}

/// A click beside the open popover closes it; drawn over the window, under
/// the popover.
pub fn backdrop(cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("history-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|this, _, _, cx| this.close_history(cx)),
        )
        .test_support()
        .into_any_element()
}

fn popover(shell: &Shell, history: &History, cx: &mut Context<Shell>) -> AnyElement {
    let rows = shell.history_rows(history, cx);
    let folder = shell
        .history_folder(cx)
        .and_then(|f| {
            shell
                .workspace
                .projects
                .iter()
                .find(|p| p.root == f)
                .map(|p| p.name.clone())
        })
        .unwrap_or_default();
    let tab = |id: &'static str, label: &'static str, which: HistoryTab| {
        let on = history.tab == which;
        div()
            .id(id)
            .h(size(theme::HISTORY_TABS_HEIGHT))
            .px(size(theme::SPACE_8))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(if on {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            }))
            .border_b(size(theme::INDICATOR_THICKNESS))
            .border_color(color(if on { theme::PRIMARY } else { theme::ELEVATED }))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(h) = this.history.as_mut() {
                    h.tab = which;
                }
                cx.notify();
            }))
            .test_support()
    };
    let mut list = div()
        .id("history-rows")
        .max_h(size(theme::HISTORY_LIST_HEIGHT))
        .overflow_y_scroll()
        .p(size(theme::SPACE_6))
        .flex()
        .flex_col();
    let now = now_millis();
    if rows.is_empty() {
        list = list.child(
            div()
                .id("history-none")
                .px(size(theme::SPACE_10))
                .py(size(theme::SPACE_8))
                .text_color(color(theme::MUTED))
                .child("No sessions match")
                .test_support(),
        );
    }
    for (index, row) in rows.into_iter().enumerate() {
        let (dot_color, waiting) = match &row.state {
            Some(SessionState::NeedsApproval) => (Some(theme::AGENT), true),
            Some(s) if s.is_live_turn() || *s == SessionState::Starting => {
                (Some(theme::SUCCESS), false)
            }
            _ => (None, false),
        };
        let tag = match history.tab {
            HistoryTab::Folder => row.agent.clone(),
            HistoryTab::Workspace => format!("{} \u{b7} {}", row.folder, row.agent),
        };
        let target = row.target.clone();
        let unarchive_target = row.target.clone();
        let (archived, read_only) = (row.archived, row.read_only);
        list = list.child(
            div()
                .id(ElementId::Name(format!("history-row-{index}").into()))
                .h(size(theme::HISTORY_ROW_HEIGHT))
                .px(size(theme::SPACE_10))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .rounded(size(theme::RADIUS_BUTTON))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(row.selected, |r| r.bg(color(theme::SELECTED)))
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .child(
                    div()
                        .w(size(theme::BRANCH_ICON_SIZE))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .child(match dot_color {
                            Some(c) => dot(c, theme::DOT_SIZE).into_any_element(),
                            None if archived => div()
                                .id(ElementId::Name(format!("history-archived-{index}").into()))
                                .aria_label("Archived")
                                .tooltip(|window, cx| Tooltip::new("Archived").build(window, cx))
                                .child(codicon(
                                    Codicon::Archive,
                                    theme::BRANCH_ICON_SIZE,
                                    theme::MUTED,
                                ))
                                .test_support()
                                .into_any_element(),
                            None => div().into_any_element(),
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color(if dot_color.is_some() {
                            theme::FOREGROUND_BRIGHT
                        } else {
                            theme::FOREGROUND
                        }))
                        .child(row.title),
                )
                .when(archived && !read_only, |r| {
                    r.child(
                        div()
                            .id(ElementId::Name(format!("history-unarchive-{index}").into()))
                            .aria_label("Unarchive")
                            .cursor_pointer()
                            .size(size(theme::SESSIONS_ICON_BUTTON))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_ICON_BUTTON))
                            .hover(|b| b.bg(color(theme::ELEVATED)))
                            .tooltip(|window, cx| Tooltip::new("Unarchive").build(window, cx))
                            .child(codicon(
                                Codicon::Discard,
                                theme::BRANCH_ICON_SIZE,
                                theme::PRIMARY,
                            ))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_history_row(unarchive_target.clone(), window, cx)
                            }))
                            .test_support(),
                    )
                })
                .child(
                    div()
                        .max_w(relative(0.4))
                        .truncate()
                        .text_size(theme::text(theme::TEXT_BRANCH))
                        .text_color(color(theme::MUTED))
                        .child(tag),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_right()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(if waiting { theme::AGENT } else { theme::MUTED }))
                        .child(age(now, row.at)),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_history_row(target.clone(), window, cx)
                }))
                .test_support(),
        );
    }
    let footer = match history.tab {
        HistoryTab::Folder => format!("Past sessions of {folder}, newest first."),
        HistoryTab::Workspace => "Past sessions of every folder in this workspace.".to_owned(),
    } + " Opening one resumes it with its agent; if the agent cannot reload it, it opens read only.";
    div()
        .id("session-history-popover")
        .w(size(theme::HISTORY_WIDTH))
        .flex()
        .flex_col()
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_POPOVER))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .font_weight(FontWeight::NORMAL)
        .text_color(color(theme::FOREGROUND))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                this.close_history(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .h(size(theme::HISTORY_TABS_HEIGHT))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_2))
                .border_b_1()
                .border_color(color(theme::BORDER_STRONG))
                .child(tab("history-tab-folder", "This folder", HistoryTab::Folder))
                .child(tab(
                    "history-tab-workspace",
                    "Workspace",
                    HistoryTab::Workspace,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ml(size(theme::SPACE_8))
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_7))
                        .child(codicon(
                            Codicon::Search,
                            theme::BRANCH_ICON_SIZE,
                            theme::MUTED,
                        ))
                        .child(
                            div()
                                .id("history-search")
                                .flex_1()
                                .min_w_0()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(
                                    Input::new(&history.query)
                                        .appearance(false)
                                        .px_0()
                                        .text_size(theme::text(theme::TEXT_BASE)),
                                )
                                .test_support(),
                        ),
                ),
        )
        .child(list)
        .child(
            div()
                .px(size(theme::SPACE_14))
                .pt(size(theme::SPACE_8))
                .pb(size(theme::SPACE_10))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_size(theme::text(theme::TEXT_BRANCH))
                .text_color(color(theme::MUTED))
                .child(footer),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::age;

    #[test]
    fn ages_read_as_in_the_design() {
        let m = 60_000;
        let now = 100_000 * m;
        assert_eq!(age(now, now), "now");
        assert_eq!(age(now, now - 4 * m), "4m");
        assert_eq!(age(now, now - 61 * m), "1h");
        assert_eq!(age(now, now - 30 * 60 * m), "yesterday");
        assert_eq!(age(now, now - 3 * 1440 * m), "3d");
        assert_eq!(age(now, now - 15 * 1440 * m), "2w");
        assert_eq!(age(now, now + m), "now");
    }
}
