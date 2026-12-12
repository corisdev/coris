//! Center column: the tab bar, then the chat, the terminal or the open file.

use std::path::{Path, PathBuf};

use coris_agent::{
    Entry, FileReview, HunkState, Notice, PermissionKind, PermissionOptionKind, PermissionRequest,
    PermissionState, PlanStatus, SessionId, SessionState, ToolCall, ToolStatus,
};
use coris_git::LineKind;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity, Window, div, list,
};

use crate::agent_sessions::AgentSessions;
use crate::diff_view::DiffTabInfo;
use crate::editor::{self, FileView, TabInfo, file_view};
use crate::graph_view::GraphParts;
use crate::terminals::{self, TerminalList};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, icon};
use crate::{CenterTab, Shell, composer};
use gpui_kit::assets::IconName;

#[allow(clippy::too_many_arguments)]
pub fn render(
    tab: CenterTab,
    tabs: &[TabInfo],
    diff_tabs: &[DiffTabInfo],
    diff_body: Option<AnyElement>,
    graph: Option<GraphParts>,
    rebase_tab: bool,
    rebase_body: Option<AnyElement>,
    scroll: &ScrollHandle,
    file: Option<&FileView>,
    terminals: &TerminalList,
    agents: &Entity<AgentSessions>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let graph_body = graph.map(|parts| parts.body);
    let content: AnyElement = match (tab, file) {
        (CenterTab::Rebase, _) if rebase_body.is_some() => {
            rebase_body.expect("checked by the guard")
        }
        (CenterTab::Graph, _) if graph_body.is_some() => graph_body.expect("checked by the guard"),
        (CenterTab::Terminal, _) => terminals::render(terminals, cx).into_any_element(),
        (CenterTab::Diff(_), _) if diff_body.is_some() => diff_body.expect("checked by the guard"),
        (CenterTab::File(_), Some(view)) => file_view(view, cx),
        _ => chat(agents.clone(), cx),
    };
    div()
        .id("center")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(tab_bar(tab, tabs, diff_tabs, scroll, rebase_tab, cx))
        .child(content)
        .test_support()
}

fn tab_bar(
    active: CenterTab,
    tabs: &[TabInfo],
    diff_tabs: &[DiffTabInfo],
    scroll: &ScrollHandle,
    rebase: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let mut files = div()
        .id("file-tabs")
        .min_w_0()
        .flex()
        .overflow_x_scroll()
        .track_scroll(scroll);
    for tab in tabs {
        files = files.child(file_tab(tab, active, cx));
    }
    for tab in diff_tabs {
        files = files.child(diff_tab(tab, active, cx));
    }
    div()
        .h(size(theme::TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_TAB))
        .child(
            center_tab(CenterTab::Chat, active, cx)
                .child(dot(theme::AGENT, theme::DOT_SIZE))
                .child("Chat")
                .test_support(),
        )
        .child(
            center_tab(CenterTab::Terminal, active, cx)
                .child("Terminal")
                .test_support(),
        )
        .child(
            center_tab(CenterTab::Graph, active, cx)
                .child("Git Graph")
                .test_support(),
        )
        .when(rebase, |bar| {
            bar.child(
                center_tab(CenterTab::Rebase, active, cx)
                    .child(icon(
                        IconName::List,
                        theme::ICON_SIZE_SMALL - 1.,
                        theme::MUTED,
                    ))
                    .child("Interactive Rebase")
                    .child(
                        div()
                            .id("center-tab-Rebase-close")
                            .ml(size(theme::SPACE_4))
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .child("\u{d7}")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.close_rebase_tab(cx);
                            }))
                            .test_support(),
                    )
                    .test_support(),
            )
        })
        .child(files)
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(size(theme::SPACE_12))
                .px(size(theme::SPACE_14))
                .text_color(color(theme::MUTED))
                .child("Split right")
                .child("+"),
        )
}

/// The tab of an open file: its name, a dot while it has unsaved changes,
/// and a close mark.
fn file_tab(tab: &TabInfo, active: CenterTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::File(id);
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::SPACE_14))
        .pr(size(theme::SPACE_10))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .when(is_active, |this| {
            this.bg(color(theme::BACKGROUND)).child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .child(
            div()
                .id(ElementId::Name(
                    editor::center_tab_id(CenterTab::File(id)).into(),
                ))
                .h_full()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .child(tab.label.clone())
                .when(tab.modified, |this| {
                    this.child(
                        dot(theme::WARNING, theme::DOT_SIZE)
                            .id(ElementId::Name(format!("tab-dot-{}", id.0).into()))
                            .test_support(),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_doc(id, window, cx)
                }))
                .test_support(),
        )
        .child(
            div()
                .id(ElementId::Name(format!("close-tab-{}", id.0).into()))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.request_close(id, window, cx)
                }))
                .test_support(),
        )
}

/// The tab of an open diff: its label and a close mark.
fn diff_tab(tab: &DiffTabInfo, active: CenterTab, cx: &mut Context<Shell>) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::Diff(id);
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::SPACE_14))
        .pr(size(theme::SPACE_10))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .when(is_active, |this| {
            this.bg(color(theme::BACKGROUND)).child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .child(
            div()
                .id(ElementId::Name(
                    editor::center_tab_id(CenterTab::Diff(id)).into(),
                ))
                .h_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .child(tab.label.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select_center(CenterTab::Diff(id), cx)
                }))
                .test_support(),
        )
        .child(
            div()
                .id(ElementId::Name(format!("close-diff-{}", id.0).into()))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.close_diff(id, cx)))
                .test_support(),
        )
}

/// A tab of the center column: bright with a top bar when active.
fn center_tab(
    tab: CenterTab,
    active: CenterTab,
    cx: &mut Context<Shell>,
) -> gpui_kit::Stateful<Div> {
    let is_active = tab == active;
    div()
        .id(ElementId::Name(editor::center_tab_id(tab).into()))
        .relative()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_14))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .cursor_pointer()
        .text_color(color(if is_active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        }))
        .when(is_active, |this| {
            this.bg(color(theme::BACKGROUND)).child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if tab == CenterTab::Terminal {
                this.show_terminal(window, cx);
            } else if tab == CenterTab::Graph {
                this.show_graph(window, cx);
            } else {
                this.select_center(tab, cx);
            }
        }))
}

// The chat body (`027` contracts/ui.md, R15): a virtualised list over the
// selected session's transcript, then the composer.

/// What one list item draws, read from the session before drawing.
struct Item {
    entry: Entry,
    expanded: bool,
    streaming: bool,
    agent: String,
    /// For a turn summary: the turn's files and the outcome line.
    review: Vec<FileReview>,
    outcome: Option<String>,
    workdir: PathBuf,
}

/// A click handler that runs `f` on the shell.
fn act(
    shell: &WeakEntity<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let shell = shell.clone();
    move |_, window, cx| {
        shell.update(cx, |this, cx| f(this, window, cx)).ok();
    }
}

fn eid(prefix: &str, ix: usize) -> ElementId {
    ElementId::Name(format!("{prefix}-{ix}").into())
}

fn link(id: ElementId, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(color(theme::PRIMARY))
        .child(label.into())
}

fn chat(agents: Entity<AgentSessions>, cx: &mut Context<Shell>) -> AnyElement {
    let data = {
        let a = agents.read(cx);
        a.selected().map(|s| {
            (
                s.info.clone(),
                s.composer.clone(),
                s.list.clone(),
                s.menu,
                a.still_starting.contains(&s.info.agent_id)
                    && s.info.state == SessionState::Starting,
            )
        })
    };
    let Some((info, composer, list_state, menu, still_starting)) = data else {
        return div()
            .id("chat-view")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(size(theme::SPACE_10))
            .text_color(color(theme::MUTED))
            .child("No session yet. Start an agent on a task.")
            .child(
                chip()
                    .id("chat-new-session")
                    .cursor_pointer()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("+ New session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_new_session(window, cx)
                    }))
                    .test_support(),
            )
            .test_support()
            .into_any_element();
    };
    let mono = Fonts::mono(cx);
    let mut chips = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(chip().child(info.agent_name.clone()))
        .child(
            chip().child(
                info.folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        );
    if let Some(branch) = info.workdir.branch() {
        chips = chips
            .child(chip().font_family(mono.clone()).child(branch.to_owned()))
            .child(chip().child("own worktree"));
    }

    let weak_agents = agents.downgrade();
    let shell = cx.entity().downgrade();
    let sid = info.id.clone();
    let item_shell = shell.clone();
    let item_mono = mono.clone();
    let body = list(list_state.clone(), move |ix, _, cx| {
        let item = weak_agents.upgrade().and_then(|agents| {
            let a = agents.read(cx);
            let s = a.session(&sid)?;
            let entries = s.conversation.entries();
            let entry = entries.get(ix)?.clone();
            let (review, outcome) = match &entry {
                Entry::TurnSummary { turn } => {
                    (s.review.files(*turn), s.review_outcome.get(turn).cloned())
                }
                _ => (Vec::new(), None),
            };
            Some(Item {
                entry,
                expanded: s.expanded.contains(&ix),
                streaming: s.info.state.is_live_turn() && ix + 1 == entries.len(),
                agent: s.info.agent_name.clone(),
                review,
                outcome,
                workdir: s.info.workdir.dir().to_path_buf(),
            })
        });
        match item {
            Some(item) => div()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(size(theme::CHAT_MAX_WIDTH))
                        .px(size(theme::SPACE_24))
                        .py(size(theme::SPACE_6))
                        .child(entry_element(ix, item, &item_shell, &sid, &item_mono)),
                )
                .into_any_element(),
            None => div().into_any_element(),
        }
    })
    .size_full();

    let following =
        list_state.is_following_tail() || list_state.is_scrolled_to_end() != Some(false);
    let pill_list = list_state.clone();
    let key_id = info.id.clone();
    let key_composer = composer.clone();
    div()
        .id("chat-view")
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .overflow_hidden()
        .on_action({
            let id = info.id.clone();
            cx.listener(move |this, _: &composer::NextMode, window, cx| {
                this.next_mode(&id, window, cx);
            })
        })
        .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.as_str();
            if this.chat_key(&key_id, &key_composer, key, window, cx) {
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .w_full()
                .max_w(size(theme::CHAT_MAX_WIDTH))
                .pt(size(theme::SPACE_16))
                .px(size(theme::SPACE_24))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .id("chat-title")
                        .min_w_0()
                        .truncate()
                        .text_size(size(theme::TEXT_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(info.title.clone())
                        .test_support(),
                )
                .child(div().flex_1())
                .child(chips),
        )
        .child(
            div()
                .id("chat-transcript")
                .relative()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(body)
                .when(!following, |this| {
                    this.child(
                        div()
                            .absolute()
                            .bottom(size(theme::SPACE_12))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(
                                chip()
                                    .id("new-messages")
                                    .h(size(theme::NEW_MESSAGES_PILL_HEIGHT))
                                    .cursor_pointer()
                                    .bg(color(theme::ELEVATED))
                                    .child("\u{2193} New messages")
                                    .on_click(move |_, window, _| {
                                        pill_list.scroll_to_end();
                                        window.refresh();
                                    })
                                    .test_support(),
                            ),
                    )
                })
                .test_support(),
        )
        .when(still_starting, |this| {
            let id = info.id.clone();
            this.child(
                notice_box("notice-still-starting", theme::BORDER_STRONG)
                    .child("Still starting\u{2026}")
                    .child(div().flex_1())
                    .child(
                        link("still-starting-cancel".into(), "Cancel")
                            .on_click(act(&shell, move |this, _, cx| {
                                this.agents.update(cx, |a, cx| a.end(&id, cx))
                            }))
                            .test_support(),
                    ),
            )
        })
        .when(menu.is_some(), |this| {
            // A click beside an open popup closes it.
            let id = info.id.clone();
            this.child(
                div()
                    .id("composer-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.close_composer_menu(&id, cx);
                        }),
                    )
                    .test_support(),
            )
        })
        .child(composer::render(&info, &composer, menu, cx))
        .test_support()
        .into_any_element()
}

fn notice_box(id: &'static str, border: u32) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .max_w(size(theme::CHAT_MAX_WIDTH))
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_8))
        .child(div())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(size(theme::TEXT_BASE))
        .border_color(color(border))
}

fn entry_element(
    ix: usize,
    item: Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    match item.entry.clone() {
        Entry::User { text } => div()
            .id(eid("entry", ix))
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(size(theme::MESSAGE_MAX_WIDTH))
                    .py(size(theme::SPACE_10))
                    .px(size(theme::SPACE_14))
                    .rounded(size(theme::RADIUS_INPUT))
                    .bg(color(theme::SELECTED))
                    .text_size(size(theme::TEXT_MESSAGE))
                    .child(text),
            )
            .test_support()
            .into_any_element(),
        Entry::Agent { text, .. } => div()
            .id(eid("entry", ix))
            .text_size(size(theme::TEXT_MESSAGE))
            .line_height(size(theme::LINE_HEIGHT_MESSAGE))
            .child(TextView::markdown(eid("agent-text", ix), text.clone()).selectable(true))
            .when(item.streaming, |this| {
                this.child(
                    div()
                        .id(eid("caret", ix))
                        .w(size(theme::CARET_WIDTH))
                        .h(size(theme::TEXT_MESSAGE))
                        .bg(color(theme::FOREGROUND))
                        .test_support(),
                )
            })
            .test_support()
            .into_any_element(),
        Entry::Thought { text, .. } => {
            let secs = item.entry.thought_secs().unwrap_or(0);
            let sid = sid.clone();
            div()
                .id(eid("entry", ix))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(eid("thought", ix))
                        .h(size(theme::THOUGHT_ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .text_color(color(theme::MUTED))
                        .child(format!(
                            "Thought for {secs}s {}",
                            if item.expanded {
                                "\u{2304}"
                            } else {
                                "\u{203a}"
                            }
                        ))
                        .on_click(act(shell, move |this, _, cx| {
                            this.toggle_entry(&sid, ix, cx)
                        }))
                        .test_support(),
                )
                .when(item.expanded, |this| {
                    this.child(
                        div()
                            .id(eid("thought-text", ix))
                            .text_color(color(theme::MUTED))
                            .child(text)
                            .test_support(),
                    )
                })
                .test_support()
                .into_any_element()
        }
        Entry::Plan { items } => {
            let mut plan = div().id(eid("entry", ix)).flex().flex_col();
            for (n, p) in items.iter().enumerate() {
                let (glyph, done) = match p.status {
                    PlanStatus::Pending => ("\u{25cb}", false),
                    PlanStatus::InProgress => ("\u{25d0}", false),
                    PlanStatus::Done => ("\u{2713}", true),
                };
                plan = plan.child(
                    div()
                        .id(ElementId::Name(format!("plan-{ix}-{n}").into()))
                        .h(size(theme::PLAN_ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .when(done, |r| r.text_color(color(theme::MUTED)).line_through())
                        .child(glyph)
                        .child(p.text.clone())
                        .test_support(),
                );
            }
            plan.test_support().into_any_element()
        }
        Entry::Tool(call) => tool_element(ix, &call, &item, shell, sid, mono),
        Entry::Permission(request) => permission_element(ix, &request, &item, shell, sid, mono),
        Entry::Notice(notice) => notice_element(ix, &notice, &item, shell, sid),
        Entry::TurnSummary { turn } => summary_element(ix, turn, &item, shell, sid, mono),
    }
}

fn tool_element(
    ix: usize,
    call: &ToolCall,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let (glyph, token) = match call.status {
        ToolStatus::Pending | ToolStatus::Running => ("\u{25cc}", theme::AGENT),
        ToolStatus::Completed => ("\u{2713}", theme::SUCCESS),
        ToolStatus::Failed => ("\u{2715}", theme::DANGER),
        ToolStatus::Cancelled => ("\u{2013}", theme::MUTED),
    };
    let target_path = call.targets().into_iter().next();
    let target = match (&call.command, &target_path) {
        (Some(command), _) => command.clone(),
        (None, Some(path)) => path
            .strip_prefix(&item.workdir)
            .unwrap_or(path)
            .display()
            .to_string(),
        (None, None) => call.title.clone(),
    };
    let result = if call.added > 0 || call.removed > 0 {
        Some(format!("+{} \u{2212}{}", call.added, call.removed))
    } else if !call.output.is_empty() && call.status.is_finished() {
        let lines: usize = call.output.iter().map(|o| o.lines().count()).sum();
        Some(if lines == 1 {
            "1 line".to_owned()
        } else {
            format!("{lines} lines")
        })
    } else {
        None
    };
    let sid_toggle = sid.clone();
    let row = div()
        .id(eid("tool", ix))
        .h(size(theme::TOOL_ROW_HEIGHT))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_size(size(theme::TEXT_BASE))
        .child(
            div()
                .id(eid("tool-status", ix))
                .text_color(color(token))
                .child(glyph)
                .test_support(),
        )
        .child(call.kind.verb())
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(mono.clone())
                .text_color(color(theme::MUTED))
                .child(target),
        )
        .child(div().flex_1())
        .children(result.map(|r| div().text_color(color(theme::MUTED)).child(r)))
        .when_some(target_path.filter(|p| p.is_file()), |row, path| {
            row.child(
                link(eid("tool-open", ix), "Open")
                    .on_click({
                        let shell = shell.clone();
                        move |_, window, cx| {
                            cx.stop_propagation();
                            let path = path.clone();
                            shell
                                .update(cx, |this, cx| this.open_file(path, window, cx))
                                .ok();
                        }
                    })
                    .test_support(),
            )
        })
        .on_click(act(shell, move |this, _, cx| {
            this.toggle_entry(&sid_toggle, ix, cx)
        }))
        .test_support();
    let mut frame = div()
        .id(eid("entry", ix))
        .flex()
        .flex_col()
        .border_1()
        .border_color(color(theme::BORDER))
        .rounded(size(theme::RADIUS_CARD))
        .overflow_hidden()
        .child(row);
    if item.expanded && !call.output.is_empty() {
        let text = call.output.join("\n");
        let lines: Vec<&str> = text.lines().collect();
        let shown = lines.len().min(theme::TOOL_OUTPUT_LINES);
        frame = frame.child(
            div()
                .id(eid("tool-output", ix))
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .bg(color(theme::SUNKEN))
                .font_family(mono.clone())
                .text_size(size(theme::TEXT_SM))
                .child(lines[..shown].join("\n"))
                .when(lines.len() > shown, |o| {
                    o.child(
                        div()
                            .text_color(color(theme::MUTED))
                            .child(format!("\u{2026} {} more lines", lines.len() - shown)),
                    )
                })
                .test_support(),
        );
    }
    // The inline diff of an edit, up to 12 lines; all of it once expanded.
    for (n, diff) in call.diffs.iter().enumerate() {
        let file =
            coris_git::diff_texts(&diff.path, diff.old_text.as_deref(), Some(&diff.new_text));
        let mut lines: Vec<(LineKind, String)> = Vec::new();
        for hunk in &file.hunks {
            for line in &hunk.lines {
                lines.push((line.kind, line.text.clone()));
            }
        }
        let limit = if item.expanded {
            lines.len()
        } else {
            lines.len().min(theme::INLINE_DIFF_LINES)
        };
        let mut block = div()
            .id(ElementId::Name(format!("tool-diff-{ix}-{n}").into()))
            .flex()
            .flex_col()
            .font_family(mono.clone())
            .text_size(size(theme::TEXT_SM))
            .border_t_1()
            .border_color(color(theme::BORDER));
        for (kind, text) in &lines[..limit] {
            let (mark, bg) = match kind {
                LineKind::Added => ("+", Some(theme::ADDED_BACKGROUND)),
                LineKind::Removed => ("-", Some(theme::REMOVED_BACKGROUND)),
                LineKind::Context => (" ", None),
            };
            block = block.child(
                div()
                    .px(size(theme::SPACE_12))
                    .whitespace_nowrap()
                    .when_some(bg, |d, bg| d.bg(color(bg)))
                    .child(format!("{mark} {text}")),
            );
        }
        if lines.len() > limit {
            let sid = sid.clone();
            block = block.child(
                div()
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_4))
                    .child(
                        link(
                            ElementId::Name(format!("tool-full-diff-{ix}-{n}").into()),
                            "Show full diff",
                        )
                        .on_click(act(shell, move |this, _, cx| {
                            this.toggle_entry(&sid, ix, cx)
                        }))
                        .test_support(),
                    ),
            );
        }
        frame = frame.child(block.test_support());
    }
    frame.test_support().into_any_element()
}

/// "Allowed once", "Always allowed", "Denied", "Cancelled".
fn outcome(state: &PermissionState) -> &'static str {
    match state {
        PermissionState::Pending => "",
        PermissionState::Decided { kind, .. } => match kind {
            PermissionOptionKind::AllowOnce => "Allowed once",
            PermissionOptionKind::AllowAlways => "Always allowed",
            PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways => "Denied",
        },
        PermissionState::Cancelled => "Cancelled",
    }
}

fn permission_element(
    ix: usize,
    request: &PermissionRequest,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    if request.state != PermissionState::Pending {
        return div()
            .id(eid("entry", ix))
            .child(
                div()
                    .id(eid("permission-outcome", ix))
                    .text_color(color(theme::MUTED))
                    .child(format!(
                        "{} \u{b7} {}",
                        request.title,
                        outcome(&request.state)
                    ))
                    .test_support(),
            )
            .test_support()
            .into_any_element();
    }
    let mut buttons = div().flex().flex_wrap().gap(size(theme::SPACE_8));
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    for (n, option) in request.options.iter().enumerate() {
        let (sid, request_id, option_id) = (sid.clone(), request.id, option.id.clone());
        let primary = Some(n) == first_allow;
        let button = div()
            .id(ElementId::Name(format!("permission-{ix}-{n}").into()))
            .h(size(theme::CONTROL_HEIGHT))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .cursor_pointer()
            .text_size(size(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .size(size(theme::NUMBER_HINT_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_CHIP))
                    .bg(color(theme::SUNKEN))
                    .text_color(color(theme::MUTED))
                    .text_size(size(theme::TEXT_XS))
                    .child(format!("{}", n + 1)),
            )
            .child(option.label.clone())
            .on_click(act(shell, move |this, _, cx| {
                this.agents.read(cx).decide(&sid, request_id, &option_id);
            }));
        buttons = buttons.child(
            if primary {
                button
                    .bg(color(theme::AGENT))
                    .border_color(color(theme::AGENT))
                    .text_color(color(theme::PANEL))
            } else {
                button
                    .bg(color(theme::ELEVATED))
                    .border_color(color(theme::BORDER_STRONG))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
            }
            .test_support(),
        );
    }
    // As the design words it: who asks, for what, then the command or the
    // file (relative to the session's folder); an edit's diff is in the
    // tool card above.
    let file = request.diffs.first().map(|d| {
        d.path
            .strip_prefix(&item.workdir)
            .unwrap_or(&d.path)
            .display()
            .to_string()
    });
    let title = match request.kind {
        PermissionKind::Command => format!("{} wants to run a command", item.agent),
        PermissionKind::Edit if file.is_some() => format!("{} wants to edit a file", item.agent),
        _ => request.title.clone(),
    };
    let detail = request.command.clone().or(file);
    div()
        .id(eid("entry", ix))
        .child(
            div()
                .id(eid("permission", ix))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .p(size(theme::SPACE_14))
                .border_1()
                .border_color(color(theme::APPROVAL_BORDER))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::APPROVAL_BACKGROUND))
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(detail.map(|text| {
                    div()
                        .py(size(theme::SPACE_8))
                        .px(size(theme::SPACE_10))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .bg(color(theme::SUNKEN))
                        .font_family(mono.clone())
                        .text_size(size(theme::TEXT_BASE))
                        .child(text)
                }))
                .child(buttons)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

fn notice_element(
    ix: usize,
    notice: &Notice,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let line = |text: String| {
        div()
            .id(eid("notice", ix))
            .text_color(color(theme::MUTED))
            .child(text)
            .test_support()
    };
    let boxed = |token: u32| {
        div()
            .id(eid("notice", ix))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .p(size(theme::NOTICE_PADDING))
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(token))
            .bg(color(theme::ELEVATED))
    };
    let actions = div().flex().gap(size(theme::SPACE_12));
    let body = match notice {
        Notice::Stopped => line("Stopped by you".into()).into_any_element(),
        Notice::StillStarting => line("Still starting\u{2026}".into()).into_any_element(),
        Notice::NewConversation => {
            line("\u{2014} New conversation \u{2014}".into()).into_any_element()
        }
        Notice::ContextLost => line(format!(
            "{} could not reload the earlier conversation; it continues without it.",
            item.agent
        ))
        .into_any_element(),
        Notice::TurnEnded { reason } => {
            line(format!("The turn ended: {reason}")).into_any_element()
        }
        Notice::Unsupported { kind, name } => {
            line(format!("{kind} \u{201c}{name}\u{201d} is not shown")).into_any_element()
        }
        Notice::Disconnected { stderr_hint } => {
            let sid = sid.clone();
            boxed(theme::BORDER_STRONG)
                .child(format!(
                    "Disconnected{}",
                    stderr_hint
                        .as_ref()
                        .map(|h| format!(": {h}"))
                        .unwrap_or_default()
                ))
                .child(
                    actions.child(
                        link(eid("notice-reconnect", ix), "Reconnect")
                            .on_click(act(shell, move |this, window, cx| {
                                this.session_menu_action(
                                    &sid,
                                    crate::sessions::MenuAction::Reconnect,
                                    window,
                                    cx,
                                )
                            }))
                            .test_support(),
                    ),
                )
                .test_support()
                .into_any_element()
        }
        Notice::Failed {
            reason,
            stderr_hint,
        } => {
            let (retry, term) = (sid.clone(), sid.clone());
            boxed(theme::DANGER)
                .child(div().text_color(color(theme::DANGER)).child(reason.clone()))
                .children(
                    stderr_hint
                        .clone()
                        .map(|h| div().text_color(color(theme::MUTED)).child(h)),
                )
                .child(
                    actions
                        .child(
                            link(eid("notice-retry", ix), "Retry")
                                .on_click(act(shell, move |this, window, cx| {
                                    this.session_menu_action(
                                        &retry,
                                        crate::sessions::MenuAction::Reconnect,
                                        window,
                                        cx,
                                    )
                                }))
                                .test_support(),
                        )
                        .child(
                            link(eid("notice-terminal", ix), "Open in terminal")
                                .on_click(act(shell, move |this, window, cx| {
                                    this.open_cli_terminal(&term, None, window, cx)
                                }))
                                .test_support(),
                        ),
                )
                .test_support()
                .into_any_element()
        }
        Notice::LoginNeeded { message, methods } => {
            let mut row = actions;
            for (n, method) in methods.iter().enumerate() {
                let sid = sid.clone();
                let method = method.clone();
                row = row.child(
                    link(
                        ElementId::Name(format!("login-{ix}-{n}").into()),
                        method.name.clone(),
                    )
                    .on_click(act(shell, move |this, window, cx| {
                        match &method.terminal_args {
                            Some(args) => this.login_in_terminal(&sid, args.clone(), window, cx),
                            None => this.agents.read(cx).authenticate(&sid, &method.id),
                        }
                    }))
                    .test_support(),
                );
            }
            boxed(theme::WARNING)
                .child("Login needed")
                .child(div().text_color(color(theme::MUTED)).child(message.clone()))
                .child(row)
                .test_support()
                .into_any_element()
        }
        Notice::CannotResume => {
            let sid = sid.clone();
            boxed(theme::BORDER_STRONG)
                .child("Cannot continue this conversation")
                .child(
                    actions.child(
                        link(eid("notice-new-conversation", ix), "Start new conversation")
                            .on_click(act(shell, move |this, window, cx| {
                                this.start_new_conversation(&sid, window, cx)
                            }))
                            .test_support(),
                    ),
                )
                .test_support()
                .into_any_element()
        }
    };
    div()
        .id(eid("entry", ix))
        .child(body)
        .test_support()
        .into_any_element()
}

fn summary_element(
    ix: usize,
    turn: u32,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let (mut added, mut removed) = (0, 0);
    for file in &item.review {
        added += file.diff.added;
        removed += file.diff.removed;
    }
    let pending = item
        .review
        .iter()
        .flat_map(|f| &f.states)
        .any(|s| *s == HunkState::Pending);
    let (s1, s2, s3) = (sid.clone(), sid.clone(), sid.clone());
    let mut bar = div()
        .id(eid("turn-summary", ix))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_14))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::ELEVATED))
        .text_size(size(theme::TEXT_BASE))
        .child(format!(
            "{} file{} changed",
            item.review.len(),
            if item.review.len() == 1 { "" } else { "s" }
        ))
        .child(
            div()
                .text_color(color(theme::SUCCESS))
                .child(format!("+{added}")),
        )
        .child(
            div()
                .text_color(color(theme::DANGER))
                .child(format!("\u{2212}{removed}")),
        )
        .child(div().flex_1())
        .child(
            link("show-changes".into(), "Show changes")
                .on_click(act(shell, |this, _, cx| {
                    this.select_right(crate::RightTab::Changes, cx)
                }))
                .test_support(),
        );
    if pending {
        bar = bar
            .child(
                link(eid("summary-review", ix), "Review")
                    .on_click(act(shell, move |this, _, cx| {
                        this.toggle_entry(&s1, ix, cx)
                    }))
                    .test_support(),
            )
            .child(
                link(eid("summary-keep", ix), "Keep all")
                    .on_click(act(shell, move |this, _, cx| {
                        this.keep_review(&s2, turn, None, None, cx)
                    }))
                    .test_support(),
            )
            .child(
                link(eid("summary-reject", ix), "Reject all")
                    .on_click(act(shell, move |this, window, cx| {
                        this.reject_review(&s3, turn, None, None, window, cx)
                    }))
                    .test_support(),
            );
    } else if let Some(outcome) = &item.outcome {
        bar = bar.child(
            div()
                .id(eid("summary-outcome", ix))
                .text_color(color(theme::MUTED))
                .child(outcome.clone())
                .test_support(),
        );
    }
    let mut out = div()
        .id(eid("entry", ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .child(bar.test_support());
    if item.expanded && pending {
        // The turn's review: each file's hunks with Keep and Reject.
        for (f, file) in item.review.iter().enumerate() {
            let path = file.path.clone();
            let (p1, p2, k, r) = (path.clone(), path.clone(), sid.clone(), sid.clone());
            let mut block = div()
                .id(ElementId::Name(format!("review-file-{ix}-{f}").into()))
                .flex()
                .flex_col()
                .border_1()
                .border_color(color(theme::BORDER))
                .rounded(size(theme::RADIUS_CARD))
                .overflow_hidden()
                .child(
                    div()
                        .h(size(theme::REVIEW_HUNK_HEADER_HEIGHT))
                        .px(size(theme::SPACE_10))
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_10))
                        .bg(color(theme::PANEL))
                        .child(
                            div().flex_1().font_family(mono.clone()).child(
                                path.strip_prefix(&item.workdir)
                                    .unwrap_or(&path)
                                    .display()
                                    .to_string(),
                            ),
                        )
                        .child(
                            link(
                                ElementId::Name(format!("review-keep-file-{ix}-{f}").into()),
                                "Keep",
                            )
                            .on_click(act(shell, move |this, _, cx| {
                                this.keep_review(&k, turn, Some(p1.clone()), None, cx)
                            }))
                            .test_support(),
                        )
                        .child(
                            link(
                                ElementId::Name(format!("review-reject-file-{ix}-{f}").into()),
                                "Reject",
                            )
                            .on_click(act(shell, move |this, window, cx| {
                                this.reject_review(&r, turn, Some(p2.clone()), None, window, cx)
                            }))
                            .test_support(),
                        ),
                );
            for (h, hunk) in file.diff.hunks.iter().enumerate() {
                let state = file.states.get(h).copied().unwrap_or(HunkState::Pending);
                let (p1, p2, k, r) = (path.clone(), path.clone(), sid.clone(), sid.clone());
                let mut header = div()
                    .h(size(theme::REVIEW_HUNK_HEADER_HEIGHT))
                    .px(size(theme::SPACE_10))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .border_t_1()
                    .border_color(color(theme::BORDER))
                    .font_family(mono.clone())
                    .text_color(color(theme::MUTED))
                    .child(div().flex_1().truncate().child(hunk.header.clone()));
                header = match state {
                    HunkState::Pending => header
                        .child(
                            link(
                                ElementId::Name(format!("review-keep-{ix}-{f}-{h}").into()),
                                "Keep",
                            )
                            .on_click(act(shell, move |this, _, cx| {
                                this.keep_review(&k, turn, Some(p1.clone()), Some(h), cx)
                            }))
                            .test_support(),
                        )
                        .child(
                            link(
                                ElementId::Name(format!("review-reject-{ix}-{f}-{h}").into()),
                                "Reject",
                            )
                            .on_click(act(shell, move |this, window, cx| {
                                this.reject_review(&r, turn, Some(p2.clone()), Some(h), window, cx)
                            }))
                            .test_support(),
                        ),
                    HunkState::Kept => header.child("Kept"),
                    HunkState::Rejected => header.child("Rejected"),
                };
                block = block.child(header);
                for line in &hunk.lines {
                    let (mark, bg) = match line.kind {
                        LineKind::Added => ("+", Some(theme::ADDED_BACKGROUND)),
                        LineKind::Removed => ("-", Some(theme::REMOVED_BACKGROUND)),
                        LineKind::Context => (" ", None),
                    };
                    block = block.child(
                        div()
                            .px(size(theme::SPACE_10))
                            .whitespace_nowrap()
                            .font_family(mono.clone())
                            .text_size(size(theme::TEXT_SM))
                            .when_some(bg, |d, bg| d.bg(color(bg)))
                            .child(format!("{mark} {}", line.text)),
                    );
                }
            }
            out = out.child(block.test_support());
        }
    }
    out.test_support().into_any_element()
}

impl Shell {
    /// Expands or collapses a thought, a tool call or a review.
    pub(crate) fn toggle_entry(&mut self, id: &SessionId, ix: usize, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                if !s.expanded.remove(&ix) {
                    s.expanded.insert(ix);
                }
                s.list.splice(ix..ix + 1, 1);
            }
            cx.notify();
        });
    }

    /// Keys on the chat while the composer is empty (US3.8): a number picks
    /// that option of the oldest pending request, ⏎ the first allow, Esc
    /// the first reject; without a request Esc stops the turn (US5.1).
    pub(crate) fn chat_key(
        &mut self,
        id: &SessionId,
        composer: &Entity<TextareaState>,
        key: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // An open popup takes Esc.
        if key == "escape" && self.close_composer_menu(id, cx) {
            return true;
        }
        if !composer.read(cx).value().is_empty() {
            return false;
        }
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return false;
        };
        if let Some(request) = session.pending_request() {
            let option = match key {
                "enter" => request.options.iter().find(|o| o.kind.allows()),
                "escape" => request.options.iter().find(|o| !o.kind.allows()),
                digit => digit
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .and_then(|n| request.options.get(n - 1)),
            };
            if let Some(option) = option {
                agents.decide(id, request.id, &option.id);
                return true;
            }
            return false;
        }
        if key == "escape" && session.info.state.is_live_turn() {
            agents.cancel(id);
            return true;
        }
        false
    }

    /// "Start new conversation": forget the agent's session and open a new
    /// one in the same row.
    pub(crate) fn start_new_conversation(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let result = self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.info.agent_session_id = None;
            }
            a.reconnect(id, true, cx)
        });
        if let Err(message) = result {
            window.push_notification(
                gpui_kit::component::notification::Notification::warning(message),
                cx,
            );
        }
    }

    /// Keep: a hunk, a file or the whole turn.
    pub(crate) fn keep_review(
        &mut self,
        id: &SessionId,
        turn: u32,
        path: Option<PathBuf>,
        hunk: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                let paths: Vec<PathBuf> = match &path {
                    Some(p) => vec![p.clone()],
                    None => s.review.files(turn).into_iter().map(|f| f.path).collect(),
                };
                for p in paths {
                    s.review.keep(turn, &p, hunk);
                }
                s.info.changes = s.review.tally();
                if s.review.pending(turn) == 0 {
                    s.review_outcome.insert(turn, "Kept".into());
                }
                s.list.remeasure();
            }
            a.mark_dirty(id);
            cx.notify();
        });
    }

    /// Reject: reverts a hunk, a file or the turn on disk, through the open
    /// buffer when there is one. A hunk the user changed since no longer
    /// applies and is left alone (US3a.6).
    pub(crate) fn reject_review(
        &mut self,
        id: &SessionId,
        turn: u32,
        path: Option<PathBuf>,
        hunk: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let current = |shell: &Shell, cx: &App, p: &Path| -> Option<String> {
            let editors = shell.editors.read(cx);
            match editors.find(p).and_then(|d| editors.text(d, cx)) {
                Some(text) => Some(text),
                None => std::fs::read_to_string(p).ok(),
            }
        };
        let paths: Vec<PathBuf> = match &path {
            Some(p) => vec![p.clone()],
            None => self
                .agents
                .read(cx)
                .session(id)
                .map(|s| s.review.files(turn).into_iter().map(|f| f.path).collect())
                .unwrap_or_default(),
        };
        let texts: Vec<(PathBuf, Option<String>)> = paths
            .iter()
            .map(|p| (p.clone(), current(self, cx, p)))
            .collect();
        let total: usize = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.review.files(turn).iter().map(|f| f.states.len()).sum())
            .unwrap_or(0);
        let results = self.agents.update(cx, |a, _| {
            let Some(s) = a.session_mut(id) else {
                return Vec::new();
            };
            texts
                .iter()
                .map(|(p, text)| (p.clone(), s.review.reject(turn, p, hunk, text.as_deref())))
                .collect::<Vec<_>>()
        });
        for (p, result) in results {
            match result {
                Ok(Some(text)) => {
                    let open = self.editors.read(cx).find(&p);
                    let written = match open {
                        Some(doc) => self
                            .editors
                            .update(cx, |e, cx| e.write_through(doc, text.clone(), window, cx)),
                        None => std::fs::write(&p, &text).map_err(|e| e.to_string()),
                    };
                    if let Err(e) = written {
                        window.push_notification(
                            gpui_kit::component::notification::Notification::warning(format!(
                                "Could not write {}: {e}",
                                p.display()
                            )),
                            cx,
                        );
                    }
                }
                Ok(None) => {
                    let _ = std::fs::remove_file(&p);
                }
                Err(no) => window.push_notification(
                    gpui_kit::component::notification::Notification::warning(no.to_string()),
                    cx,
                ),
            }
        }
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.info.changes = s.review.tally();
                if s.review.pending(turn) == 0 {
                    let rejected: usize = s
                        .review
                        .files(turn)
                        .iter()
                        .flat_map(|f| f.states.clone())
                        .filter(|st| *st == HunkState::Rejected)
                        .count();
                    s.review_outcome
                        .insert(turn, format!("Rejected {rejected} of {total} hunks"));
                }
                s.list.remeasure();
            }
            a.mark_dirty(id);
            cx.notify();
        });
    }
}
