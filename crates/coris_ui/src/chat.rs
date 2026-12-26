//! Center column: the tab bar, then the chat, the terminal or the open file.

use std::path::{Path, PathBuf};

use coris_agent::{
    Entry, Notice, PermissionKind, PermissionOptionKind, PermissionRequest, PermissionState,
    PlanStatus, SendState, SessionId, SessionState, ToolCall, ToolGroup, ToolStatus,
};
use coris_git::LineKind;
use gpui_kit::component::input::{self, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity, Window, canvas, deferred, div, list, px,
};

use crate::agent_sessions::AgentSessions;
use crate::diagrams;
use crate::diff_view::DiffTabInfo;
use crate::editor::{self, TabInfo};
use crate::icons::{Codicon, codicon};
use crate::split::{self, DraggedSession};
use crate::terminals::TerminalList;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, worktree_icon};
use crate::{CenterTab, Shell, composer};

/// One editor group's tab bar (`011` US4): which tabs it shows and which
/// one is active.
pub struct GroupBar<'a> {
    pub ix: usize,
    pub main: bool,
    pub active: CenterTab,
    /// The focused group's active tab has the blue top line.
    pub focused: bool,
    pub tabs: &'a [TabInfo],
    pub diff_tabs: &'a [DiffTabInfo],
    pub merge_tabs: &'a [crate::merge_view::MergeTabInfo],
    pub plan_tabs: &'a [crate::plan_tab::PlanTabInfo],
    pub diagram_tabs: &'a [crate::diagram_tab::DiagramTabInfo],
    pub results_tabs: &'a [crate::results_tab::ResultsTabInfo],
    pub output_tabs: &'a [crate::task_output::OutputTabInfo],
    pub contents_tabs: &'a [crate::folder_contents::page::ContentsTabInfo],
    /// The active merge or diff tab's title toolbar (`032`, `041`).
    pub title_toolbar: Option<AnyElement>,
    /// The Chat tab shows the new session draft.
    pub draft: bool,
    pub graph: bool,
    pub rebase: bool,
    pub settings: bool,
    /// The Compare tab's task title, while it is open (`066`).
    pub compare: Option<String>,
    /// The session split, while open: whether it shows the right sidebar.
    pub split: Option<bool>,
    pub scroll: &'a ScrollHandle,
}

/// One group of the center column: its tab bar, then `content`.
pub fn render(
    bar: GroupBar,
    content: AnyElement,
    terminals: &TerminalList,
    agents: &Entity<AgentSessions>,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    // What the Chat and Terminal tabs carry when dragged (`011` R8).
    let drags = {
        let a = agents.read(cx);
        let chat = a.selected_id().and_then(|id| DraggedSession::of(a, id));
        let terminal = terminals
            .active_tab()
            // A chat session's CLI is not a terminal session (`012` US1).
            .filter(|t| !t.bound)
            .and_then(|t| t.session.as_ref())
            .and_then(|id| DraggedSession::of(a, id));
        (chat, terminal)
    };
    let (ix, main) = (bar.ix, bar.main);
    let id = if main {
        ElementId::Name("center".into())
    } else {
        ElementId::Name(format!("center-group-{ix}").into())
    };
    div()
        .id(id)
        .relative()
        .size_full()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .child(tab_bar(bar, drags, cx))
        .child(div().flex_1().min_h_0().flex().flex_col().child(content))
        .when(main, |group| {
            group
                .child(split::drop_zone(false, cx))
                .child(split::drop_zone(true, cx))
        })
        .children(crate::groups_view::drop_zones(ix, cx))
}

fn tab_bar(
    bar: GroupBar,
    (chat_drag, terminal_drag): (Option<DraggedSession>, Option<DraggedSession>),
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let GroupBar {
        ix,
        main,
        active,
        focused,
        tabs,
        diff_tabs,
        merge_tabs,
        plan_tabs,
        diagram_tabs,
        results_tabs,
        output_tabs,
        contents_tabs,
        title_toolbar,
        draft,
        graph,
        rebase,
        settings,
        compare,
        split,
        scroll,
    } = bar;
    let mut files = div()
        .id(ElementId::Name(if main {
            "file-tabs".into()
        } else {
            format!("file-tabs-{ix}").into()
        }))
        .min_w_0()
        .flex()
        .overflow_x_scroll()
        .track_scroll(scroll);
    for tab in tabs {
        files = files.child(file_tab(tab, active, focused, cx));
    }
    for tab in diff_tabs {
        files = files.child(diff_tab(tab, active, focused, cx));
    }
    for tab in merge_tabs {
        files = files.child(merge_tab(tab, active, focused, cx));
    }
    for tab in plan_tabs {
        let base = center_tab(CenterTab::Plan(tab.id), active, focused, cx);
        files = files.child(crate::plan_tab::tab(tab, base, cx));
    }
    for tab in diagram_tabs {
        let base = center_tab(CenterTab::Diagram(tab.id), active, focused, cx);
        files = files.child(crate::diagram_tab::tab(tab, base, cx));
    }
    for tab in results_tabs {
        let base = center_tab(CenterTab::Results(tab.id), active, focused, cx);
        files = files.child(crate::results_tab::tab(tab, base, cx));
    }
    for tab in output_tabs {
        files = files.child(output_tab(tab, active, focused, cx));
    }
    for tab in contents_tabs {
        let base = center_tab(CenterTab::Contents(tab.id), active, focused, cx);
        files = files.child(crate::folder_contents::page::tab(tab, base, cx));
    }
    // "Split right" acts on the group's active tab; on Chat it is the
    // session split of User Story 1.
    let split_id = if main {
        "split-right".to_string()
    } else {
        format!("split-right-{ix}")
    };
    div()
        .h(theme::height(theme::TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(theme::text(theme::TEXT_TAB))
        .map(|bar| crate::groups_view::bar_drop(bar, ix, cx))
        .when(main, |bar| {
            bar.child(
                center_tab(CenterTab::Chat, active, focused, cx)
                    .map(|tab| {
                        if draft {
                            // The draft's tab: italic, a hollow dot and a
                            // close mark (`027` US1b.1, US1b.11).
                            tab.italic()
                                .child(
                                    div()
                                        .size(size(theme::DOT_SIZE))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(color(theme::MUTED)),
                                )
                                .child("New session")
                                .child(
                                    div()
                                        .id("draft-close")
                                        .ml(size(theme::SPACE_4))
                                        .text_color(color(theme::MUTED))
                                        .cursor_pointer()
                                        .child("\u{d7}")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.close_draft(cx);
                                        }))
                                        .test_support(),
                                )
                        } else {
                            tab.child(dot(theme::AGENT, theme::DOT_SIZE))
                                .child("Chat")
                                .when_some(chat_drag, draggable)
                        }
                    })
                    .test_support(),
            )
            .child(
                center_tab(CenterTab::Terminal, active, focused, cx)
                    .child("Terminal")
                    .when_some(terminal_drag, draggable)
                    .test_support(),
            )
        })
        .when(graph, |bar| {
            bar.child(
                center_tab(CenterTab::Graph, active, focused, cx)
                    .child("Git Graph")
                    .map(|tab| {
                        crate::groups_view::draggable_tab(tab, CenterTab::Graph, "Git Graph")
                    })
                    .test_support(),
            )
        })
        .when(rebase, |bar| {
            bar.child(
                center_tab(CenterTab::Rebase, active, focused, cx)
                    .child(codicon(
                        Codicon::ListFlat,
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
        .when_some(compare, |bar, title| {
            bar.child(
                center_tab(CenterTab::Compare, active, focused, cx)
                    .child(format!("Compare \u{b7} {title}"))
                    .child(
                        div()
                            .id("center-tab-Compare-close")
                            .ml(size(theme::SPACE_4))
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .child("\u{d7}")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.close_compare(cx);
                            }))
                            .test_support(),
                    )
                    .test_support(),
            )
        })
        .when(settings, |bar| {
            bar.child(
                center_tab(CenterTab::Settings, active, focused, cx)
                    .child("Settings")
                    .child(
                        div()
                            .id("center-tab-Settings-close")
                            .ml(size(theme::SPACE_4))
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .child("\u{d7}")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.close_settings(cx);
                            }))
                            .test_support(),
                    )
                    .test_support(),
            )
        })
        .child(files)
        .child(div().flex_1())
        .children(title_toolbar)
        // The Settings tab has no split controls; the merge and diff tabs
        // split from their More Actions menu.
        .when(
            active != CenterTab::Settings
                && !matches!(active, CenterTab::Merge(_) | CenterTab::Diff(_)),
            |bar| {
                bar.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(size(theme::SPACE_12))
                        .px(size(theme::SPACE_14))
                        .text_color(color(theme::MUTED))
                        .map(|row| match split.filter(|_| main) {
                            None => row.child(
                                div()
                                    .id(ElementId::Name(split_id.into()))
                                    .cursor_pointer()
                                    .child("Split right")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.split_group_right(ix, window, cx)
                                        },
                                    ))
                                    .test_support(),
                            ),
                            Some(sidebar) => row
                                .child(
                                    div()
                                        .id("close-split")
                                        .cursor_pointer()
                                        .text_color(color(theme::PRIMARY))
                                        .child("Close split")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.close_split(cx)
                                        }))
                                        .test_support(),
                                )
                                .when(!sidebar, |row| {
                                    row.child(
                                        div()
                                            .id("show-sidebar")
                                            .cursor_pointer()
                                            .child("Show sidebar")
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.show_split_sidebar(cx)
                                            }))
                                            .test_support(),
                                    )
                                }),
                        })
                        .when(main && split.is_none(), |row| row.child("+")),
                )
            },
        )
}

/// Lets a tab or a row carry its session to an edge of the center column.
pub(crate) fn draggable(element: Stateful<Div>, drag: DraggedSession) -> Stateful<Div> {
    element.on_drag(drag, |drag, _, _, cx| {
        gpui_kit::AppContext::new(cx, |_| drag.clone())
    })
}

/// The tab of an open file: its name, a dot while it has unsaved changes,
/// and a close mark. A pinned tab shrinks to its file icon (`018` FR-019).
fn file_tab(
    tab: &TabInfo,
    active: CenterTab,
    focused: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::File(id);
    div()
        .relative()
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                this.open_tab_menu(CenterTab::File(id), event.position, cx)
            }),
        )
        // A middle click closes the tab, as in an editor (`037`).
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _: &gpui_kit::MouseDownEvent, window, cx| {
                this.request_close(id, window, cx)
            }),
        )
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
            this.bg(color(theme::BACKGROUND)).when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(size(theme::INDICATOR_THICKNESS))
                        .bg(color(theme::PRIMARY)),
                )
            })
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
                .when(tab.preview, |this| this.italic())
                .map(|this| {
                    if tab.pinned {
                        // The label is "<name>" or "<parent>/<name>".
                        let name = tab.label.rsplit('/').next().unwrap_or_default();
                        this.child(crate::icons::material(crate::icons::file_icon(name)))
                    } else {
                        this.child(tab.label.clone())
                    }
                })
                .when_some(tab.change, |this, kind| {
                    let letter = coris_git::status_letter(kind).to_string();
                    this.child(
                        div()
                            .id(ElementId::Name(format!("tab-status-{}", id.0).into()))
                            .aria_label(letter.clone())
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(crate::git_panel::kind_color(kind)))
                            .child(letter)
                            .test_support(),
                    )
                })
                .when(tab.modified, |this| {
                    this.child(
                        dot(theme::WARNING, theme::DOT_SIZE)
                            .id(ElementId::Name(format!("tab-dot-{}", id.0).into()))
                            .test_support(),
                    )
                })
                // A double click keeps a preview tab open (`010` US2).
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if event.click_count() == 2 {
                        this.editors.update(cx, |e, cx| e.keep_open(id, cx));
                    }
                    this.select_doc(id, window, cx)
                }))
                .map(|tab_el| {
                    crate::groups_view::draggable_tab(tab_el, CenterTab::File(id), &tab.label)
                })
                .test_support(),
        )
        .when(!tab.pinned, |this| {
            this.child(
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
        })
}

/// The tab of an open diff: its label and a close mark.
fn diff_tab(
    tab: &DiffTabInfo,
    active: CenterTab,
    focused: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = tab.id;
    let is_active = active == CenterTab::Diff(id);
    div()
        .relative()
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _: &gpui_kit::MouseDownEvent, _, cx| this.close_diff(id, cx)),
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                this.open_tab_menu(CenterTab::Diff(id), event.position, cx)
            }),
        )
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
            this.bg(color(theme::BACKGROUND)).when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(size(theme::INDICATOR_THICKNESS))
                        .bg(color(theme::PRIMARY)),
                )
            })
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
                .map(|tab_el| {
                    crate::groups_view::draggable_tab(tab_el, CenterTab::Diff(id), &tab.label)
                })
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

/// A merge editor tab (`032` US1.1): the merge icon, "Merging: <file>" in
/// `danger`, a bold `!`, the unsaved dot and a close mark.
fn merge_tab(
    tab: &crate::merge_view::MergeTabInfo,
    active: CenterTab,
    focused: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = tab.id;
    let tab_id = CenterTab::Merge(id);
    center_tab(tab_id, active, focused, cx)
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _: &gpui_kit::MouseDownEvent, window, cx| {
                this.request_close_merges(vec![id], window, cx)
            }),
        )
        .child(codicon(
            Codicon::GitMerge,
            theme::ICON_SIZE_SMALL - 1.,
            theme::DANGER,
        ))
        .child(
            div()
                .text_color(color(theme::DANGER))
                .child(format!("Merging: {}", tab.name)),
        )
        .child(
            div()
                .text_color(color(theme::DANGER))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .child("!"),
        )
        .when(tab.dirty, |el| {
            el.child(dot(theme::FOREGROUND, theme::DOT_SIZE_SMALL))
        })
        .child(
            div()
                .id(ElementId::Name(format!("close-merge-{}", id.0).into()))
                .ml(size(theme::SPACE_4))
                .text_color(color(theme::MUTED))
                .cursor_pointer()
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.request_close_merges(vec![id], window, cx);
                }))
                .test_support(),
        )
        .test_support()
}

/// The tab of a background task's output (`073` US4).
fn output_tab(
    tab: &crate::task_output::OutputTabInfo,
    active: CenterTab,
    focused: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = tab.id;
    center_tab(CenterTab::TaskOutput(id), active, focused, cx)
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _: &gpui_kit::MouseDownEvent, _, cx| {
                this.close_task_output(id, cx)
            }),
        )
        .map(|el| crate::groups_view::draggable_tab(el, CenterTab::TaskOutput(id), &tab.title))
        .aria_label(tab.title.clone())
        .child(codicon(
            Codicon::Output,
            theme::ICON_SIZE_SMALL,
            theme::PRIMARY,
        ))
        .child(
            div()
                .max_w(size(theme::OUTPUT_TAB_MAX_WIDTH))
                .truncate()
                .child(tab.title.clone()),
        )
        .child(
            div()
                .id(ElementId::Name(format!("close-output-{}", id.0).into()))
                .ml(size(theme::SPACE_4))
                .text_color(color(theme::MUTED))
                .cursor_pointer()
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_task_output(id, cx);
                }))
                .test_support(),
        )
        .test_support()
}

/// A tab of the center column: bright with a top bar when active.
fn center_tab(
    tab: CenterTab,
    active: CenterTab,
    focused: bool,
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
            this.bg(color(theme::BACKGROUND)).when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(size(theme::INDICATOR_THICKNESS))
                        .bg(color(theme::PRIMARY)),
                )
            })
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
    /// For the last turn summary with changes: the session's undecided
    /// changes, drawn as the chat's bar while any is left (`030` FR-013).
    changes: Option<coris_agent::ChangeTally>,
    workdir: PathBuf,
    /// The folders added to the session (`085`): a path in one starts with
    /// its name.
    folders: Vec<PathBuf>,
    /// The agent runs a newer adapter than the one Coris pins (`061`).
    above_pin: bool,
    /// The agent chats with the installed `claude` (`062`).
    installed_claude: bool,
    /// On the timeline: whether the entries before and after are too.
    timeline: Option<(bool, bool)>,
    /// For a tool call: its place in its group.
    group: Option<GroupPlace>,
    /// The session waits for a permission decision.
    waiting: bool,
    /// For the question that waits: the draft and where the keys go.
    question: Option<crate::question_card::CardState>,
    /// Copy shows its check.
    copied: bool,
    /// On a finished turn's first tool call: "Completed N steps in T".
    header: Option<TurnHeader>,
    /// Before a completed compaction: the context no longer holds it.
    dimmed: bool,
    /// The turn's last reply: its time stays visible (US2.3).
    last_reply: bool,
    /// In a side chat: answers offer Insert, the footer names no agent or
    /// model, and messages cannot be edited (`029`).
    side: bool,
    /// For a sub-agent's call: its block (`049`).
    subagent: Option<crate::subagents::Subagent>,
    /// Over the first sub-agent of a turn that started two or more: all of
    /// them.
    subagent_group: Option<Vec<crate::subagents::Subagent>>,
    /// For the call of a background task: its card (`073`).
    task: Option<crate::background_tasks::Shown>,
    /// For a user message: what its toolbar offers (`064` FR-004).
    actions: MessageActions,
    /// The part of a split its session does (`090`).
    part: Option<coris_agent::split::PartOf>,
    /// The message is being edited in place (`064` US2).
    editing: Option<crate::agent_sessions::InlineEdit>,
    /// For an earlier attempt: the lines its turns added and removed.
    attempt_lines: (usize, usize),
    /// For the agent's plan: what its card shows (`069`).
    plan: Option<crate::plan_card::CardState>,
    /// The other ways to approve the plan are listed.
    plan_menu: bool,
    /// For a code review: what its card shows (`087`).
    review: Option<crate::review_card::CardState>,
    session: Option<crate::session_messages::CardState>,
    /// For the line about the tests after the turn (`082`).
    tests: Option<crate::tests_line::CardState>,
    /// The room for an entry, across (`088`).
    column: Pixels,
}

/// The buttons a user message's toolbar shows besides Copy (`064`).
#[derive(Clone, Copy, Default)]
struct MessageActions {
    edit: bool,
    restore: bool,
    fork: bool,
}

/// The line that opens a finished turn's steps (US2.4).
#[derive(Clone)]
struct TurnHeader {
    first: usize,
    steps: u32,
    secs: u64,
    folded: bool,
}

/// What follows is not part of the turn before: a message, or the agent
/// going on by itself (`073` US5).
fn opens_turn(entry: &Entry) -> bool {
    matches!(entry, Entry::User { .. } | Entry::SelfStarted { .. })
}

/// The finished turn a tool call at `ix` belongs to: its first tool call
/// and its `TurnEnd`. None while the turn runs.
fn turn_tools(entries: &[Entry], ix: usize) -> Option<(usize, usize)> {
    let start = entries[..ix]
        .iter()
        .rposition(opens_turn)
        .map_or(0, |i| i + 1);
    let end = ix
        + entries[ix..]
            .iter()
            .position(|e| opens_turn(e) || matches!(e, Entry::TurnEnd { .. }))?;
    matches!(entries[end], Entry::TurnEnd { .. }).then_some(())?;
    // A sub-agent's own calls are drawn in its block (`049`), a plan's with
    // the plan (`069`).
    let plan_calls = coris_agent::plan::plan_calls(&entries[start..end]);
    let first = (start..end).find(|&i| {
        matches!(&entries[i], Entry::Tool(t)
            if t.parent.is_none() && !plan_calls.contains(&t.id.as_str()))
    })?;
    Some((first, end))
}

/// Where a tool call sits in its run of consecutive tool calls.
enum GroupPlace {
    /// The first call draws the group's line, and its own row when open.
    First {
        group: ToolGroup,
        calls: Vec<ToolCall>,
        open: bool,
    },
    /// Another call: its row when the group is open, else nothing.
    Member { last: bool },
}

/// Entries drawn on the timeline (`Main.dc.html` @ `33b7fe5`); a decided
/// permission request stays on it as its outcome line, a pending one is
/// the card under it.
fn on_timeline(entry: &Entry) -> bool {
    match entry {
        Entry::Agent { .. } | Entry::Thought { .. } | Entry::Plan { .. } | Entry::Tool(_) => true,
        Entry::Permission(request) => request.state != PermissionState::Pending,
        _ => false,
    }
}

/// A click handler that runs `f` on the shell.
pub(crate) fn act(
    shell: &WeakEntity<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let shell = shell.clone();
    move |_, window, cx| {
        shell.update(cx, |this, cx| f(this, window, cx)).ok();
    }
}

pub(crate) fn eid(prefix: &str, ix: usize) -> ElementId {
    ElementId::Name(format!("{prefix}-{ix}").into())
}

pub(crate) fn link(id: ElementId, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(color(theme::PRIMARY))
        .child(label.into())
}

/// The chat of session `id`: its transcript, then its composer. In a pane of
/// the split (`011`), the pane's header replaces the title row.
/// Where a chat is drawn: the Chat tab, a pane of the session split, or a
/// side chat's panel beside either (`029`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatKind {
    Main,
    Pane,
    Side,
}

/// What a side chat's border drag carries.
#[derive(Clone, Debug)]
pub(crate) struct SideChatDrag;

/// The chat of `id`, with its side chat's panel on its right when one is
/// open (`029` US1.3).
pub(crate) fn chat(
    agents: Entity<AgentSessions>,
    id: Option<&SessionId>,
    kind: ChatKind,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let view = chat_view(agents.clone(), id, kind, cx);
    // A sub-agent's transcript takes the side chat's place (`049` US4).
    let subagent = id.filter(|_| kind != ChatKind::Side).and_then(|id| {
        let a = agents.read(cx);
        let s = a.session(id)?;
        let call = s.conversation.tool_call(s.subagent_pane.as_deref()?)?;
        let agent = crate::subagents::Subagent::of(call, &s.conversation, false)?;
        let tasks: Vec<_> = agent
            .steps
            .iter()
            .filter_map(|step| crate::background_tasks::card_of(a, s, &step.id))
            .collect();
        Some((id.clone(), agent, tasks))
    });
    if let Some((main, agent, tasks)) = subagent {
        let (shell, mono) = (cx.entity().downgrade(), Fonts::mono(cx));
        return div()
            .id("chat-with-subagent")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .child(view)
            .child(
                div()
                    .id("subagent-panel")
                    .w(size(theme::SIDE_CHAT_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .bg(color(theme::PANEL))
                    .border_l_1()
                    .border_color(color(theme::BORDER))
                    .child(crate::subagents::pane(&agent, &tasks, &shell, &main, &mono))
                    .test_support(),
            )
            .into_any_element();
    }
    let panel = id.filter(|_| kind != ChatKind::Side).and_then(|id| {
        let side = agents.read(cx).side_chat(id)?;
        Some((id.clone(), side.view.info.id.clone(), side.width))
    });
    let Some((main, side_id, width)) = panel else {
        return view;
    };
    let side = chat_view(agents, Some(&side_id), ChatKind::Side, cx);
    let drag_main = main.clone();
    div()
        .id("chat-with-side")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .on_drag_move(cx.listener(
            move |this, event: &gpui_kit::DragMoveEvent<SideChatDrag>, _, cx| {
                let wanted = f32::from(event.bounds.right() - event.event.position.x);
                this.agents.update(cx, |a, cx| {
                    a.resize_side_chat(&drag_main, wanted, cx);
                });
            },
        ))
        .child(view)
        .child(
            div()
                .id("side-chat")
                .relative()
                .w(px(width))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .bg(color(theme::PANEL))
                .border_l_1()
                .border_color(color(theme::BORDER))
                .child(
                    gpui_kit::component::resizable::resize_handle::<
                        SideChatDrag,
                        crate::panels::NoGhost,
                    >("side-chat-resize", gpui_kit::Axis::Horizontal)
                    .inside(gpui_kit::component::resizable::HandleEdge::Leading)
                    .on_drag(SideChatDrag, |_, _, _, cx| {
                        gpui_kit::AppContext::new(cx, |_| crate::panels::NoGhost)
                    }),
                )
                .child(side)
                .test_support(),
        )
        .into_any_element()
}

fn chat_view(
    agents: Entity<AgentSessions>,
    id: Option<&SessionId>,
    kind: ChatKind,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let side = kind == ChatKind::Side;
    let data = {
        let a = agents.read(cx);
        id.and_then(|id| a.session(id)).map(|s| {
            (
                s.info.clone(),
                s.composer.clone(),
                s.list.clone(),
                s.menu,
                a.still_starting.contains(&s.info.agent_id)
                    && s.info.state == SessionState::Starting,
                (s.command_pick, s.command_scroll.clone()),
                (
                    s.selection_menu.clone(),
                    s.attachments.clone(),
                    s.mention.clone(),
                    s.gone.clone(),
                ),
                s.conversation
                    .running_subagents()
                    .into_iter()
                    .filter_map(|c| crate::subagents::Subagent::of(c, &s.conversation, false))
                    .collect::<Vec<_>>(),
                s.tasks.running_count(),
            )
        })
    };
    let Some((
        info,
        composer,
        list_state,
        menu,
        still_starting,
        (pick, scroll),
        (selection, attached, mention, gone),
        subagents,
        running_tasks,
    )) = data
    else {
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
    let shown_row = agents
        .read(cx)
        .session(&info.id)
        .and_then(|s| s.review_views.shown_row);
    // Saved findings are followed when their session first shows (`087`).
    if agents
        .read(cx)
        .session(&info.id)
        .is_some_and(|s| s.review_views.wants_places() && s.reviews().next().is_some())
    {
        let (shell, shown) = (cx.entity().downgrade(), info.id.clone());
        cx.defer(move |cx| {
            shell
                .update(cx, |this, cx| this.follow_findings_once(&shown, cx))
                .ok();
        });
    }
    let text_open = (agents.read(cx).session(&info.id)).and_then(|s| s.attached_text);
    let brought = (agents.read(cx).session(&info.id))
        .and_then(|s| s.brought().cloned())
        .filter(|_| !side);
    let mono = Fonts::mono(cx);
    // Where room is short these give way, not what can be pressed after them.
    let name = |text: String| div().min_w_0().truncate().child(text);
    let label = || chip().flex_shrink_1().min_w_0();
    let folder = info.folder.file_name().map(|n| n.to_string_lossy());
    let mut chips = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(label().child(name(info.agent_name.clone())))
        .child(label().child(name(folder.unwrap_or_default().into_owned())));
    if let Some(branch) = info.workdir.branch() {
        chips = chips.child(
            label()
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_XS))
                .child(worktree_icon("chat-worktree"))
                .child(name(branch.to_owned())),
        );
    }
    if kind == ChatKind::Main {
        chips = chips.children(crate::github::chip::in_header(&agents, &info, cx));
    }
    // Run, and Archive once the branch is merged (`065`).
    if !side {
        let (run, merged) = {
            let a = agents.read(cx);
            let config = a.worktree_configs.get(&info.folder).ok().flatten();
            let run = config.map(|config| crate::worktree_run::RunView {
                config,
                runs: a.runs.clone(),
                menu: (a.run_menu.as_ref())
                    .filter(|(id, _)| *id == info.id)
                    .map(|(_, focus)| focus.clone()),
                narrow: a.session(&info.id).is_some_and(|s| s.run_narrow),
            });
            (run, a.merged.contains(&info.id))
        };
        if let Some(run) = run.filter(|r| !r.config.run.is_empty())
            && info.run_mode == coris_agent::RunMode::Chat
            && !info.read_only
        {
            chips = chips.child(crate::worktree_run::run_control(&info, &run, cx));
        }
        if merged && !info.done && info.workdir.branch().is_some() {
            chips = chips.child(crate::worktree_run::archive_button(&info.id, cx));
        }
    }
    if !info.done {
        chips = chips.child(done_button(&info.id, cx));
    }
    let (side_offered, side_open) = {
        let a = agents.read(cx);
        (
            !side && a.offers_side_chat(&info.id),
            a.side_chat(&info.id).is_some(),
        )
    };
    if side_offered {
        chips = chips.child(side_chat_button(&info.id, side_open, cx));
    }
    let (renaming, can_clear, forkable, parts) = {
        let a = agents.read(cx);
        (
            a.session(&info.id)
                .and_then(|s| s.renaming.as_ref().map(|(input, _)| input.clone())),
            a.can_clear(&info.id),
            a.session(&info.id)
                .and_then(crate::session_menu::latest_checkpoint)
                .is_some(),
            crate::session_menu::parts_items(a, &info.id),
        )
    };
    chips = chips.child(crate::session_menu::button(
        &info,
        menu,
        renaming.as_ref(),
        can_clear,
        forkable,
        &parts,
        cx,
    ));

    let mcp = composer::McpParts {
        popover: crate::mcp_popover::mcp_popup(&agents, &info.id, cx),
        slash: (menu == Some(composer::ComposerMenu::Commands))
            .then(|| {
                let text = composer::skill_text(&composer, cx);
                crate::mcp_popover::mcp_slash_menu(&agents, &info.id, &text, pick, cx)
            })
            .flatten(),
    };
    let tasks_open = menu == Some(composer::ComposerMenu::Tasks);
    let tasks = composer::TaskParts {
        chip: (running_tasks > 0)
            .then(|| crate::background_tasks::chip(&info.id, running_tasks, tasks_open, cx)),
        list: tasks_open.then(|| crate::background_tasks::list(&agents, &info.id, &mono, cx)),
    };
    let folders = crate::agent_sessions::folder_parts(agents.read(cx), &info.id, side, cx);
    let folders_waiting = (!side)
        .then(|| crate::agent_sessions::folders_waiting_line(agents.read(cx), &info.id, cx))
        .flatten();
    let own_line = {
        let session = agents.read(cx).session(&info.id);
        session.and_then(|s| crate::agent_sessions::own_line(s, cx))
    };
    let context = {
        let a = agents.read(cx);
        a.session(&info.id).map(|s| {
            let state = s.context.as_ref();
            let report = state.and_then(|c| match &c.result {
                Some(crate::agent_sessions::ContextResult::Report(r)) => Some((r.used, r.size)),
                _ => None,
            });
            crate::context_panel::PopoverData {
                id: info.id.clone(),
                agent: info.agent_name.clone(),
                total: info.usage.context.filter(|(_, size)| *size > 0).or(report),
                loading: state.is_some_and(|c| c.loading),
                busy: state.is_some_and(|c| c.busy),
                result: state.and_then(|c| c.result.clone()),
                at: state.and_then(|c| c.at),
                open: state.map(|c| c.open.clone()).unwrap_or_default(),
                compacted: s.conversation.entries().iter().any(|e| {
                    matches!(
                        e,
                        Entry::Compaction {
                            status: coris_agent::CompactionStatus::Completed,
                            ..
                        }
                    )
                }),
                cache: coris_agent::session_cache_clock(&info, coris_agent::now_millis())
                    .map(|clock| clock.label()),
            }
        })
    };
    let weak_agents = agents.downgrade();
    let shell = cx.entity().downgrade();
    let sid = info.id.clone();
    let item_shell = shell.clone();
    let item_mono = mono.clone();
    let font = agents.read(cx).chat_font_size;
    let suggestion = {
        let empty = composer.read(cx).value().is_empty();
        agents
            .read(cx)
            .suggestion(&info.id, empty)
            .map(str::to_owned)
    };
    let (refused, unfolded, model_focus) = agents
        .read(cx)
        .session(&info.id)
        .map(|s| (s.refused.clone(), s.unfolded.clone(), s.model_focus.clone()))
        .unwrap_or_default();
    let agent_rows = if menu == Some(composer::ComposerMenu::Agent) {
        crate::new_session::agent_cards(agents.read(cx))
    } else {
        Vec::new()
    };
    let footer_shell = shell.clone();
    // As wide as the list was last drawn, which cannot be asked while it is.
    let column = {
        let view = f32::from(list_state.viewport_bounds().size.width);
        let widest = theme::chat_width_px();
        let room = if view > 0. { view.min(widest) } else { widest };
        px(room - f32::from(size(2. * theme::SPACE_24 + theme::TIMELINE_INSET)))
    };
    let body = list(list_state.clone(), move |ix, window, cx| {
        // The row after the entries is the status line, right under them.
        let footer = weak_agents.upgrade().and_then(|agents| {
            let s = agents.read(cx).session(&sid)?;
            (ix == s.conversation.entries().len()).then(|| {
                let compacting = s.conversation.entries().iter().rev().any(|e| {
                    matches!(
                        e,
                        Entry::Compaction {
                            status: coris_agent::CompactionStatus::InProgress,
                            ..
                        }
                    )
                });
                let calls = s
                    .conversation
                    .entries()
                    .iter()
                    .filter(|e| matches!(e, Entry::Tool(_)))
                    .count();
                (status(s), compacting, calls, s.info.follow)
            })
        });
        if let Some((status, compacting, calls, following)) = footer {
            return match status {
                Some(since) => status_line(
                    since,
                    compacting,
                    calls,
                    follow_button(following, footer_shell.clone(), sid.clone()),
                ),
                None => div().into_any_element(),
            };
        }
        let item = weak_agents.upgrade().and_then(|agents| {
            let a = agents.read(cx);
            let s = a.session(&sid)?;
            let entries = s.conversation.entries();
            let entry = entries.get(ix)?.clone();
            let changes = match &entry {
                Entry::TurnSummary { turn } if s.review.turns().last() == Some(turn) => {
                    Some(s.review.undecided()).filter(|t| !t.files.is_empty())
                }
                _ => None,
            };
            // A sub-agent's calls and requests are drawn in its block, and
            // the groups of the main agent's calls run across them (`049`).
            let conversation = &s.conversation;
            let subagent_ids: std::collections::HashSet<&str> = conversation
                .subagents()
                .into_iter()
                .map(|t| t.id.as_str())
                .collect();
            let of_subagent = |id: &str| {
                subagent_ids.contains(id)
                    || conversation
                        .tool_call(id)
                        .and_then(|t| t.parent.as_deref())
                        .is_some_and(|p| subagent_ids.contains(p))
            };
            // A plan's own call is drawn as the plan (`069`).
            let plan_calls = coris_agent::plan::plan_calls(entries);
            let hidden = |i: usize| match entries.get(i) {
                Some(Entry::Tool(t)) => {
                    // A call of Coris's own tools is drawn as its step.
                    plan_calls.contains(&t.id.as_str())
                        || conversation.is_step(&t.id)
                        || t.parent
                            .as_deref()
                            .is_some_and(|p| subagent_ids.contains(p))
                }
                Some(Entry::Permission(p)) => of_subagent(&p.tool_call),
                _ => false,
            };
            if hidden(ix) || crate::review_card::says_stopped(entries, ix) {
                return None;
            }
            let session = match crate::session_messages::CardState::of(a, s, ix, cx) {
                // Another row draws it.
                Some(None) => return None,
                state => state.flatten(),
            };
            // A command in the background has its own card, out of the groups
            // and of a folded turn (`073`).
            let is_card = |i: usize| {
                matches!(entries.get(i), Some(Entry::Tool(t))
                    if crate::background_tasks::has_card(&s.tasks, &t.id))
            };
            let plain = |i: usize| {
                matches!(entries.get(i), Some(Entry::Tool(t)) if t.subagent.is_none())
                    && !hidden(i)
                    && !is_card(i)
            };
            let in_run = |i: usize| plain(i) || hidden(i);
            let group = plain(ix).then(|| {
                let start = (0..ix)
                    .rev()
                    .take_while(|&i| in_run(i))
                    .last()
                    .unwrap_or(ix);
                let first = (start..=ix).find(|&i| plain(i)).unwrap_or(ix);
                let open = s.groups.contains(&first);
                if first == ix {
                    let calls: Vec<ToolCall> = (ix..)
                        .take_while(|&i| in_run(i))
                        .filter(|&i| plain(i))
                        .filter_map(|i| match &entries[i] {
                            Entry::Tool(c) => Some(c.clone()),
                            _ => None,
                        })
                        .collect();
                    let group = ToolGroup::of(&calls.iter().collect::<Vec<_>>());
                    (GroupPlace::First { group, calls, open }, true)
                } else {
                    let last = !(ix + 1..).take_while(|&i| in_run(i)).any(plain);
                    (GroupPlace::Member { last }, open)
                }
            });
            let subagent = match &entry {
                Entry::Tool(call) => crate::subagents::Subagent::of(
                    call,
                    conversation,
                    s.subagents_toggled.contains(&call.id),
                )
                .map(|mut agent| {
                    let asked = agent.request.as_ref().map(|r| r.id);
                    agent.plan_menu = asked.is_some() && s.plans.menu == asked;
                    agent
                }),
                _ => None,
            };
            // The turn's sub-agents, over the first of two or more.
            let subagent_group = subagent.as_ref().and_then(|_| {
                let start = entries[..ix]
                    .iter()
                    .rposition(opens_turn)
                    .map_or(0, |i| i + 1);
                let end = entries[ix..]
                    .iter()
                    .position(opens_turn)
                    .map_or(entries.len(), |n| ix + n);
                let calls: Vec<(usize, &ToolCall)> = (start..end)
                    .filter_map(|i| match &entries[i] {
                        Entry::Tool(t) if t.subagent.is_some() && t.parent.is_none() => {
                            Some((i, t))
                        }
                        _ => None,
                    })
                    .collect();
                (calls.len() >= 2 && calls[0].0 == ix).then(|| {
                    calls
                        .iter()
                        .filter_map(|(_, t)| crate::subagents::Subagent::of(t, conversation, false))
                        .collect()
                })
            });
            // A closed group's other calls draw nothing.
            let (group, shown) = match group {
                Some((place, shown)) => (Some(place), shown),
                None => (None, true),
            };
            // The steps of a finished turn: a header, and folded away when asked.
            let mut header = None;
            if matches!(entry, Entry::Tool(_))
                && let Some((first, end)) = turn_tools(entries, ix)
            {
                let folded = s.folded.contains(&first);
                if let Entry::TurnEnd { record, .. } = &entries[end]
                    && ix == first
                    && record.steps > 0
                {
                    header = Some(TurnHeader {
                        first,
                        steps: record.steps,
                        secs: record.duration_ms() / 1000,
                        folded,
                    });
                }
                if folded && ix != first && !is_card(ix) {
                    return None;
                }
            }
            if !shown {
                return None;
            }
            // The sign-in page the popover opens is not asked as a card (`052`).
            if matches!(&entry, Entry::Question(q) if s.mcp.signing_request() == Some(q.id)) {
                return None;
            }
            let timeline = on_timeline(&entry).then(|| {
                (
                    ix > 0 && entries.get(ix - 1).is_some_and(on_timeline),
                    entries.get(ix + 1).is_some_and(on_timeline),
                )
            });
            let last_reply = is_last_reply(entries, ix);
            let question = s
                .question
                .as_ref()
                .filter(|ui| matches!(&entry, Entry::Question(q) if q.id == ui.request))
                .map(|ui| crate::question_card::CardState {
                    draft: ui.draft.clone(),
                    other: ui.other.clone(),
                    focus: ui.focus.clone(),
                    form: a.form_values(&sid, cx).unwrap_or_default(),
                    fields: ui.fields.clone(),
                });
            // Only what the session can do is shown (`064` FR-010).
            // A checkpoint gone from the repository is not offered (R9).
            let mut entry = entry;
            if let Entry::User { checkpoint, .. } = &mut entry
                && checkpoint.as_ref().is_some_and(|c| {
                    s.missing_checkpoints
                        .as_ref()
                        .is_some_and(|m| m.contains(&c.id))
                })
            {
                *checkpoint = None;
            }
            let actions = match &entry {
                Entry::User {
                    message,
                    rewind_cursor,
                    checkpoint,
                    ..
                } if !side && !s.info.read_only => {
                    let rewind = rewind_cursor.is_some() && s.in_agent(ix);
                    // A message of Coris is not the user's to change (`074`).
                    let users = message.is_users();
                    MessageActions {
                        edit: rewind && users,
                        restore: rewind || checkpoint.is_some(),
                        fork: checkpoint.is_some() && users,
                    }
                }
                _ => MessageActions::default(),
            };
            let attempt_lines = match &entry {
                Entry::Restore(restore) => restore
                    .turns()
                    .into_iter()
                    .flat_map(|turn| s.review.files(turn))
                    .fold((0, 0), |(a, r), f| (a + f.diff.added, r + f.diff.removed)),
                _ => (0, 0),
            };
            let asked = entry.pending_request().map(|r| r.id);
            let task = match &entry {
                Entry::Tool(call) => crate::background_tasks::card_of(a, s, &call.id),
                _ => None,
            };
            Some(Item {
                plan: crate::plan_card::CardState::of(s, ix, font),
                plan_menu: asked.is_some() && s.plans.menu == asked,
                review: crate::review_card::CardState::of(s, ix, window, cx),
                session,
                tests: match &entry {
                    Entry::Tests(line) => footer_shell
                        .upgrade()
                        .map(|shell| crate::tests_line::CardState::of(&shell, line, cx)),
                    _ => None,
                },
                part: s.info.part.clone(),
                column,
                actions,
                task,
                editing: s.editing.as_ref().filter(|e| e.ix == ix).cloned(),
                attempt_lines,
                entry,
                expanded: s.expanded.contains(&ix),
                streaming: s.info.state.is_live_turn() && ix + 1 == entries.len(),
                agent: s.info.agent_name.clone(),
                changes,
                workdir: s.info.workdir.dir().to_path_buf(),
                folders: s.info.extra_folders.clone(),
                above_pin: a
                    .adapter(&s.info.agent_id)
                    .is_some_and(|info| info.above_pin().is_some()),
                installed_claude: a.installed_claude(&s.info.agent_id).is_some(),
                timeline,
                group,
                waiting: s.info.state == SessionState::NeedsApproval,
                question,
                copied: s.copied == Some(ix),
                header,
                last_reply,
                side,
                subagent,
                subagent_group,
                dimmed: entries[ix + 1..].iter().any(|e| {
                    matches!(
                        e,
                        Entry::Compaction {
                            status: coris_agent::CompactionStatus::Completed,
                            ..
                        }
                    )
                }),
            })
        });
        match item {
            Some(item) => {
                // The rows of an open group sit together, without the gap.
                let (top, bottom) = match &item.group {
                    Some(GroupPlace::First { open: true, .. }) => (theme::SPACE_6, 0.),
                    Some(GroupPlace::Member { last }) => {
                        (0., if *last { theme::SPACE_6 } else { 0. })
                    }
                    _ => (theme::SPACE_6, theme::SPACE_6),
                };
                let timeline = item.timeline;
                let dimmed = item.dimmed;
                let dot = timeline_dot(&item);
                let element = entry_element(ix, item, &item_shell, &sid, &item_mono, font);
                let inner = match timeline {
                    Some((above, below)) => div()
                        .flex()
                        .child(timeline_rail(above, below, top, bottom, dot))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pt(size(top))
                                .pb(size(bottom))
                                .child(element),
                        ),
                    None => div().pt(size(top)).pb(size(bottom)).child(element),
                };
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .when(dimmed, |d| d.opacity(theme::OPACITY_COMPACTED))
                    .child(
                        div()
                            .w_full()
                            .max_w(theme::chat_width())
                            .px(size(theme::SPACE_24))
                            .child(inner),
                    )
                    .into_any_element()
            }
            None => div().into_any_element(),
        }
    })
    .size_full();

    let following =
        list_state.is_following_tail() || list_state.is_scrolled_to_end() != Some(false);
    let pill_list = list_state.clone();
    let bar_list = list_state.clone();
    let key_id = info.id.clone();
    let key_composer = composer.clone();
    let drop_id = info.id.clone();
    div()
        .id(if side { "side-chat-view" } else { "chat-view" })
        .group("chat-drop")
        .on_drop(
            cx.listener(move |this, paths: &gpui_kit::ExternalPaths, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.attach_paths(&drop_id, paths.paths(), cx));
            }),
        )
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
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
        .on_action({
            let composer = composer.clone();
            cx.listener(move |this, _: &composer::SteerSend, window, cx| {
                this.steer_from(&composer, window, cx);
            })
        })
        .on_action({
            let (composer, id) = (composer.clone(), info.id.clone());
            cx.listener(move |this, _: &composer::SendAndFollow, window, cx| {
                // With nothing to send, it answers a plan (`069` US1.9).
                if composer.read(cx).value().is_empty()
                    && this.approve_waiting_plan(&id, window, cx)
                {
                    return;
                }
                let on = this
                    .agents
                    .read(cx)
                    .session(&id)
                    .is_some_and(|s| s.info.follow);
                if !on {
                    this.toggle_follow(&id, cx);
                }
                this.send_from(&composer, window, cx);
            })
        })
        .on_action({
            let id = info.id.clone();
            cx.listener(move |this, _: &composer::CommandUp, _, cx| {
                this.move_command_pick(&id, -1, cx);
            })
        })
        .on_action({
            let id = info.id.clone();
            cx.listener(move |this, _: &composer::CommandDown, _, cx| {
                this.move_command_pick(&id, 1, cx);
            })
        })
        .on_action({
            let (id, composer) = (info.id.clone(), composer.clone());
            // ⏎ with no command listed sends the text as typed; on a command
            // that takes no text and is the whole message, it picks and
            // sends (US5.6).
            cx.listener(move |this, _: &composer::PickCommand, window, cx| {
                let send = this.picks_a_whole_command(&id, cx);
                if !this.pick_command(&id, None, window, cx) || send {
                    this.send_from(&composer, window, cx);
                }
            })
        })
        .on_action({
            let id = info.id.clone();
            cx.listener(move |this, _: &composer::CompleteCommand, window, cx| {
                this.pick_command(&id, None, window, cx);
            })
        })
        .on_action({
            let id = info.id.clone();
            cx.listener(move |this, _: &composer::CloseCommands, _, cx| {
                this.close_composer_menu(&id, cx);
            })
        })
        .capture_action({
            let (id, composer) = (info.id.clone(), composer.clone());
            cx.listener(move |this, _: &input::MoveUp, window, cx| {
                if this.recall_sent(&id, &composer, true, window, cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action({
            let (id, composer) = (info.id.clone(), composer.clone());
            cx.listener(move |this, _: &input::MoveDown, window, cx| {
                if this.recall_sent(&id, &composer, false, window, cx) {
                    cx.stop_propagation();
                }
            })
        })
        // ⇥ on a shown suggestion puts it in (`059` R6); otherwise ⇥ is
        // unchanged.
        .capture_action({
            let (id, composer) = (info.id.clone(), composer.clone());
            cx.listener(move |this, _: &input::IndentInline, window, cx| {
                if this.use_suggestion(&id, &composer, window, cx) {
                    cx.stop_propagation();
                }
            })
        })
        // ⇧⏎ on a list item starts the next one; ⇥ moves it in (`037`).
        .capture_action({
            let composer = composer.clone();
            cx.listener(move |_, action: &input::Enter, window, cx| {
                if action.shift
                    && !action.secondary
                    && composer::edit_list(&composer, coris_agent::lists::on_newline, window, cx)
                {
                    cx.stop_propagation();
                }
            })
        })
        .capture_action({
            let composer = composer.clone();
            cx.listener(move |_, _: &input::IndentInline, window, cx| {
                if composer::edit_list(&composer, coris_agent::lists::on_tab, window, cx) {
                    cx.stop_propagation();
                }
            })
        })
        .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.as_str();
            if this.chat_key(&key_id, &key_composer, key, window, cx) {
                cx.stop_propagation();
            }
        }))
        .when(kind == ChatKind::Main, |this| {
            this.child(
                div()
                    .w_full()
                    .max_w(theme::chat_width())
                    .pt(size(theme::SPACE_16))
                    .px(size(theme::SPACE_24))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(crate::worktree_run::measure_header(&info.id, &shell))
                            .child(
                                div()
                                    .id("chat-title")
                                    .min_w_0()
                                    .truncate()
                                    .text_size(theme::text(theme::TEXT_TITLE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(info.title.clone())
                                    .test_support(),
                            ),
                    )
                    .child(chips),
            )
        })
        .when(side, |this| this.child(side_header(&agents, &info, cx)))
        .child(
            div()
                .id("chat-transcript")
                .relative()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(body)
                // A scrollbar to drag through a long session (`037`).
                .vertical_scrollbar(&bar_list)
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
        .children(selection.map(|menu| selection_overlay(&info.id, menu, side, side_offered, cx)))
        .when(info.read_only, |d| {
            d.child(
                div()
                    .id("read-only-note")
                    .m(size(theme::SPACE_12))
                    .py(size(theme::SPACE_10))
                    .flex()
                    .justify_center()
                    .text_color(color(theme::MUTED))
                    .child("Read-only copy from before Clear")
                    .test_support(),
            )
        })
        .when(!info.read_only, |d| {
            d.children(worktree_notes(&agents, &info, cx))
                .children(
                    (!side)
                        .then(|| crate::github::bars::bar(&info, cx))
                        .flatten(),
                )
                .children(composer::attachments(&info, &attached, text_open, cx))
                .children(composer::queue(&info, shown_row, &composer, cx))
                .children(composer::reopen_notice(&info))
                .children(composer::context_notice(&info, cx))
                .children(brought.map(|b| crate::folder_contents::ask::bar(&info.id, &b, cx)))
                .children(servers_notice(&agents, &info.id, cx))
                .children(crate::mcp_popover::mcp_notice_card(&agents, &info.id, cx))
                .children(crate::browser_check::notes(&agents, &info.id, cx))
                .children(crate::session_messages::notes(&agents, &info.id, cx))
                .children(
                    refused
                        .filter(|_| !side)
                        .map(|r| refused_choice(&info, &r, &composer, cx)),
                )
                .children(folders_waiting)
                .children(own_line)
                .child(composer::render(
                    &info,
                    &composer,
                    (menu, &subagents, context, mcp, tasks, folders),
                    (pick, &scroll),
                    (mention.as_ref(), &gone),
                    (
                        side,
                        font,
                        agent_rows,
                        suggestion,
                        (unfolded.as_deref(), model_focus.as_ref()),
                    ),
                    cx,
                ))
                .child(composer_cap(&agents, &info.id, &composer))
        })
        .children(
            (!side)
                .then(|| crate::github::popover::popover(&agents, &info, cx))
                .flatten(),
        )
        .child(
            div()
                .id("drop-zone")
                .absolute()
                .inset_0()
                .m(size(theme::SPACE_12))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_CARD))
                .border_2()
                .border_dashed()
                .border_color(color(theme::PRIMARY))
                .bg(color(theme::ELEVATED))
                .text_color(color(theme::PRIMARY))
                .invisible()
                .group_drag_over::<gpui_kit::ExternalPaths>("chat-drop", |s| s.visible())
                .child("Drop files to attach")
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// The session header's side chat button, lit while the panel is open
/// (`029` US1.2).
fn side_chat_button(main: &SessionId, open: bool, cx: &mut Context<Shell>) -> AnyElement {
    let main = main.clone();
    div()
        .id("side-chat-button")
        .aria_label("Open Side Chat")
        .size(size(theme::TOOLBAR_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .when(open, |b| b.bg(color(theme::ELEVATED)))
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::CommentDiscussion,
            theme::ICON_SIZE_SMALL,
            if open { theme::PURPLE } else { theme::MUTED },
        ))
        .tooltip(|window, cx| Tooltip::new("Open Side Chat").build(window, cx))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.open_side_chat(&main, None, window, cx);
        }))
        .test_support()
        .into_any_element()
}

/// The side chat panel's header and first line (`029` US1.3): the purple
/// line, "Side chat", Keep as a session and ×, then what the copy knows.
fn side_header(
    agents: &Entity<AgentSessions>,
    info: &coris_agent::SessionInfo,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (main, title, forked_at) = {
        let a = agents.read(cx);
        let main = a.main_of(&info.id);
        let title = main
            .as_ref()
            .and_then(|m| a.session(m))
            .map(|s| s.info.title.clone())
            .unwrap_or_default();
        let forked_at = main
            .as_ref()
            .and_then(|m| a.side_chat(m))
            .and_then(|s| s.forked_at);
        (main, title, forked_at)
    };
    let Some(main) = main else {
        return div().into_any_element();
    };
    let up_to = forked_at.map_or_else(
        || "now".to_owned(),
        |at| turn_time(at, &jiff::tz::TimeZone::system()).0,
    );
    let button = |id: &'static str, label: &'static str, token: Codicon| {
        div()
            .id(id)
            .aria_label(label)
            .size(size(theme::TOOLBAR_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_ICON_BUTTON))
            .cursor_pointer()
            .hover(|b| b.bg(color(theme::ELEVATED)))
            .child(codicon(token, theme::ICON_SIZE_SMALL, theme::MUTED))
            .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
    };
    let (keep, close) = (main.clone(), main);
    let intro = format!(
        "Knows everything in \u{201c}{title}\u{201d} up to {up_to}. Nothing here goes back to it."
    );
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .relative()
                .h(theme::height(theme::SIDE_CHAT_HEADER_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .pl(size(theme::SPACE_12))
                .pr(size(theme::SPACE_8))
                .border_b_1()
                .border_color(color(theme::BORDER))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(size(theme::INDICATOR_THICKNESS))
                        .bg(color(theme::PURPLE)),
                )
                .child(codicon(
                    Codicon::CommentDiscussion,
                    theme::ICON_SIZE_SMALL,
                    theme::PURPLE,
                ))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("Side chat"),
                )
                .child(
                    button("side-chat-keep", "Keep as a session", Codicon::LinkExternal)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.agents.update(cx, |a, cx| a.keep_side_chat(&keep, cx));
                            if this.agents.read(cx).side_chat(&keep).is_none() {
                                this.focus_main_composer(&keep, window, cx);
                            }
                        }))
                        .test_support(),
                )
                .child(
                    button("side-chat-close", "Close and discard (Esc)", Codicon::Close)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.request_close_side_chat(&close, window, cx);
                        }))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("side-chat-intro")
                .px(size(theme::SPACE_12))
                .pt(size(theme::SPACE_12))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(intro.clone())
                .child(intro)
                .test_support(),
        )
        .into_any_element()
}

/// Measures the chat as it paints and caps the composer at the whole rows
/// that fit in its share of the height, so the field follows a resize and
/// scrolls inside once its text reaches the cap.
fn composer_cap(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    composer: &Entity<TextareaState>,
) -> impl IntoElement {
    let agents = agents.downgrade();
    let id = id.clone();
    let composer = composer.clone();
    canvas(
        move |bounds, _, cx| {
            let (Some(agents), Some(line)) = (agents.upgrade(), composer.read(cx).line_height())
            else {
                return;
            };
            if line <= px(0.) {
                return;
            }
            let fit: f32 = bounds.size.height * theme::COMPOSER_MAX_SHARE / line;
            let rows = (fit.floor() as usize).max(theme::COMPOSER_MIN_ROWS);
            if agents.read(cx).session(&id).map(|s| s.composer_rows) == Some(rows) {
                return;
            }
            // A notify raised while painting is lost; apply it after the frame.
            cx.defer(move |cx| {
                agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id) {
                        s.composer_rows = rows;
                    }
                });
                composer.update(cx, |c, cx| {
                    c.set_auto_grow(theme::COMPOSER_MIN_ROWS, rows, cx)
                });
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Tokens as a compaction line writes them: "950", "29k", "1.2M".
pub(crate) fn compact_tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{}k", (n + 500) / 1_000),
        _ => {
            let tenths = (n + 50_000) / 100_000;
            if tenths.is_multiple_of(10) {
                format!("{}M", tenths / 10)
            } else {
                format!("{}.{}M", tenths / 10, tenths % 10)
            }
        }
    }
}

/// "Mark as done" (`027` US8): the double check after the header's chips.
fn done_button(id: &coris_agent::SessionId, cx: &mut Context<Shell>) -> AnyElement {
    let id = id.clone();
    div()
        .id("session-mark-done")
        .w(size(theme::USAGE_BUTTON_WIDTH))
        .h(size(theme::USAGE_BUTTON_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::CheckAll,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .tooltip(|window, cx| {
            Tooltip::new("Mark as done: moves the session to Done").build(window, cx)
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.mark_session_done(&id, window, cx)
        }))
        .test_support()
        .into_any_element()
}

/// What the status line under the transcript says (`Main.dc.html` @
/// `ab12363`): one verb per turn, as Claude Code's spinner does, also while
/// a tool call runs (its group line names that work).
const STATUS_VERBS: [&str; 184] = [
    "Accomplishing",
    "Actioning",
    "Actualizing",
    "Architecting",
    "Baking",
    "Beaming",
    "Beboppin'",
    "Befuddling",
    "Billowing",
    "Blanching",
    "Bloviating",
    "Boogieing",
    "Boondoggling",
    "Booping",
    "Bootstrapping",
    "Brewing",
    "Burrowing",
    "Calculating",
    "Canoodling",
    "Caramelizing",
    "Cascading",
    "Catapulting",
    "Cerebrating",
    "Channeling",
    "Channelling",
    "Choreographing",
    "Churning",
    "Coalescing",
    "Cogitating",
    "Combobulating",
    "Composing",
    "Computing",
    "Concocting",
    "Considering",
    "Contemplating",
    "Cooking",
    "Crafting",
    "Creating",
    "Crunching",
    "Crystallizing",
    "Cultivating",
    "Deciphering",
    "Deliberating",
    "Determining",
    "Dilly-dallying",
    "Discombobulating",
    "Doing",
    "Doodling",
    "Drizzling",
    "Ebbing",
    "Effecting",
    "Elucidating",
    "Embellishing",
    "Enchanting",
    "Envisioning",
    "Evaporating",
    "Fermenting",
    "Fiddle-faddling",
    "Finagling",
    "Flambeing",
    "Flibbertigibbeting",
    "Flowing",
    "Flummoxing",
    "Fluttering",
    "Forging",
    "Forming",
    "Frolicking",
    "Frosting",
    "Gallivanting",
    "Galloping",
    "Garnishing",
    "Generating",
    "Germinating",
    "Gitifying",
    "Grooving",
    "Gusting",
    "Harmonizing",
    "Hashing",
    "Hatching",
    "Herding",
    "Honking",
    "Hullaballooing",
    "Hyperspacing",
    "Ideating",
    "Imagining",
    "Improvising",
    "Incubating",
    "Inferring",
    "Infusing",
    "Ionizing",
    "Jitterbugging",
    "Julienning",
    "Kneading",
    "Leavening",
    "Levitating",
    "Lollygagging",
    "Manifesting",
    "Marinating",
    "Meandering",
    "Metamorphosing",
    "Misting",
    "Moonwalking",
    "Moseying",
    "Mulling",
    "Mustering",
    "Musing",
    "Nebulizing",
    "Nesting",
    "Newspapering",
    "Noodling",
    "Nucleating",
    "Orbiting",
    "Orchestrating",
    "Osmosing",
    "Perambulating",
    "Percolating",
    "Perusing",
    "Philosophising",
    "Photosynthesizing",
    "Pollinating",
    "Pondering",
    "Pontificating",
    "Pouncing",
    "Precipitating",
    "Prestidigitating",
    "Processing",
    "Proofing",
    "Propagating",
    "Puttering",
    "Puzzling",
    "Quantumizing",
    "Razzle-dazzling",
    "Razzmatazzing",
    "Recombobulating",
    "Reticulating",
    "Roosting",
    "Ruminating",
    "Sauteing",
    "Scampering",
    "Schlepping",
    "Scurrying",
    "Seasoning",
    "Shenaniganing",
    "Shimmying",
    "Simmering",
    "Skedaddling",
    "Sketching",
    "Slithering",
    "Smooshing",
    "Sock-hopping",
    "Spelunking",
    "Spinning",
    "Sprouting",
    "Stewing",
    "Sublimating",
    "Swirling",
    "Swooping",
    "Symbioting",
    "Synthesizing",
    "Tempering",
    "Thinking",
    "Thundering",
    "Tinkering",
    "Tomfoolering",
    "Topsy-turvying",
    "Transfiguring",
    "Transmuting",
    "Twisting",
    "Undulating",
    "Unfurling",
    "Unravelling",
    "Vibing",
    "Waddling",
    "Wandering",
    "Warping",
    "Whatchamacalliting",
    "Whirlpooling",
    "Whirring",
    "Whisking",
    "Wibbling",
    "Working",
    "Wrangling",
    "Zesting",
    "Zigzagging",
];

/// The status verb: a random one per turn, moving to the next on every
/// tool call the session makes (`calls` counts them).
fn status_verb(since: std::time::Instant, calls: usize) -> &'static str {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    since.hash(&mut h);
    STATUS_VERBS[(h.finish() as usize).wrapping_add(calls) % STATUS_VERBS.len()]
}

/// The status line while a turn runs, under the last entry even while the
/// agent's text streams in; none while a permission card waits.
fn status(s: &crate::agent_sessions::SessionView) -> Option<std::time::Instant> {
    let since = s.running_since?;
    (s.info.state == SessionState::Running).then_some(since)
}

/// The status line's text: compaction, else the verb. The running tool is
/// not named; its group line already says what runs.
/// The crosshair of the status line (`030` US1.1): following on or off.
fn follow_button(on: bool, shell: WeakEntity<Shell>, id: SessionId) -> AnyElement {
    let tint = if on { theme::AGENT } else { theme::MUTED };
    div()
        .id("chat-follow")
        .ml(size(theme::SPACE_4))
        .p(size(theme::SPACE_2))
        .flex()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .border_1()
        .map(|this| match on {
            true => this.border_color(color(theme::AGENT)),
            false => this.border_color(gpui_kit::transparent_black()),
        })
        .cursor_pointer()
        .aria_label(if on { "Following" } else { "Not following" })
        .child(crate::icons::codicon(
            crate::icons::Codicon::Target,
            theme::ICON_SIZE_SMALL,
            tint,
        ))
        .tooltip(|window, cx| Tooltip::new("Follow the agent").build(window, cx))
        .on_click(move |_, _, cx| {
            shell
                .update(cx, |shell, cx| shell.toggle_follow(&id, cx))
                .ok();
        })
        .test_support()
        .into_any_element()
}

fn status_line(
    since: std::time::Instant,
    compacting: bool,
    calls: usize,
    follow: AnyElement,
) -> AnyElement {
    let ring = codicon(Codicon::Loading, theme::TIMELINE_SPINNER, theme::AGENT);
    let spinner = crate::widgets::turning(ring);
    let text = if compacting {
        "Compacting\u{2026}".to_owned()
    } else {
        format!("{}\u{2026}", status_verb(since, calls))
    };
    let activity = div()
        .id("status-verb")
        .aria_label(text.clone())
        .child(text)
        .min_w_0()
        .truncate()
        .test_support();
    let line = div()
        .id("chat-status")
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .pt(size(theme::SPACE_6))
        .pb(size(theme::SPACE_8))
        .child(
            div()
                .h(theme::room(theme::STATUS_LINE_HEIGHT, theme::TEXT_BASE))
                .ml(size(-theme::TIMELINE_SPINNER_OFFSET))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .whitespace_nowrap()
                .text_size(theme::text(theme::TEXT_BASE))
                .text_color(color(theme::MUTED))
                .child(
                    div()
                        .mr(size(theme::STATUS_SPINNER_GAP))
                        .flex()
                        .child(spinner),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_color(color(theme::FOREGROUND))
                        .child(activity),
                )
                .child({
                    let clock = crate::agent_sessions::elapsed(since);
                    div()
                        .id("status-elapsed")
                        .aria_label(clock.clone())
                        .child(clock)
                        .test_support()
                })
                .child(follow),
        )
        .test_support();
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(line)
        .into_any_element()
}

/// What the agent did not take, over the composer (`085` US1.5).
fn refused_choice(
    info: &coris_agent::SessionInfo,
    refused: &crate::agent_sessions::Refused,
    composer: &Entity<TextareaState>,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let id = info.id.clone();
    let composer = composer.clone();
    let send = cx.listener(move |this: &mut Shell, _: &ClickEvent, window, cx| {
        this.send_from(&composer, window, cx)
    });
    div()
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .child(composer::refused_line(
            &info.agent_name,
            refused,
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_model_menu(&id, window, cx)
            }),
            refused.unsent.then_some(send),
        ))
}

/// "Servers changed" above the composer (`051` US7): what was added and
/// removed since the session started, Reload session and ×.
fn servers_notice(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Option<impl IntoElement + use<>> {
    let changed = agents.read(cx).servers_changed(id)?;
    let added = changed
        .added
        .into_iter()
        .map(|n| (format!("+ {n}"), theme::SUCCESS));
    let removed = changed
        .removed
        .into_iter()
        .map(|n| (format!("\u{2212} {n}"), theme::DANGER));
    let edited = changed
        .changed
        .into_iter()
        .map(|n| (format!("~ {n}"), theme::WARNING));
    let (reload, dismiss) = (id.clone(), id.clone());
    Some(
        div()
            .id("servers-changed")
            .mx(size(theme::SPACE_12))
            .mb(size(theme::SPACE_6))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child("Servers changed:")
            .children(
                added
                    .chain(removed)
                    .chain(edited)
                    .enumerate()
                    .map(|(i, (text, tint))| {
                        div()
                            .id(eid("servers-changed-name", i))
                            .font_family(Fonts::mono(cx))
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(tint))
                            .child(text.clone())
                            .aria_label(text)
                            .test_support()
                    }),
            )
            .child(div().flex_1())
            .child(
                link("servers-changed-reload".into(), "Reload session")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let result = this
                            .agents
                            .update(cx, |a, cx| a.reconnect(&reload, true, cx));
                        if let Err(e) = result {
                            crate::toast::show(crate::toast::Toast::error(e), window, cx);
                        }
                        cx.notify();
                    }))
                    .test_support(),
            )
            .child(
                div()
                    .id("servers-changed-dismiss")
                    .cursor_pointer()
                    .aria_label("Dismiss")
                    .child(codicon(
                        Codicon::Close,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.agents
                            .update(cx, |a, cx| a.dismiss_servers_changed(&dismiss, cx))
                    }))
                    .test_support(),
            )
            .test_support(),
    )
}

fn notice_box(id: &'static str, border: u32) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_8))
        .child(div())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_BASE))
        .border_color(color(border))
}

/// What marks an entry on the timeline: a dot of a color, the spinner of
/// a running group, or nothing (thoughts, plans, an open group's rows).
enum Mark {
    Dot(u32),
    Spinner,
    None,
}

fn timeline_dot(item: &Item) -> Mark {
    if item.subagent.is_some() {
        return Mark::Dot(theme::SUBAGENT);
    }
    if let Some(task) = &item.task {
        return Mark::Dot(task.token());
    }
    match (&item.entry, &item.group) {
        (Entry::Agent { .. }, _) => Mark::Dot(theme::SUBTLE),
        (_, Some(GroupPlace::First { group, calls, .. })) => {
            if group.running.is_some() {
                Mark::Spinner
            } else if group.failed > 0 {
                Mark::Dot(theme::DANGER)
            } else if calls.iter().all(|c| c.status == ToolStatus::Cancelled) {
                Mark::Dot(theme::SUBTLE)
            } else {
                Mark::Dot(theme::SUCCESS)
            }
        }
        _ => Mark::None,
    }
}

/// The left column of a timeline entry: its part of the line, and its mark
/// on the entry's first line.
fn timeline_rail(above: bool, below: bool, top: f32, bottom: f32, mark: Mark) -> Div {
    let mark_top = top + theme::TIMELINE_DOT_TOP;
    div()
        .relative()
        .w(size(theme::TIMELINE_INSET))
        .flex_shrink_0()
        .child(
            div()
                .absolute()
                .left(size(theme::TIMELINE_LINE_X))
                .w(size(1.))
                .top(size(if above { 0. } else { mark_top }))
                .bottom(size(if below {
                    0.
                } else {
                    bottom + theme::TIMELINE_LINE_END
                }))
                .bg(color(theme::BORDER_STRONG)),
        )
        .map(|rail| match mark {
            Mark::Dot(token) => rail.child(
                div()
                    .absolute()
                    .left(size(-theme::TIMELINE_RING))
                    .top(size(mark_top - theme::TIMELINE_RING))
                    .size(size(theme::DOT_SIZE + 2. * theme::TIMELINE_RING))
                    .rounded_full()
                    .border(size(theme::TIMELINE_RING))
                    .border_color(color(theme::BACKGROUND))
                    .bg(color(token)),
            ),
            Mark::Spinner => rail.child(
                div()
                    .absolute()
                    .left(size(-theme::TIMELINE_SPINNER_OFFSET))
                    .top(size(mark_top - theme::TIMELINE_SPINNER_OFFSET))
                    .bg(color(theme::BACKGROUND))
                    .rounded_full()
                    .child(crate::widgets::turning(codicon(
                        Codicon::Loading,
                        theme::TIMELINE_SPINNER,
                        theme::AGENT,
                    ))),
            ),
            Mark::None => rail,
        })
}

/// An agent's text: Markdown with the tables and inline code of a file
/// preview (`050`).
pub(crate) fn agent_markdown(id: ElementId, text: String, mono: &SharedString) -> TextView {
    markdown_style(TextView::markdown(id, text), mono)
}

pub(crate) fn markdown_style(view: TextView, mono: &SharedString) -> TextView {
    let (table, head, cell) = crate::widgets::markdown_table();
    view.style(
        gpui_kit::component::text::TextViewStyle::default()
            .table(table)
            .table_head(head)
            .table_cell(cell)
            .code_block(
                gpui_kit::StyleRefinement::default()
                    .font_features(theme::ligatures())
                    // Keeps the text clear of the language and Copy.
                    .pt(size(theme::CODE_BLOCK_TOP))
                    // `code_block_corner` ends where the block does.
                    .overflow_hidden(),
            ),
    )
    .inline_code_style(crate::widgets::markdown_inline_code(mono.clone()))
    .code_block_actions(|block, window, cx| {
        code_block_corner(block.lang(), block.code(), window, cx)
    })
    .selectable(true)
}

/// The top right corner of a code block: its language, and Copy instead while
/// the pointer is over the block. The text view has no hover group of its own
/// for a block, so this one reaches left and down from the corner over all of
/// it, and the block clips the rest.
fn code_block_corner(
    lang: Option<SharedString>,
    code: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    const GROUP: &str = "code-block";
    let copied = window.use_keyed_state("code-copied", cx, |_, _| false);
    let (icon, tip) = if *copied.read(cx) {
        (Codicon::Check, "Copied")
    } else {
        (Codicon::Copy, "Copy")
    };
    div()
        .group(GROUP)
        .absolute()
        // The text view puts the corner 8 px inside the block.
        .top(px(-8.))
        .right(px(-8.))
        .size(px(100_000.))
        .children(lang.filter(|lang| !lang.is_empty()).map(|lang| {
            div()
                .absolute()
                .top(size(theme::SPACE_7))
                .right(size(theme::SPACE_12))
                .font_family(cx.global::<Fonts>().ui.clone())
                .text_size(theme::text(theme::TEXT_XS))
                .line_height(theme::line(theme::SPACE_16, theme::TEXT_XS))
                .text_color(color(theme::MUTED))
                .group_hover(GROUP, |s| s.invisible())
                .child(lang)
        }))
        .child(
            div()
                .id("code-copy")
                .aria_label(tip)
                .absolute()
                .top(size(theme::SPACE_4))
                .right(size(theme::SPACE_4))
                .size(size(theme::TOOLBAR_BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .invisible()
                .group_hover(GROUP, |s| s.visible())
                .hover(|b| b.bg(color(theme::ELEVATED)))
                .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
                .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(code.to_string()));
                    copied.update(cx, |copied, cx| {
                        *copied = true;
                        cx.notify();
                    });
                    let copied = copied.downgrade();
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(theme::COPY_CHECK_MS))
                            .await;
                        copied
                            .update(cx, |copied, cx| {
                                *copied = false;
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
                })
                .test_support(),
        )
}

fn entry_element(
    ix: usize,
    item: Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
    font: f32,
) -> AnyElement {
    // The message line keeps the design's 14/22 proportion at any size.
    let line_height = (font * theme::LINE_HEIGHT_MESSAGE / theme::TEXT_MESSAGE).round();
    match item.entry.clone() {
        Entry::User {
            message,
            state,
            at,
            checkpoint,
            ..
        } => {
            if let Some(edit) = item.editing.clone() {
                return inline_editor(ix, edit, checkpoint.map(|c| c.at), shell, sid, font);
            }
            let group: SharedString = format!("message-{ix}").into();
            if let Some(from) = &message.from {
                let place = crate::session_messages::Place { ix, sid, shell };
                let tools = (state == SendState::Sent).then(|| {
                    let none = MessageActions::default();
                    toolbar(ix, at, none, None, &item, shell, sid, group.clone())
                });
                return crate::session_messages::received(
                    &place,
                    from,
                    &message.text,
                    at,
                    &state,
                    item.expanded,
                    font,
                    tools.map(IntoElement::into_any_element),
                )
                .group(group)
                .on_mouse_down(gpui_kit::MouseButton::Left, selection_press(sid, shell))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    selection_menu_on(sid, false, line_height, shell),
                )
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    selection_menu_on_release(sid, false, line_height, shell),
                )
                .test_support()
                .into_any_element();
            }
            if message.proposed_by.is_some() || message.results.is_some() {
                let place = crate::session_messages::Place { ix, sid, shell };
                let tools = (state == SendState::Sent).then(|| {
                    let none = MessageActions::default();
                    toolbar(ix, at, none, None, &item, shell, sid, group.clone())
                });
                let tools = tools.map(IntoElement::into_any_element);
                let drawn = match &message.results {
                    Some(results) => {
                        crate::split_view::results(&place, results, at, &state, mono, font, tools)
                    }
                    None => {
                        let part = item.part.as_ref();
                        crate::split_view::prompt(&place, &message, part, at, &state, font, tools)
                    }
                };
                return drawn
                    .group(group)
                    .on_mouse_down(gpui_kit::MouseButton::Left, selection_press(sid, shell))
                    .on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        selection_menu_on(sid, false, line_height, shell),
                    )
                    .on_mouse_up(
                        gpui_kit::MouseButton::Left,
                        selection_menu_on_release(sid, false, line_height, shell),
                    )
                    .test_support()
                    .into_any_element();
            }
            // A failed message keeps Copy, so its text is not lost.
            let tools = (state != SendState::Sending).then(|| {
                toolbar(
                    ix,
                    at,
                    item.actions,
                    checkpoint.map(|c| c.at),
                    &item,
                    shell,
                    sid,
                    group.clone(),
                )
            });
            let fixing = message.fixing.as_ref().map(|fixing| {
                div()
                    .id(eid("sent-by-fixing", ix))
                    .aria_label(fixing.text())
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::SUBTLE))
                    .child(fixing.text())
                    .test_support()
            });
            let sending = state == SendState::Sending;
            let failed = match &state {
                SendState::Failed { reason } => Some(reason.clone()),
                _ => None,
            };
            let retry = sid.clone();
            div()
                .id(eid("entry", ix))
                .group(group)
                .on_mouse_down(gpui_kit::MouseButton::Left, selection_press(sid, shell))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    selection_menu_on(sid, false, line_height, shell),
                )
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    selection_menu_on_release(sid, false, line_height, shell),
                )
                .flex()
                .flex_col()
                .items_end()
                .gap(size(theme::SPACE_4))
                .child(
                    // As wide as its text, at most 85% of the column (`048`).
                    div()
                        .id(eid("user-bubble", ix))
                        .max_w(gpui_kit::relative(theme::USER_BUBBLE_MAX_SHARE))
                        .py(size(theme::SPACE_10))
                        .px(size(theme::SPACE_14))
                        .rounded(size(theme::RADIUS_INPUT))
                        .bg(color(theme::SELECTED))
                        .text_size(size(font))
                        .line_height(size(line_height))
                        .when(sending, |b| b.opacity(theme::OPACITY_SENDING))
                        .children(message.quotes.iter().enumerate().map(|(q, quote)| {
                            div()
                                .id(eid(&format!("sent-quote-{ix}"), q))
                                .mb(size(theme::SPACE_6))
                                .pl(size(theme::SPACE_8))
                                .border_l(size(theme::QUOTE_BAR_WIDTH))
                                .border_color(color(theme::PRIMARY))
                                .text_color(color(theme::MUTED))
                                .child(quote.text.clone())
                                .test_support()
                        }))
                        .children(message.attachments.iter().enumerate().map(|(a, att)| {
                            crate::widgets::thumbnail(
                                eid(&format!("sent-attachment-thumb-{ix}"), a),
                                att,
                            )
                            .unwrap_or_else(|| {
                                chip()
                                    .id(eid(&format!("sent-attachment-{ix}"), a))
                                    .child(att.name.clone())
                            })
                            .mb(size(theme::SPACE_6))
                            .test_support()
                        }))
                        .child(user_text(
                            ix,
                            &message.text,
                            font,
                            item.expanded,
                            shell,
                            sid,
                        ))
                        .test_support(),
                )
                .children(fixing)
                .children(tools)
                .when(sending, |b| {
                    b.child(
                        div()
                            .id(eid("sending", ix))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::SUBTLE))
                            .child("Sending\u{2026}")
                            .test_support(),
                    )
                })
                .when_some(failed, |b, reason| {
                    b.child(
                        div()
                            .flex()
                            .gap(size(theme::SPACE_12))
                            .text_size(theme::text(theme::TEXT_SM))
                            .child(
                                div()
                                    .id(eid("not-sent", ix))
                                    .text_color(color(theme::DANGER))
                                    .child(format!("Not sent \u{b7} {reason}"))
                                    .test_support(),
                            )
                            .child(
                                link(eid("retry-send", ix), "Retry")
                                    .on_click(act(shell, move |this, _, cx| {
                                        this.agents.update(cx, |a, cx| a.retry(&retry, ix, cx));
                                    }))
                                    .test_support(),
                            ),
                    )
                })
                .test_support()
                .into_any_element()
        }
        Entry::Restore(restore) => restore_element(ix, &restore, &item, shell, sid, mono),
        Entry::Agent { text, at, .. } => {
            let group: SharedString = format!("message-{ix}").into();
            let tools = (!item.streaming).then(|| {
                toolbar(
                    ix,
                    at,
                    MessageActions::default(),
                    None,
                    &item,
                    shell,
                    sid,
                    group.clone(),
                )
            });
            div()
                .id(eid("entry", ix))
                .group(group)
                .on_mouse_down(gpui_kit::MouseButton::Left, selection_press(sid, shell))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    selection_menu_on(sid, true, line_height, shell),
                )
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    selection_menu_on_release(sid, true, line_height, shell),
                )
                .text_size(size(font))
                .line_height(size(line_height))
                .child(diagrams::drawn(
                    agent_markdown(eid("agent-text", ix), text.clone(), mono),
                    MarkdownExtensions::default(),
                    diagrams::Place::Message {
                        session: sid.clone(),
                        row: ix,
                    },
                    mono,
                    shell,
                ))
                .when(item.streaming, |this| {
                    this.child(
                        div()
                            .id(eid("caret", ix))
                            .w(size(theme::CARET_WIDTH))
                            .h(size(font))
                            .bg(color(theme::FOREGROUND))
                            .test_support(),
                    )
                })
                .children(tools)
                .test_support()
                .into_any_element()
        }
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
                        .min_h(theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE))
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_6))
                        .cursor_pointer()
                        .text_size(theme::text(theme::TEXT_BASE))
                        .text_color(color(theme::MUTED))
                        .child(format!("Thought for {secs}s"))
                        .child(chevron(item.expanded))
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
            // A card of checkboxes (`Main.dc.html` @ `33b7fe5`).
            let mut plan = div()
                .id(eid("entry", ix))
                .flex()
                .flex_col()
                .py(size(theme::SPACE_8))
                .px(size(theme::SPACE_12))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_CARD))
                .text_size(theme::text(theme::TEXT_BASE))
                .line_height(theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE));
            for (n, p) in items.iter().enumerate() {
                let done = p.status == PlanStatus::Done;
                let current = p.status == PlanStatus::InProgress;
                plan = plan.child(
                    div()
                        .id(ElementId::Name(format!("plan-{ix}-{n}").into()))
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .text_color(color(if done {
                            theme::MUTED
                        } else {
                            theme::FOREGROUND_BRIGHT
                        }))
                        .child(
                            div()
                                .size(size(theme::PLAN_CHECKBOX))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(size(theme::RADIUS_CHECKBOX))
                                .border(size(theme::PLAN_CHECKBOX_BORDER))
                                .border_color(color(if done {
                                    theme::fill(theme::SUCCESS)
                                } else if current {
                                    theme::AGENT
                                } else {
                                    theme::SUBTLE
                                }))
                                .when(done, |b| {
                                    b.bg(color(theme::fill(theme::SUCCESS)))
                                        .text_color(color(theme::ON_FILL))
                                        .text_size(theme::text(theme::TEXT_PLAN_TICK))
                                        .font_weight(FontWeight::BOLD)
                                        .child("\u{2713}")
                                }),
                        )
                        .child(div().when(done, |t| t.line_through()).child(p.text.clone()))
                        .test_support(),
                );
            }
            plan.test_support().into_any_element()
        }
        Entry::Tool(call) => match item.header.clone() {
            Some(header) => {
                let folded = header.folded && item.task.is_none();
                div()
                    .flex()
                    .flex_col()
                    .child(turn_header(ix, &header, shell, sid))
                    .when(!folded, |d| {
                        d.child(tool_element(ix, &call, &item, shell, sid, mono))
                    })
                    .into_any_element()
            }
            None => tool_element(ix, &call, &item, shell, sid, mono),
        },
        Entry::Permission(request) => permission_element(ix, &request, &item, shell, sid, mono),
        Entry::PlanReview(plan) => {
            let Some(state) = &item.plan else {
                return div().into_any_element();
            };
            let place = crate::plan_card::Place {
                ix,
                shell,
                sid,
                mono,
                font,
                line_height,
            };
            crate::plan_card::card(
                &place,
                &plan,
                state,
                item.expanded,
                item.copied,
                item.plan_menu,
            )
        }
        Entry::CodeReview(review) => match &item.review {
            Some(state) => {
                let place = crate::plan_card::Place {
                    ix,
                    shell,
                    sid,
                    mono,
                    font,
                    line_height,
                };
                crate::review_card::card(&place, &review, state)
            }
            None => div().into_any_element(),
        },
        Entry::Session(step) => match item.session {
            Some(state) => {
                let place = crate::session_messages::Place { ix, sid, shell };
                crate::session_messages::step(&place, &step, item.expanded, state)
            }
            None => div().into_any_element(),
        },
        Entry::Question(request) => crate::question_card::question_element(
            ix,
            &request,
            &item.agent,
            item.question.as_ref(),
            shell,
            sid,
            mono,
        ),
        Entry::Notice(notice) => notice_element(ix, &notice, &item, shell, sid),
        Entry::SelfStarted { reason, .. } => self_started_element(ix, reason.as_deref()),
        Entry::PullRequest(line) => pull_request_element(ix, &line),
        Entry::Tests(line) => {
            crate::tests_line::element(ix, &line, item.tests.unwrap_or_default(), shell, sid)
        }
        Entry::TurnSummary { .. } => summary_element(ix, &item, shell, sid),
        Entry::Compaction {
            status,
            summary,
            before,
            after,
            ..
        } => compaction_element(ix, status, &summary, before, after, &item, shell, sid),
        Entry::TurnEnd { at, record } => {
            let (short, full) = turn_time(at, &jiff::tz::TimeZone::system());
            // A side chat's agent and model are the session's (`029` US1.7).
            let mut rest = Vec::new();
            if !item.side {
                rest.push(item.agent.clone());
                rest.extend(record.model.clone());
            }
            rest.extend(
                record
                    .cost
                    .as_ref()
                    .map(|(cents, currency)| cost_text(*cents, currency)),
            );
            rest.push(crate::agent_sessions::duration_text(
                record.duration_ms() / 1000,
            ));
            let text = format!("{short} \u{b7} {}", rest.join(" \u{b7} "));
            div()
                .id(eid("turn-footer", ix))
                .aria_label(text)
                .flex()
                .justify_end()
                .gap(size(theme::SPACE_6))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::SUBTLE))
                .child(
                    div()
                        .id(eid("turn-time", ix))
                        .aria_label(full.clone())
                        .child(short)
                        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                        .test_support(),
                )
                .child(
                    div()
                        .id(eid("turn-details", ix))
                        .child(format!("\u{b7} {}", rest.join(" \u{b7} ")))
                        .test_support(),
                )
                .test_support()
                .into_any_element()
        }
    }
}

/// A sent message's text: whole, or folded to its first lines, a "Show N
/// more lines" and its last line when it is long (US2.8).
fn user_text(
    ix: usize,
    text: &str,
    font: f32,
    expanded: bool,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    // Selectable, so part of a message can be copied (US2.2).
    let selectable =
        |id: &'static str, text: String| gpui_kit::base::SelectableText::new(eid(id, ix), text);
    // Characters on a line of the bubble, for counting wrapped lines: its
    // widest text width (85% of the widest column, less its padding) over
    // half the font size, a fair average for Inter.
    let columns = ((theme::chat_width_px() - 2. * theme::SPACE_24) * theme::USER_BUBBLE_MAX_SHARE
        - 2. * theme::SPACE_14)
        / (font / 2.);
    let Some(folded) = coris_agent::collapse(text, columns as usize) else {
        return div()
            .child(selectable("user-text", text.to_owned()))
            .into_any_element();
    };
    let sid = sid.clone();
    // On the right of the bubble, as in Claude Code.
    let toggle = move |label: String, id: &'static str| {
        let sid = sid.clone();
        div().flex().justify_end().child(
            link(eid(id, ix), label.clone())
                .aria_label(label)
                .on_click(act(shell, move |this, _, cx| {
                    this.toggle_entry(&sid, ix, cx)
                }))
                .test_support(),
        )
    };
    if expanded {
        return div()
            .flex()
            .flex_col()
            .child(selectable("user-text", text.to_owned()))
            .child(toggle("Show less".into(), "show-less"))
            .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .opacity(theme::OPACITY_COLLAPSED)
                .child(selectable("user-text-head", folded.head)),
        )
        .child(toggle(
            format!("Show {} more lines", folded.hidden),
            "show-more",
        ))
        .child(selectable("user-text-last", folded.last))
        .into_any_element()
}

/// "Completed N steps in T ›": folds the turn's steps.
fn turn_header(
    ix: usize,
    header: &TurnHeader,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let (sid, first) = (sid.clone(), header.first);
    let text = format!(
        "Completed {} step{} in {}",
        header.steps,
        if header.steps == 1 { "" } else { "s" },
        crate::agent_sessions::duration_text(header.secs)
    );
    div()
        .id(eid("turn-header", ix))
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .min_h(theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE))
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::MUTED))
        .child(text)
        .child(chevron(!header.folded))
        .on_click(act(shell, move |this, _, cx| {
            this.toggle_fold(&sid, first, cx)
        }))
        .test_support()
        .into_any_element()
}

/// A cost in hundredths of its currency: "$1.50", or "1.50 EUR".
fn cost_text(hundredths: u64, currency: &str) -> String {
    let amount = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    if currency == "USD" {
        format!("${amount}")
    } else {
        format!("{amount} {currency}")
    }
}

/// A left press in the transcript: where a selection dragged from it
/// starts.
fn selection_press(
    sid: &SessionId,
    shell: &WeakEntity<Shell>,
) -> impl Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut App) + 'static {
    let (sid, shell) = (sid.clone(), shell.clone());
    move |event, _, cx| {
        shell
            .update(cx, |this, cx| {
                this.agents
                    .update(cx, |a, _| a.press_selection(&sid, event.position))
            })
            .ok();
    }
}

/// Right-click on a selection: its toolbar opens over the clicked line.
fn selection_menu_on(
    sid: &SessionId,
    quotable: bool,
    line_height: f32,
    shell: &WeakEntity<Shell>,
) -> impl Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut App) + 'static {
    let (sid, shell) = (sid.clone(), shell.clone());
    move |event, window, cx| {
        let at = event.position;
        open_selection_menu(&sid, quotable, &shell, (at, at), line_height, window, cx)
    }
}

/// Releasing the button after selecting text opens the same toolbar,
/// without a right-click. Deferred: the selection settles on this release.
fn selection_menu_on_release(
    sid: &SessionId,
    quotable: bool,
    line_height: f32,
    shell: &WeakEntity<Shell>,
) -> impl Fn(&gpui_kit::MouseUpEvent, &mut Window, &mut App) + 'static {
    let (sid, shell) = (sid.clone(), shell.clone());
    move |event, window, cx| {
        let (sid, shell, end) = (sid.clone(), shell.clone(), event.position);
        window.defer(cx, move |window, cx| {
            let start = shell
                .upgrade()
                .and_then(|s| s.read(cx).agents.read(cx).session(&sid)?.selection_press)
                .unwrap_or(end);
            open_selection_menu(
                &sid,
                quotable,
                &shell,
                (start, end),
                line_height,
                window,
                cx,
            )
        });
    }
}

/// Where the selection toolbar's bottom left goes for a selection dragged
/// from `start` to `end`: at the first line's left end, a gap above its
/// top. The pointer is taken to be half a line under the line's top.
fn selection_toolbar_at(
    (start, end): (
        gpui_kit::Point<gpui_kit::Pixels>,
        gpui_kit::Point<gpui_kit::Pixels>,
    ),
    line_height: f32,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    let half = gpui_kit::px(line_height / 2.);
    let first = if (start.y - end.y).abs() < half {
        gpui_kit::point(start.x.min(end.x), start.y.min(end.y))
    } else if start.y < end.y {
        start
    } else {
        end
    };
    gpui_kit::point(first.x, first.y - half - size(theme::SPACE_4))
}

/// Opens the selection toolbar over the selection when text is selected.
fn open_selection_menu(
    sid: &SessionId,
    quotable: bool,
    shell: &WeakEntity<Shell>,
    ends: (
        gpui_kit::Point<gpui_kit::Pixels>,
        gpui_kit::Point<gpui_kit::Pixels>,
    ),
    line_height: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let text = gpui_kit::base::TextSelection::selected_text(window, cx);
    if text.trim().is_empty() {
        return;
    }
    let at = selection_toolbar_at(ends, line_height);
    shell
        .update(cx, |this, cx| {
            this.agents.update(cx, |a, cx| {
                a.open_selection_menu(
                    sid,
                    crate::agent_sessions::SelectionMenu { text, at, quotable },
                    cx,
                )
            });
        })
        .ok();
}

/// A button of the selection toolbar.
fn selection_button(id: &'static str, label: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(theme::room(
            theme::SELECTION_BUTTON_HEIGHT,
            theme::TEXT_BASE,
        ))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .flex_shrink_0()
        .rounded(size(theme::RADIUS_CHIP))
        .cursor_pointer()
        .hover(|this| this.bg(color(theme::SELECTED)))
        .child(label)
}

/// The toolbar over a selection, in one row just above its first line
/// (`057` FR-006), with a backdrop that closes it.
fn selection_overlay(
    sid: &SessionId,
    menu: crate::agent_sessions::SelectionMenu,
    side: bool,
    side_offered: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (close, copy) = (sid.clone(), sid.clone());
    let text = menu.text.clone();
    let mut frame = div()
        .id("selection-menu")
        .occlude()
        .p(size(theme::SPACE_2))
        .flex()
        .flex_row()
        .items_center()
        .gap(size(theme::SPACE_2))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .shadow_lg()
        .text_size(theme::text(theme::TEXT_BASE));
    // An agent reply's selection can be asked about beside the session.
    if menu.quotable && side_offered {
        let (sid, text) = (sid.clone(), menu.text.clone());
        frame = frame.child(
            selection_button("selection-side-chat", "Ask in a Side Chat")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents
                        .update(cx, |a, cx| a.close_selection_menu(&sid, cx));
                    this.open_side_chat(&sid, Some(text.clone()), window, cx);
                }))
                .test_support(),
        );
    }
    // In a side chat, Quote goes to the session's draft (`029` US2.3).
    if menu.quotable && side {
        let (sid, text) = (sid.clone(), menu.text.clone());
        frame = frame.child(
            selection_button("selection-insert", "Insert as quote")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents
                        .update(cx, |a, cx| a.close_selection_menu(&sid, cx));
                    this.insert_side_text(&sid, text.clone(), window, cx);
                }))
                .test_support(),
        );
    }
    if menu.quotable && !side {
        let (sid, text) = (sid.clone(), menu.text.clone());
        frame = frame.child(
            selection_button("selection-quote", "Quote")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents
                        .update(cx, |a, cx| a.close_selection_menu(&sid, cx));
                    this.quote_into(&sid, &text, window, cx);
                }))
                .test_support(),
        );
    }
    if !side {
        let (sid, text) = (sid.clone(), menu.text.clone());
        frame = frame.child(
            selection_button("selection-send", "Send to Session\u{2026}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.agents
                        .update(cx, |a, cx| a.close_selection_menu(&sid, cx));
                    this.send_to_session(&sid, &text, window, cx);
                }))
                .test_support(),
        );
    }
    frame = frame.child(
        selection_button("selection-copy", "Copy")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.clone()));
                this.agents
                    .update(cx, |a, cx| a.close_selection_menu(&copy, cx));
            }))
            .test_support(),
    );
    let backdrop_close = close.clone();
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("selection-menu-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.agents
                        .update(cx, |a, cx| a.close_selection_menu(&backdrop_close, cx));
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        this.agents
                            .update(cx, |a, cx| a.close_selection_menu(&close, cx));
                    }),
                )
                .test_support(),
        )
        .child(deferred(
            gpui_kit::anchored()
                .position(menu.at)
                .anchor(gpui_kit::Anchor::BottomLeft)
                .child(frame.test_support()),
        ))
        .into_any_element()
}

/// The toolbar under a message or reply: its time, then Copy, and on a
/// user message Edit message, Restore checkpoint and Fork from here in a
/// group when the session can do them (`064` US1.4). It shows on hover;
/// the time of a turn's last reply, and a checkpoint, always show (US2.3).
#[allow(clippy::too_many_arguments)]
fn toolbar(
    ix: usize,
    at: u64,
    actions: MessageActions,
    checkpoint: Option<u64>,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    group: SharedString,
) -> AnyElement {
    let (time, full) = turn_time(checkpoint.unwrap_or(at), &jiff::tz::TimeZone::system());
    let (copy_sid, edit_sid, restore_sid, fork_sid) =
        (sid.clone(), sid.clone(), sid.clone(), sid.clone());
    let user = matches!(item.entry, Entry::User { .. });
    let button = |name: &'static str, token: Codicon| {
        div()
            .id(eid(name, ix))
            .aria_label(name)
            .when(user, |b| {
                b.w(size(theme::TOOLBAR_BUTTON + 2.))
                    .h(theme::room(theme::TOOLBAR_BUTTON, theme::TEXT_BASE))
            })
            .when(!user, |b| b.size(size(theme::TOOLBAR_BUTTON)))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_ICON_BUTTON))
            .cursor_pointer()
            .hover(|b| b.bg(color(theme::ELEVATED)))
            .child(codicon(token, theme::ICON_SIZE_SMALL, theme::MUTED))
    };
    // The time stays visible on a turn's last reply; the rest shows on hover.
    let hidden =
        |b: gpui_kit::Div, group: SharedString| b.opacity(0.).group_hover(group, |s| s.opacity(1.));
    let buttons = hidden(
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            // A user message's buttons sit in one bordered group.
            .when(user, |b| {
                b.gap_0()
                    .p(size(1.))
                    .rounded(size(theme::RADIUS_ICON_BUTTON + 2.))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::ELEVATED))
            }),
        group.clone(),
    );
    let tip = |text: &'static str| {
        move |window: &mut Window, cx: &mut App| Tooltip::new(text).build(window, cx)
    };
    div()
        .id(eid("toolbar", ix))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .when(!time.is_empty(), |b| {
            let time_box = if item.last_reply || checkpoint.is_some() {
                div()
            } else {
                hidden(div(), group.clone())
            };
            let (label, full): (SharedString, SharedString) = match checkpoint {
                // The checkpoint line (`064` US1.3).
                Some(_) => (
                    format!("Checkpoint \u{b7} {time}").into(),
                    "Checkpoint saved before this message".into(),
                ),
                None => (time.into(), full.into()),
            };
            b.child(
                time_box.child(
                    div()
                        .id(eid("message-time", ix))
                        .aria_label(label.clone())
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::SUBTLE))
                        .when(checkpoint.is_some(), |b| {
                            b.child(codicon(
                                Codicon::History,
                                theme::ICON_SIZE_SMALL,
                                theme::SUBTLE,
                            ))
                        })
                        .child(label)
                        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                        .test_support(),
                ),
            )
        })
        .child(
            buttons
                .when(actions.edit, |b| {
                    b.child(
                        button("edit-message", Codicon::Edit)
                            .tooltip(tip("Edit message"))
                            .on_click(act(shell, move |this, window, cx| {
                                this.edit_message(&edit_sid, ix, window, cx);
                            }))
                            .test_support(),
                    )
                })
                .when(actions.restore, |b| {
                    b.child(
                        button("restore-checkpoint", Codicon::Discard)
                            .tooltip(tip("Restore checkpoint"))
                            .on_click(act(shell, move |this, window, cx| {
                                this.restore_checkpoint(&restore_sid, ix, window, cx);
                            }))
                            .test_support(),
                    )
                })
                .when(actions.fork, |b| {
                    b.child(
                        button("fork-message", Codicon::RepoForked)
                            .tooltip(tip("Fork from here"))
                            .on_click(act(shell, move |this, window, cx| {
                                this.fork_from(
                                    &fork_sid,
                                    crate::agent_sessions::ForkFrom::Message(ix),
                                    window,
                                    cx,
                                );
                            }))
                            .test_support(),
                    )
                })
                .child(
                    button(
                        "copy-message",
                        if item.copied {
                            Codicon::Check
                        } else {
                            Codicon::Copy
                        },
                    )
                    .when(user, |b| b.tooltip(tip("Copy")))
                    .on_click(act(shell, move |this, _, cx| {
                        this.agents
                            .update(cx, |a, cx| a.copy_entry(&copy_sid, ix, cx));
                    }))
                    .test_support(),
                )
                .when(!item.side, |b| {
                    let sid = sid.clone();
                    b.child(
                        button("send-message", Codicon::Send)
                            .tooltip(tip("Send to Session\u{2026}"))
                            .on_click(act(shell, move |this, window, cx| {
                                this.send_entry(&sid, ix, window, cx);
                            }))
                            .test_support(),
                    )
                })
                .when(
                    item.side && matches!(item.entry, Entry::Agent { .. }),
                    |b| {
                        let sid = sid.clone();
                        b.child(
                            button("side-chat-insert", Codicon::Newline)
                                .tooltip(|window, cx| {
                                    Tooltip::new("Insert into the session's draft")
                                        .build(window, cx)
                                })
                                .on_click(act(shell, move |this, window, cx| {
                                    this.insert_side_answer(&sid, ix, window, cx);
                                }))
                                .test_support(),
                        )
                    },
                ),
        )
        .test_support()
        .into_any_element()
}

/// Above the composer: the worktree's setup, or Reopen when the worktree is
/// gone (`065`).
fn worktree_notes(
    agents: &Entity<AgentSessions>,
    info: &coris_agent::SessionInfo,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let shell = cx.entity().downgrade();
    let mono = Fonts::mono(cx);
    if let Some(setup) = agents
        .read(cx)
        .session(&info.id)
        .and_then(|s| s.setup.as_ref())
    {
        return Some(crate::worktree_run::setup_card(
            setup, &shell, &info.id, &mono,
        ));
    }
    let coris_agent::SessionWorkdir::Worktree {
        worktree, branch, ..
    } = &info.workdir
    else {
        return None;
    };
    (!worktree.exists() && !info.state.is_live_turn())
        .then(|| crate::worktree_run::reopen_banner(&info.id, branch, cx))
}

/// Whether a restore can be undone: until the next message, and only when
/// the agent's conversation it cut was kept aside (`064` R6).
pub(crate) fn can_undo(restore: &coris_agent::Restore) -> bool {
    restore.undo && (restore.dropped.is_empty() || restore.agent_session.is_some())
}

/// A small text button of the chat: Cancel, Send, Fork it.
fn text_button(id: ElementId, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .aria_label(label)
        .cursor_pointer()
        .h(theme::room(theme::TOOLBAR_BUTTON, theme::TEXT_SM))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .text_size(theme::text(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |b| {
            b.bg(color(theme::fill(theme::PRIMARY)))
                .text_color(color(theme::ON_FILL))
        })
        .when(!primary, |b| {
            b.border_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .hover(|b| b.bg(color(theme::ELEVATED)))
        })
        .child(label)
}

/// A message edited in place (`064` US2): its text in an editor, the tick
/// that restores the code, what moves to an earlier attempt, Cancel and
/// Send. Esc cancels.
fn inline_editor(
    ix: usize,
    edit: crate::agent_sessions::InlineEdit,
    checkpoint: Option<u64>,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    font: f32,
) -> AnyElement {
    let (key_sid, tick_sid, cancel_sid, send_sid) =
        (sid.clone(), sid.clone(), sid.clone(), sid.clone());
    let key_shell = shell.clone();
    let tick = checkpoint.map(|at| {
        let (time, _) = turn_time(at, &jiff::tz::TimeZone::system());
        let on = edit.restore_code;
        div()
            .id(eid("edit-restore-code", ix))
            .aria_label("Also restore the code")
            .aria_selected(on)
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(
                div()
                    .size(size(theme::GRAPH_CHECKBOX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_CHECKBOX))
                    .border_1()
                    .border_color(color(if on {
                        theme::fill(theme::PRIMARY)
                    } else {
                        theme::BORDER_STRONG
                    }))
                    .bg(color(if on {
                        theme::fill(theme::PRIMARY)
                    } else {
                        theme::SUNKEN
                    }))
                    .when(on, |b| {
                        b.child(codicon(Codicon::Check, theme::SPACE_10, theme::ON_FILL))
                    }),
            )
            .child(format!("Also restore the code to {time}"))
            .on_click(act(shell, move |this, _, cx| {
                this.toggle_edit_restore(&tick_sid, cx);
            }))
            .test_support()
    });
    let hint = (checkpoint.is_some() && edit.restore_code && edit.agent_files > 0).then(|| {
        let n = edit.agent_files;
        format!(
            "{n} file{} the agent changed after this message go back",
            if n == 1 { "" } else { "s" }
        )
    });
    let later = (edit.later > 0).then(|| {
        let n = edit.later;
        format!(
            "{n} message{} after this one move to an earlier attempt",
            if n == 1 { "" } else { "s" }
        )
    });
    div()
        .id(eid("entry", ix))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                key_shell
                    .update(cx, |this, cx| {
                        this.cancel_edit(&key_sid, cx);
                        let _ = window;
                    })
                    .ok();
            }
        })
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .child(
            div()
                .id(eid("edit-box", ix))
                .w_full()
                .py(size(theme::SPACE_8))
                .px(size(theme::SPACE_14))
                .rounded(size(theme::RADIUS_INPUT))
                .border_1()
                .border_color(color(theme::fill(theme::PRIMARY)))
                .bg(color(theme::ELEVATED))
                .child(composer::styled_input(
                    input::Textarea::new(&edit.input).appearance(false),
                    font,
                ))
                .test_support(),
        )
        .children(tick)
        .children(hint.map(|hint| {
            div()
                .id(eid("edit-hint", ix))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::SUBTLE))
                .child(hint)
                .test_support()
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .flex_1()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::SUBTLE))
                        .children(later.map(|later| {
                            div().id(eid("edit-later", ix)).child(later).test_support()
                        })),
                )
                .child(
                    text_button(eid("edit-cancel", ix), "Cancel", false)
                        .on_click(act(shell, move |this, _, cx| {
                            this.cancel_edit(&cancel_sid, cx);
                        }))
                        .test_support(),
                )
                .child(
                    text_button(eid("edit-send", ix), "Send", true)
                        .on_click(act(shell, move |this, window, cx| {
                            this.send_edit(&send_sid, window, cx);
                        }))
                        .test_support(),
                ),
        )
        .test_support()
        .into_any_element()
}

/// A restore (`064` US3.7): the divider "Restored to <time> · Undo", then
/// what the cut dropped as one "Earlier attempt" row with Fork it, which
/// unfolds read only.
fn restore_element(
    ix: usize,
    restore: &coris_agent::Restore,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let at = restore.to.as_ref().map_or(restore.at, |t| t.at);
    let (time, full) = turn_time(at, &jiff::tz::TimeZone::system());
    let (undo_sid, open_sid, fork_sid) = (sid.clone(), sid.clone(), sid.clone());
    let rule = || div().flex_1().h(size(1.)).bg(color(theme::BORDER_STRONG));
    let divider = div()
        .id(eid("restore-divider", ix))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::SUBTLE))
        .child(rule())
        .child(
            div()
                .id(eid("restored-to", ix))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .child(codicon(
                    Codicon::History,
                    theme::ICON_SIZE_SMALL,
                    theme::SUBTLE,
                ))
                .child(format!("Restored to {time}"))
                .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                .test_support(),
        )
        .when(can_undo(restore), |b| {
            b.child("\u{b7}").child(
                link(eid("restore-undo", ix), "Undo")
                    .on_click(act(shell, move |this, _, cx| {
                        this.undo_restore(&undo_sid, ix, cx);
                    }))
                    .test_support(),
            )
        })
        .child(rule())
        .test_support();
    let messages = restore.messages();
    let attempt = (messages > 0).then(|| {
        let open = item.expanded;
        let (added, removed) = item.attempt_lines;
        let mut label = format!(
            "Earlier attempt \u{b7} {messages} message{}",
            if messages == 1 { "" } else { "s" }
        );
        if added > 0 || removed > 0 {
            label.push_str(&format!(" \u{b7} +{added} \u{2212}{removed}"));
        }
        let body = open.then(|| {
            div()
                .id(eid("attempt-body", ix))
                .pl(size(theme::SPACE_12))
                .border_l(size(theme::QUOTE_BAR_WIDTH))
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::MUTED))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .children(restore.dropped.iter().enumerate().filter_map(|(i, e)| {
                    let text = coris_agent::entry_markdown(e)?;
                    let id = eid(&format!("attempt-{ix}"), i);
                    let view = agent_markdown(id.clone(), text, mono);
                    // The user's own words stay as they were written.
                    if matches!(e, Entry::User { .. }) {
                        return Some(view);
                    }
                    let place = diagrams::Place::Fixed {
                        session: sid.clone(),
                        row: Some(ix),
                        name: id,
                    };
                    let base = MarkdownExtensions::default();
                    Some(diagrams::drawn(view, base, place, mono, shell))
                }))
                .test_support()
        });
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .child(
                        div()
                            .id(eid("attempt", ix))
                            .aria_label("Earlier attempt")
                            .aria_expanded(open)
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_4))
                            .cursor_pointer()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(codicon(
                                if open {
                                    Codicon::ChevronDown
                                } else {
                                    Codicon::ChevronRight
                                },
                                theme::ICON_SIZE_SMALL,
                                theme::MUTED,
                            ))
                            .child(label)
                            .on_click(act(shell, move |this, _, cx| {
                                this.toggle_entry(&open_sid, ix, cx);
                            }))
                            .test_support(),
                    )
                    .when(restore.code.is_some() && !item.side, |b| {
                        b.child(
                            link(eid("attempt-fork", ix), "Fork it")
                                .text_size(theme::text(theme::TEXT_SM))
                                .on_click(act(shell, move |this, window, cx| {
                                    this.fork_from(
                                        &fork_sid,
                                        crate::agent_sessions::ForkFrom::Attempt(ix),
                                        window,
                                        cx,
                                    );
                                }))
                                .test_support(),
                        )
                    }),
            )
            .children(body)
    });
    div()
        .id(eid("entry", ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .child(divider)
        .children(attempt)
        .test_support()
        .into_any_element()
}

/// Whether entry `ix` is a reply with no later reply before the next
/// message: its time stays visible (US2.3).
fn is_last_reply(entries: &[Entry], ix: usize) -> bool {
    matches!(entries.get(ix), Some(Entry::Agent { .. }))
        && !entries[ix + 1..]
            .iter()
            .take_while(|e| !opens_turn(e))
            .any(|e| matches!(e, Entry::Agent { .. }))
}

/// When a turn ended, in the given zone: the time under the turn
/// ("3:42 PM") and its tooltip with the date and the zone.
pub(crate) fn turn_time(at: u64, tz: &jiff::tz::TimeZone) -> (String, String) {
    let Ok(when) = jiff::Timestamp::from_millisecond(at as i64) else {
        return (String::new(), String::new());
    };
    let when = when.to_zoned_datetime(tz.clone());
    (
        when.strftime("%-I:%M %p").to_string(),
        when.strftime("%A, %B %-d, %Y %-I:%M:%S %p %Z (%:Q, UTC%:z)")
            .to_string(),
    )
}

/// A tool call: the group's line on its first call, and the call's row
/// when the group is open (`Main.dc.html` @ `33b7fe5`).
fn tool_element(
    ix: usize,
    call: &ToolCall,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    if let Some(agent) = &item.subagent {
        return div()
            .id(eid("entry", ix))
            .flex()
            .flex_col()
            .children(
                item.subagent_group
                    .as_ref()
                    .map(|all| crate::subagents::group_header(ix, all, shell, sid)),
            )
            .child(crate::subagents::block(
                ix,
                agent,
                item.column,
                shell,
                sid,
                mono,
            ))
            .test_support()
            .into_any_element();
    }
    if let Some(task) = &item.task {
        return div()
            .id(eid("entry", ix))
            .child(crate::background_tasks::card(task, shell, sid, mono))
            .test_support()
            .into_any_element();
    }
    // The pictures stay in view when the group closes (`088` US3.3).
    let pictures = |calls: &[ToolCall]| {
        let at = crate::tool_pictures::Place {
            row: ix.to_string(),
            column: item.column,
            shell,
            sid,
        };
        crate::tool_pictures::under(calls, &at)
    };
    match &item.group {
        Some(GroupPlace::First { group, calls, open }) => {
            let mut frame = div()
                .id(eid("entry", ix))
                .flex()
                .flex_col()
                .child(group_line(ix, group, calls, *open, item, shell, sid, mono));
            if *open {
                frame = frame.child(
                    div()
                        .mt(size(theme::SPACE_4))
                        .child(tool_row(ix, call, item, shell, sid, mono)),
                );
            }
            let shown = if *open {
                std::slice::from_ref(call)
            } else {
                calls
            };
            frame = frame.children(pictures(shown));
            frame.test_support().into_any_element()
        }
        _ => div()
            .id(eid("entry", ix))
            .child(tool_row(ix, call, item, shell, sid, mono))
            .children(pictures(std::slice::from_ref(call)))
            .test_support()
            .into_any_element(),
    }
}

impl Item {
    /// A path as the session shows it: relative to its folder, or with the
    /// name of the added folder it is in (`085` US4.5).
    fn shown(&self, path: &Path) -> String {
        shown(path, &self.workdir, &self.folders)
    }
}

fn shown(path: &Path, workdir: &Path, folders: &[PathBuf]) -> String {
    coris_agent::folders::shown(path, workdir, folders)
        .display()
        .to_string()
}

/// The caret's place after the last character of `text`.
pub(crate) fn end_of(text: &str) -> input::Position {
    let last = text.rsplit('\n').next().unwrap_or_default();
    input::Position::new(
        text.matches('\n').count() as u32,
        last.encode_utf16().count() as u32,
    )
}

/// What a tool call names: its command, else its server's tool and what that
/// was given (`088`), else its path inside the session's folders, else its
/// title.
fn tool_target(call: &ToolCall, workdir: &Path, folders: &[PathBuf]) -> String {
    let text = match (&call.command, &call.mcp, call.targets().first()) {
        (Some(command), ..) => command.clone(),
        (None, Some(mcp), _) => format!("{} {}", mcp.label(), mcp.detail),
        (None, None, Some(path)) => shown(path, workdir, folders),
        (None, None, None) => call.title.clone(),
    };
    // One line, so a script or a heredoc does not break the row: its first
    // line with text, and "…" when more follows.
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default().to_owned();
    if lines.next().is_some() {
        first + "\u{2026}"
    } else {
        first
    }
}

/// "+51 −3" as two colored spans.
fn line_counts(added: usize, removed: usize) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if added > 0 {
        out.push(
            div()
                .text_color(color(theme::SUCCESS))
                .child(format!("+{added}"))
                .into_any_element(),
        );
    }
    if removed > 0 {
        out.push(
            div()
                .text_color(color(theme::DANGER))
                .child(format!("\u{2212}{removed}"))
                .into_any_element(),
        );
    }
    out
}

/// The line over a turn the agent began by itself (`BackgroundTasks.dc.html`
/// card 4).
fn self_started_element(ix: usize, reason: Option<&str>) -> AnyElement {
    let text = coris_agent::self_started_text(reason);
    let rule = || div().flex_1().h(size(1.)).bg(color(theme::BORDER_STRONG));
    div()
        .id(eid("self-started", ix))
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(rule())
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .child(codicon(Codicon::Sync, theme::TASK_ROW_ICON, theme::PRIMARY))
                .child(text),
        )
        .child(rule())
        .test_support()
        .into_any_element()
}

/// What became of the pull request (`PullRequest.dc.html` card 13).
fn pull_request_element(ix: usize, line: &coris_agent::pull_request::PrLine) -> AnyElement {
    use coris_agent::pull_request::PrLineKind;
    let (icon, token) = match &line.kind {
        PrLineKind::Merged { .. } => (Codicon::GitMerge, theme::PURPLE),
        PrLineKind::Closed => (Codicon::GitPullRequestClosed, theme::DANGER),
        PrLineKind::TurnedOff { .. } | PrLineKind::FixingEnded(_) => {
            (Codicon::Warning, theme::WARNING)
        }
        PrLineKind::Checks { failed: 0, .. } => (Codicon::Check, theme::SUCCESS),
        PrLineKind::Checks { .. } => (Codicon::Error, theme::DANGER),
    };
    let time = turn_time(line.at, &jiff::tz::TimeZone::system()).0;
    let text = format!("{} \u{b7} {time}", line.text());
    let rule = || {
        div()
            .flex_1()
            .min_w(size(theme::SPACE_12))
            .h(size(1.))
            .bg(color(theme::BORDER_STRONG))
    };
    div()
        .id(eid("pr-line", ix))
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(rule())
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .child(codicon(icon, theme::TASK_ROW_ICON, token))
                .child(div().min_w_0().child(text)),
        )
        .child(rule())
        .test_support()
        .into_any_element()
}

/// "Context compacted · 180k → 21k tokens ⌄": counts only when both are
/// known, and the summary under it when opened (US6.5).
#[allow(clippy::too_many_arguments)]
fn compaction_element(
    ix: usize,
    status: coris_agent::CompactionStatus,
    summary: &str,
    before: Option<u64>,
    after: Option<u64>,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    use coris_agent::CompactionStatus as S;
    let text = match status {
        S::InProgress => "Compacting\u{2026}".to_owned(),
        S::Failed => "Compaction failed".to_owned(),
        S::Cancelled => "Compaction cancelled".to_owned(),
        S::Completed => match (before, after) {
            (Some(b), Some(a)) => format!(
                "Context compacted \u{b7} {} \u{2192} {} tokens",
                compact_tokens(b),
                compact_tokens(a)
            ),
            _ => "Context compacted".to_owned(),
        },
    };
    let has_summary = status == S::Completed && !summary.trim().is_empty();
    let sid = sid.clone();
    let line = div()
        .id(eid("compaction", ix))
        .aria_label(text.clone())
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(div().flex_1().h(size(1.)).bg(color(theme::BORDER_STRONG)))
        .child(text)
        .when(has_summary, |l| l.child(chevron(item.expanded)))
        .child(div().flex_1().h(size(1.)).bg(color(theme::BORDER_STRONG)))
        .when(has_summary, |l| {
            l.cursor_pointer().on_click(act(shell, move |this, _, cx| {
                this.toggle_entry(&sid, ix, cx)
            }))
        })
        .test_support();
    div()
        .flex()
        .flex_col()
        .child(line)
        .when(has_summary && item.expanded, |d| {
            d.child(
                div()
                    .id(eid("compaction-summary", ix))
                    .mt(size(theme::SPACE_6))
                    .text_color(color(theme::MUTED))
                    .child(summary.trim().to_owned())
                    .test_support(),
            )
        })
        .into_any_element()
}

pub(crate) fn chevron(open: bool) -> AnyElement {
    codicon(
        if open {
            Codicon::ChevronDown
        } else {
            Codicon::ChevronRight
        },
        theme::TIMELINE_CHEVRON,
        theme::MUTED,
    )
    .into_any_element()
}

/// The group's one line: what its calls did, or the latest running one.
#[allow(clippy::too_many_arguments)]
fn group_line(
    ix: usize,
    group: &ToolGroup,
    calls: &[ToolCall],
    open: bool,
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let sid = sid.clone();
    let mut line = div()
        .id(eid("tool-group", ix))
        .min_h(theme::line(theme::TIMELINE_LINE_HEIGHT, theme::TEXT_BASE))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .on_click(act(shell, move |this, _, cx| {
            this.toggle_group(&sid, ix, cx)
        }));
    match group.running.and_then(|i| calls.get(i)) {
        Some(running) => {
            line = line
                .child(running.kind.verb_ing())
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_BASE))
                        .child({
                            let target = tool_target(running, &item.workdir, &item.folders);
                            if target.ends_with('\u{2026}') {
                                target
                            } else {
                                target + "\u{2026}"
                            }
                        }),
                )
                .when(item.waiting, |l| {
                    l.child(
                        div()
                            .text_color(color(theme::MUTED))
                            .child("waiting for your approval"),
                    )
                });
        }
        None => {
            line = line
                .child(div().min_w_0().truncate().child(group.summary.clone()))
                .children(line_counts(group.added, group.removed))
                .when(group.failed > 0, |l| {
                    l.child(div().text_color(color(theme::MUTED)).child("\u{b7}"))
                        .child(
                            div()
                                .id(eid("tool-group-failed", ix))
                                .text_color(color(theme::DANGER))
                                .child(format!("{} failed", group.failed))
                                .test_support(),
                        )
                });
        }
    }
    line.child(chevron(open)).test_support().into_any_element()
}

/// What a server's tool was given, at the end of its row: an address loses its
/// start, which the tooltip has (`088`).
fn server_detail(ix: usize, detail: &str, mono: &SharedString) -> impl IntoElement + use<> {
    let whole = SharedString::from(detail.to_owned());
    div()
        .id(eid("tool-detail", ix))
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_right()
        .text_ellipsis_start()
        .font_family(mono.clone())
        .text_size(theme::code(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(whole.clone())
        .when(!whole.is_empty(), |d| {
            d.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
        })
        .test_support()
}

/// One call of an open group; a click opens its output or diff in place.
fn tool_row(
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
    let has_body = !call.output.is_empty() || !call.diffs.is_empty();
    let result: Option<AnyElement> = if call.added > 0 || call.removed > 0 {
        Some(
            div()
                .flex()
                .gap(size(theme::SPACE_4))
                .children(line_counts(call.added, call.removed))
                .into_any_element(),
        )
    } else if call.status == ToolStatus::Failed {
        Some(
            div()
                .text_color(color(theme::DANGER))
                .child("failed")
                .into_any_element(),
        )
    } else if !call.output.is_empty() && call.status.is_finished() {
        let lines: usize = call.output.iter().map(|o| o.lines().count()).sum();
        Some(
            div()
                .text_color(color(theme::MUTED))
                .child(if lines == 1 {
                    "1 line".to_owned()
                } else {
                    format!("{lines} lines")
                })
                .into_any_element(),
        )
    } else {
        None
    };
    let sid_toggle = sid.clone();
    let row = div()
        .id(eid("tool", ix))
        .h(theme::height(theme::TIMELINE_ROW_HEIGHT))
        .px(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .whitespace_nowrap()
        .text_size(theme::text(theme::TEXT_BASE))
        .when(has_body, |r| {
            r.cursor_pointer()
                .hover(|r| r.bg(color(theme::ELEVATED)))
                .on_click(act(shell, move |this, _, cx| {
                    this.toggle_entry(&sid_toggle, ix, cx)
                }))
        })
        .child(
            div()
                .id(eid("tool-status", ix))
                .w(size(theme::SPACE_12))
                .flex_shrink_0()
                .text_color(color(token))
                .child(glyph)
                .test_support(),
        )
        .map(|row| match &call.mcp {
            Some(mcp) => row
                .aria_label(tool_target(call, &item.workdir, &item.folders))
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_BASE))
                        .child(mcp.label()),
                )
                .child(match mcp.is_screenshot() {
                    true => {
                        let time = crate::question_card::clock(call.started_at);
                        server_detail(ix, &time, mono)
                    }
                    false => server_detail(ix, &mcp.detail, mono),
                }),
            None => row
                .child(call.kind.verb())
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_BASE))
                        .text_color(color(theme::MUTED))
                        .child(tool_target(call, &item.workdir, &item.folders)),
                )
                .child(div().flex_1()),
        })
        .children(result)
        .when_some(target_path.filter(|p| p.is_file()), |row, path| {
            row.child(
                div()
                    .id(eid("tool-open", ix))
                    .ml(size(theme::SPACE_6))
                    .cursor_pointer()
                    .text_color(color(theme::MUTED))
                    .hover(|l| l.text_color(color(theme::FOREGROUND_BRIGHT)))
                    .child("Open")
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
        .when(has_body, |r| r.child(chevron(item.expanded)))
        .test_support();
    let mut frame = div().flex().flex_col().child(row);
    if !item.expanded {
        return frame.into_any_element();
    }
    // The body: a sunken block of code-font lines, cut after
    // `TOOL_OUTPUT_LINES`.
    let block = |id: ElementId| {
        div()
            .id(id)
            .mt(size(theme::SPACE_2))
            .mb(size(theme::SPACE_6))
            .ml(size(theme::TIMELINE_BODY_INSET))
            .py(size(theme::SPACE_6))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN))
            .font_family(mono.clone())
            .text_size(theme::code(theme::TEXT_SM))
            .line_height(theme::code_line(
                theme::TIMELINE_CODE_LINE_HEIGHT,
                theme::TEXT_SM,
            ))
    };
    let code_line = |text: String, token: u32, bg: Option<u32>| {
        div()
            .px(size(theme::SPACE_10))
            .whitespace_nowrap()
            .text_color(color(token))
            .when_some(bg, |d, bg| d.bg(color(bg)))
            .child(text)
    };
    let more = |n: usize| {
        div()
            .px(size(theme::SPACE_10))
            .text_color(color(theme::MUTED))
            .child(format!("\u{2026} {n} more lines"))
    };
    if !call.output.is_empty() {
        let text = call.output.join("\n");
        let lines: Vec<&str> = text.lines().collect();
        let shown = lines.len().min(theme::TOOL_OUTPUT_LINES);
        frame = frame.child(
            block(eid("tool-output", ix))
                .children(
                    lines[..shown]
                        .iter()
                        .map(|l| code_line((*l).to_owned(), theme::MUTED, None)),
                )
                .when(lines.len() > shown, |b| b.child(more(lines.len() - shown)))
                .test_support(),
        );
    }
    for (n, diff) in call.diffs.iter().enumerate() {
        let file =
            coris_git::diff_texts(&diff.path, diff.old_text.as_deref(), Some(&diff.new_text));
        let lines: Vec<(LineKind, String)> = file
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter().map(|l| (l.kind, l.text.clone())))
            .collect();
        let shown = lines.len().min(theme::TOOL_OUTPUT_LINES);
        frame = frame.child(
            block(ElementId::Name(format!("tool-diff-{ix}-{n}").into()))
                .children(lines[..shown].iter().map(|(kind, text)| match kind {
                    LineKind::Added => code_line(
                        format!("+{text}"),
                        theme::SUCCESS,
                        Some(theme::TIMELINE_ADDED),
                    ),
                    LineKind::Removed => code_line(
                        format!("-{text}"),
                        theme::DANGER,
                        Some(theme::TIMELINE_REMOVED),
                    ),
                    LineKind::Context => code_line(format!(" {text}"), theme::MUTED, None),
                }))
                .when(lines.len() > shown, |b| b.child(more(lines.len() - shown)))
                .test_support(),
        );
    }
    frame.into_any_element()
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
                        // Answered from the settings: say why (`015` R11).
                        request.reason.as_deref().unwrap_or(outcome(&request.state))
                    ))
                    .test_support(),
            )
            .test_support()
            .into_any_element();
    }
    let mut buttons = div().flex().flex_wrap().gap(size(theme::SPACE_8));
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    // One about the plan mode has the buttons and keys of a plan (`069`).
    let about_plan = request.kind == PermissionKind::Plan;
    let options = request.options.iter().filter(|_| !about_plan);
    for (n, option) in options.enumerate() {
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
            .text_size(theme::text(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .size(theme::room(theme::NUMBER_HINT_SIZE, theme::TEXT_XS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_CHIP))
                    .bg(color(theme::SUNKEN))
                    .text_color(color(theme::MUTED))
                    .text_size(theme::text(theme::TEXT_XS))
                    .child(format!("{}", n + 1)),
            )
            .child(option.label.clone())
            .on_click(act(shell, move |this, _, cx| {
                this.agents.read(cx).decide(&sid, request_id, &option_id);
            }));
        buttons = buttons.child(
            if primary {
                button
                    .bg(color(theme::fill(theme::AGENT)))
                    .border_color(color(theme::fill(theme::AGENT)))
                    .text_color(color(theme::ON_FILL))
            } else {
                button
                    .bg(color(theme::ELEVATED))
                    .border_color(color(theme::BORDER_STRONG))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
            }
            .test_support(),
        );
    }
    if about_plan {
        let refuse = request.options.iter().find(|o| !o.kind.allows());
        let refuse = refuse.map(|o| o.label.clone());
        buttons = buttons.child(crate::plan_card::answer_buttons(
            ix,
            request,
            refuse,
            item.plan_menu,
            shell,
            sid,
        ));
    }
    // As the design words it: who asks, for what, then the command or the
    // file (relative to the session's folder); an edit's diff is in the
    // tool card above.
    let file = request.diffs.first().map(|d| item.shown(&d.path));
    let title = match request.kind {
        PermissionKind::Command => format!("{} wants to run a command", item.agent),
        PermissionKind::Edit if file.is_some() => format!("{} wants to edit a file", item.agent),
        PermissionKind::Read => format!("{} wants to read a file", item.agent),
        PermissionKind::Fetch => format!("{} wants to use the network", item.agent),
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
                        .text_size(theme::code(theme::TEXT_BASE))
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
        Notice::Folders(text) => line(text.clone()).into_any_element(),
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
            let (retry, term, back) = (sid.clone(), sid.clone(), sid.clone());
            let own = sid.clone();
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
                        .when(item.above_pin, |actions| {
                            actions.child(
                                link(eid("notice-pinned", ix), "Use pinned version")
                                    .on_click(act(shell, move |this, window, cx| {
                                        this.use_pinned_adapter(&back, window, cx)
                                    }))
                                    .test_support(),
                            )
                        })
                        .when(item.installed_claude, |actions| {
                            actions.child(
                                link(
                                    eid("notice-own-claude", ix),
                                    "Use the adapter\u{2019}s Claude Code",
                                )
                                .on_click(act(shell, move |this, window, cx| {
                                    this.use_adapters_claude(&own, window, cx)
                                }))
                                .test_support(),
                            )
                        })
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
        Notice::LoginNeeded { done: true, .. } => boxed(theme::BORDER_STRONG)
            .child("Logged in")
            .test_support()
            .into_any_element(),
        Notice::LoginNeeded {
            message, methods, ..
        } => {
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
                        let session = this.agents.read(cx).session(&sid);
                        if let Some(agent) = session.map(|s| s.info.agent_id.clone()) {
                            this.log_in_with(&agent, &method, window, cx);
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
    item: &Item,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let out = div().id(eid("entry", ix));
    let Some(changes) = &item.changes else {
        return out.into_any_element();
    };
    let files = changes.files.len();
    let count = format!("{files} file{} changed", if files == 1 { "" } else { "s" });
    let sid = sid.clone();
    let bar = div()
        .id("changes-bar")
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_14))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::ELEVATED))
        .text_size(theme::text(theme::TEXT_BASE))
        .child(
            div()
                .id("changes-count")
                .aria_label(count.clone())
                .child(count)
                .test_support(),
        )
        .child(
            div()
                .text_color(color(theme::SUCCESS))
                .child(format!("+{}", changes.added)),
        )
        .child(
            div()
                .text_color(color(theme::DANGER))
                .child(format!("\u{2212}{}", changes.removed)),
        )
        .child(div().flex_1())
        .child(
            link("show-changes".into(), "Show changes")
                .on_click(act(shell, |this, _, cx| {
                    this.select_right(crate::RightTab::Changes, cx)
                }))
                .test_support(),
        )
        .child(div().text_color(color(theme::MUTED)).child("\u{b7}"))
        .child(
            link("review-diff".into(), "Review diff")
                .on_click(act(shell, move |this, window, cx| {
                    this.open_review(&sid, window, cx)
                }))
                .test_support(),
        );
    out.child(bar.test_support())
        .test_support()
        .into_any_element()
}

impl Shell {
    /// Expands or collapses a thought, a tool call or a review.
    /// Opens or closes the tool call group starting at `first`; its rows
    /// are measured again.
    pub(crate) fn toggle_group(&mut self, id: &SessionId, first: usize, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                if !s.groups.remove(&first) {
                    s.groups.insert(first);
                }
                let end = s.conversation.entries()[first..]
                    .iter()
                    .position(|e| !matches!(e, Entry::Tool(_)))
                    .map_or(s.conversation.entries().len(), |n| first + n);
                s.list.splice(first..end, end - first);
            }
            cx.notify();
        });
    }

    /// Folds or opens the steps of the finished turn starting at `first`.
    pub(crate) fn toggle_fold(&mut self, id: &SessionId, first: usize, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                if !s.folded.remove(&first) {
                    s.folded.insert(first);
                }
                let entries = s.conversation.entries();
                let end = turn_tools(entries, first).map_or(first + 1, |(_, end)| end);
                s.list.splice(first..end, end - first);
            }
            cx.notify();
        });
    }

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
    /// the first reject; without a request Esc does nothing (US5.1).
    /// Up in an empty composer puts back the latest message sent; Up again
    /// goes further back and Down comes forward, to an empty composer. Once
    /// the text is edited the arrows move the caret again, and in a text of
    /// several lines they walk its lines first.
    fn recall_sent(
        &mut self,
        id: &SessionId,
        composer: &Entity<TextareaState>,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (value, caret) = {
            let c = composer.read(cx);
            (c.value().to_string(), c.cursor_position().line)
        };
        // In a text of several lines the arrows first walk its lines.
        let last = value.matches('\n').count() as u32;
        if (older && caret > 0) || (!older && caret < last) {
            return false;
        }
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return false;
        };
        if session.menu.is_some() || session.mention.is_some() {
            return false;
        }
        let browsing = session
            .recalled
            .filter(|n| session.conversation.sent_text(*n) == Some(value.as_str()));
        let next = match (browsing, older) {
            (None, true) if value.is_empty() => Some(0),
            (Some(n), true) => Some(n + 1),
            (Some(n), false) => n.checked_sub(1),
            _ => return false,
        };
        let text = match next {
            Some(n) => match session.conversation.sent_text(n) {
                Some(text) => text.to_string(),
                // Already at the oldest: keep it, swallow the key.
                None => return browsing.is_some(),
            },
            None => String::new(),
        };
        self.agents.update(cx, |a, _| {
            if let Some(s) = a.session_mut(id) {
                s.recalled = next;
            }
        });
        // The caret goes to the end, ready to add to the text.
        let end = end_of(&text);
        composer.update(cx, |c, cx| {
            c.set_value(text, window, cx);
            c.set_cursor_position(end, window, cx);
        });
        true
    }

    pub(crate) fn chat_key(
        &mut self,
        id: &SessionId,
        composer: &Entity<TextareaState>,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pull_has_keys(id, window, cx) {
            // Its own presses are no answers to a request of the agent.
            return key == "escape" && self.close_pull(id, window, cx);
        }
        // An open popup takes Esc.
        if key == "escape" && self.close_composer_menu(id, cx) {
            return true;
        }
        if key == "escape" && self.close_run_menu(id, window, cx) {
            return true;
        }
        if key == "escape" && self.close_check(id, cx) {
            return true;
        }
        // Then a sub-agent's transcript (`049` US4).
        if key == "escape" && self.agents.update(cx, |a, cx| a.close_subagent(id, cx)) {
            return true;
        }
        // Esc in a side chat closes it (`029` US3.1).
        if key == "escape"
            && let Some(main) = self.agents.read(cx).main_of(id)
        {
            self.request_close_side_chat(&main, window, cx);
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
            // Enter and the numbers never answer a plan (`069` FR-006).
            if request.kind == PermissionKind::Plan {
                if key == "escape" {
                    let request = request.id;
                    self.keep_planning(id, request, window, cx);
                    return true;
                }
                return false;
            }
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
        // Esc never stops a turn: Stop does, so a stray Esc loses no work. A
        // shown suggestion stays too (`059` US2.3).
        false
    }

    /// Tab, or a click on its key: the shown suggestion goes into the
    /// composer as one undoable edit, cursor at the end; nothing is sent
    /// (`059` FR-003). The suggestion stays held, so undo shows it again.
    pub(crate) fn use_suggestion(
        &mut self,
        id: &SessionId,
        composer: &Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let empty = composer.read(cx).value().is_empty();
        let Some(text) = self
            .agents
            .read(cx)
            .suggestion(id, empty)
            .map(str::to_owned)
        else {
            return false;
        };
        composer.update(cx, |c, cx| {
            c.insert(text, window, cx);
            window.focus(&gpui_kit::Focusable::focus_handle(c, cx), cx);
        });
        true
    }

    /// "Start new conversation": forget the agent's session and open a new
    /// one in the same row.
    pub(crate) fn start_new_conversation(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.info.agent_session_id = None;
                s.suggestion.spend();
            }
            a.reconnect(id, true, cx)
        });
        if let Err(message) = result {
            crate::toast::show(crate::toast::Toast::error(message), window, cx);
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
            .map(|p| (p.clone(), self.review_text(p, cx)))
            .collect();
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
                Ok(text) => self.write_review(&p, text, window, cx),
                Err(no) => {
                    crate::toast::show(crate::toast::Toast::error(no.to_string()), window, cx)
                }
            }
        }
        self.review_changed(id, cx);
    }

    /// Undo on one change (`030` FR-010): a kept change is undecided again;
    /// a rejected one is put back on disk and in open editors when its
    /// lines are as Reject left them, else Coris says it no longer applies.
    pub(crate) fn undo_review(
        &mut self,
        id: &SessionId,
        at: &coris_agent::ChangeRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.review_text(&at.path, cx);
        let result = self.agents.update(cx, |a, _| {
            a.session_mut(id)
                .map(|s| s.review.undo(at.turn, &at.path, at.hunk, text.as_deref()))
        });
        match result {
            Some(Ok(Some(text))) => self.write_review(&at.path, text, window, cx),
            Some(Err(no)) => {
                crate::toast::show(crate::toast::Toast::error(no.to_string()), window, cx)
            }
            Some(Ok(None)) | None => {}
        }
        self.review_changed(id, cx);
    }

    /// A file's text now: the open buffer's, else the disk's.
    fn review_text(&self, p: &Path, cx: &App) -> Option<String> {
        let editors = self.editors.read(cx);
        match editors.find(p).and_then(|d| editors.text(d, cx)) {
            Some(text) => Some(text),
            None => std::fs::read_to_string(p).ok(),
        }
    }

    /// Writes a review result through the open buffer when there is one;
    /// `None` deletes the file.
    fn write_review(
        &mut self,
        p: &Path,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = text else {
            let _ = std::fs::remove_file(p);
            return;
        };
        let open = self.editors.read(cx).find(p);
        let written = match open {
            Some(doc) => self
                .editors
                .update(cx, |e, cx| e.write_through(doc, text.clone(), window, cx)),
            None => std::fs::write(p, &text).map_err(|e| e.to_string()),
        };
        if let Err(e) = written {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not write {}: {e}", p.display())),
                window,
                cx,
            );
        }
    }

    /// After a decision: the sidebar's tally, the chat's bar, saving.
    fn review_changed(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.info.changes = s.review.tally();
                s.list.remeasure();
            }
            a.mark_dirty(id);
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use coris_agent::{Entry, SendState, TurnRecord};

    use super::{compact_tokens, is_last_reply, status_verb, tool_target, turn_time};

    /// `057` FR-006: the toolbar sits above the selection's first line, at
    /// its left end, whichever way the selection was dragged.
    #[test]
    fn the_selection_toolbar_goes_above_the_first_line() {
        use gpui_kit::{point, px};
        let at = |a: (f32, f32), b: (f32, f32)| {
            super::selection_toolbar_at((point(px(a.0), px(a.1)), point(px(b.0), px(b.1))), 22.)
        };
        // One line, dragged right to left: its left end, 11 + 4 above.
        assert_eq!(at((200., 100.), (40., 103.)), point(px(40.), px(85.)));
        // Two lines, dragged upwards: the upper end.
        assert_eq!(at((30., 144.), (90., 100.)), point(px(90.), px(85.)));
        assert_eq!(at((90., 100.), (30., 144.)), point(px(90.), px(85.)));
    }

    #[test]
    fn the_status_verb_changes_on_every_tool_call() {
        let since = std::time::Instant::now();
        assert_eq!(status_verb(since, 3), status_verb(since, 3));
        for calls in 0..60 {
            assert_ne!(status_verb(since, calls), status_verb(since, calls + 1));
        }
    }

    #[test]
    fn only_the_last_reply_before_the_next_message_keeps_its_time() {
        let agent = |text: &str| Entry::Agent {
            text: text.into(),
            message_id: None,
            at: 0,
        };
        let user = || Entry::User {
            message: "ask".into(),
            state: SendState::Sent,
            at: 0,
            message_id: None,
            fork_cursor: None,
            rewind_cursor: None,
            checkpoint: None,
            steered: false,
            remote: false,
        };
        let end = Entry::TurnEnd {
            at: 1,
            record: TurnRecord::default(),
        };
        let entries = [
            user(),
            agent("looking"),
            agent("done"),
            end,
            user(),
            agent("next"),
        ];
        let pinned: Vec<bool> = (0..entries.len())
            .map(|ix| is_last_reply(&entries, ix))
            .collect();
        assert_eq!(pinned, [false, false, true, false, false, true]);
        // The agent going on by itself (`073`) is no part of the turn before.
        let itself = Entry::SelfStarted {
            reason: None,
            at: 0,
        };
        let entries = [user(), agent("done"), itself, agent("more")];
        assert!(is_last_reply(&entries, 1));
    }

    #[test]
    fn a_turn_end_reads_as_a_time_and_its_tooltip_has_the_date_and_zone() {
        // 2026-12-13 08:42:07 UTC.
        let at = 1_797_151_327_000;
        let utc7 = jiff::tz::TimeZone::fixed(jiff::tz::offset(7));
        let (short, full) = turn_time(at, &utc7);
        assert_eq!(short, "3:42 PM");
        assert_eq!(
            full,
            "Sunday, December 13, 2026 3:42:07 PM +07 (+07:00, UTC+07:00)"
        );
        let (morning, _) = turn_time(at, &jiff::tz::TimeZone::UTC);
        assert_eq!(morning, "8:42 AM");
    }

    #[test]
    fn a_command_of_several_lines_shows_its_first_line() {
        let call = |command: &str| coris_agent::ToolCall {
            id: "t".into(),
            kind: coris_agent::ToolKind::Run,
            title: "Run".into(),
            status: coris_agent::ToolStatus::Running,
            locations: Vec::new(),
            line: None,
            command: Some(command.into()),
            output: Vec::new(),
            diffs: Vec::new(),
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
        };
        let target = |command: &str| tool_target(&call(command), std::path::Path::new("/w"), &[]);
        assert_eq!(target("cargo test"), "cargo test");
        assert_eq!(
            target("\n  cd /w; python3 - <<'EOF'\np='a'\nEOF\n"),
            "cd /w; python3 - <<'EOF'\u{2026}"
        );
    }

    #[test]
    fn tokens_read_as_in_the_design() {
        assert_eq!(compact_tokens(950), "950");
        assert_eq!(compact_tokens(29_400), "29k");
        assert_eq!(compact_tokens(184_000), "184k");
        assert_eq!(compact_tokens(1_000_000), "1M");
        assert_eq!(compact_tokens(1_250_000), "1.3M");
    }
}
