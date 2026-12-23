//! The status bar's language server item and its menu (`019` US1.4–5,
//! US1.10–14, design `2a56330`): per folder its switch and servers, per
//! server its state, logs, restart and stop. A field finds a folder by name,
//! and folders fold.

use std::path::PathBuf;
use std::time::Instant;

use coris_lsp::plan::FolderSwitch;
use coris_lsp::{ServerKey, ServerState};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, ClickEvent, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    anchored, deferred, div, px,
};

use crate::Shell;
use crate::graph_view::list_matches;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{dot, spinning};

const MENU_WIDTH: f32 = 380.;
const SUBMENU_WIDTH: f32 = 210.;
const FOLDER_ROW_HEIGHT: f32 = 28.;
const ROW_HEIGHT: f32 = 26.;
const BUTTON_HEIGHT: f32 = 20.;
const LIGHTNING: f32 = 14.;
const STATUS_DOT: f32 = 7.;
const SERVER_INDENT: f32 = 22.;

/// The open menu, and the server whose submenu is open.
pub(crate) struct LspMenu {
    sub: Option<ServerKey>,
    /// The folder search field.
    query: Entity<InputState>,
    _query_changes: Subscription,
    /// What had the focus before the field took it.
    restore: Option<FocusHandle>,
}

/// What a server row shows.
fn dot_color(state: &ServerState) -> u32 {
    match state {
        ServerState::Running {
            progress: Some(_), ..
        } => theme::WARNING,
        ServerState::Running { .. } => theme::SUCCESS,
        ServerState::Starting { .. } | ServerState::NotInstalled => theme::WARNING,
        ServerState::Failed { .. } => theme::DANGER,
        ServerState::Off | ServerState::Stopped => theme::SUBTLE,
    }
}

fn short_state(state: &ServerState) -> &'static str {
    match state {
        ServerState::Running { .. } => "Running",
        ServerState::Starting { .. } => "Starting\u{2026}",
        ServerState::NotInstalled => "Not installed",
        ServerState::Failed { .. } => "Failed",
        ServerState::Off | ServerState::Stopped => "Stopped",
    }
}

/// A server of a folder that is on, not started yet: the folder's scan
/// starts it (`019` Clarifications), so it is not stopped.
fn idle(on: bool, state: &ServerState) -> bool {
    on && *state == ServerState::Off
}

/// The submenu's state line.
pub(crate) fn long_state(state: &ServerState, now: Instant) -> String {
    match state {
        ServerState::Running { since, .. } => {
            let minutes = now.saturating_duration_since(*since).as_secs() / 60;
            if minutes == 0 {
                "Running \u{b7} less than a minute".into()
            } else {
                format!("Running \u{b7} {minutes} min")
            }
        }
        ServerState::Starting { .. } => "Starting\u{2026}".into(),
        ServerState::NotInstalled => "Not installed".into(),
        ServerState::Failed { reason } => format!("Failed: {reason}"),
        ServerState::Off | ServerState::Stopped => "Stopped".into(),
    }
}

/// The text before the icon while work runs: the first busy server's.
fn busy_text(states: &[(ServerKey, ServerState)]) -> Option<String> {
    states.iter().find_map(|(key, state)| match state {
        ServerState::Running {
            progress: Some(p), ..
        }
        | ServerState::Starting { progress: Some(p) } => Some(format!("{}: {p}", key.server)),
        ServerState::Starting { progress: None } => {
            Some(format!("Starting {}\u{2026}", key.server))
        }
        _ => None,
    })
}

/// A folder row's summary: "N of M running" and " · 1 starting", or why
/// nothing runs.
pub(crate) fn summary(switch: Option<FolderSwitch>, states: &[ServerState]) -> String {
    match switch {
        Some(FolderSwitch::NotTrusted) => "Not trusted".into(),
        _ if states.is_empty() => "No language server".into(),
        Some(FolderSwitch::On) => {
            let running = states.iter().filter(|s| s.is_running()).count();
            let starting = states.iter().filter(|s| s.is_busy()).count();
            let mut text = format!("{running} of {} running", states.len());
            if starting > 0 {
                text.push_str(&format!(" \u{b7} {starting} starting"));
            }
            text
        }
        _ => "Stopped".into(),
    }
}

impl Shell {
    pub(crate) fn toggle_lsp_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lsp_menu.is_some() {
            self.close_lsp_menu(window, cx);
            return;
        }
        let restore = window.focused(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search folders"));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(menu) = &mut this.lsp_menu {
                    menu.sub = None;
                }
                cx.notify();
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        self.lsp_menu = Some(LspMenu {
            sub: None,
            query,
            _query_changes: changes,
            restore,
        });
        self.lsp_scan_languages(cx);
        self.lsp_check_folder_packages(cx);
        cx.notify();
    }

    /// Closes the menu; the focus its field held goes back to where it was.
    pub(crate) fn close_lsp_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.lsp_menu.take() else {
            return;
        };
        if menu.query.focus_handle(cx).is_focused(window)
            && let Some(restore) = menu.restore
        {
            window.focus(&restore, cx);
        }
        cx.notify();
    }

    /// Folds or unfolds `folders` in the menu.
    fn lsp_fold(&mut self, folders: &[PathBuf], fold: bool, cx: &mut Context<Self>) {
        for root in folders {
            if fold {
                self.lsp_collapsed.insert(root.clone());
            } else {
                self.lsp_collapsed.remove(root);
            }
        }
        if let Some(menu) = &mut self.lsp_menu {
            menu.sub = None;
        }
        cx.notify();
    }

    fn toggle_lsp_submenu(&mut self, key: ServerKey, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.lsp_menu {
            menu.sub = if menu.sub.as_ref() == Some(&key) {
                None
            } else {
                Some(key)
            };
            cx.notify();
        }
    }

    /// Restart Server: starts it, turning its folder on first when off.
    fn lsp_restart_server(&mut self, key: ServerKey, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lsp_menu(window, cx);
        self.lsp_offer_missing(&key.project_root, Some(&key.server), window, cx);
        if self.lsp_folder_on(&key.project_root, cx) {
            self.lsp.update(cx, |lsp, cx| {
                lsp.registry.restart(&key);
                cx.notify();
            });
        } else {
            self.set_lsp_enabled(key.project_root, true, window, cx);
        }
    }

    /// Stop Server for this run, or Start Server (the folder turned on
    /// first when off, US1.13).
    fn lsp_stop_or_start(&mut self, key: ServerKey, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lsp_menu(window, cx);
        let state = self.lsp.read(cx).registry.state(&key);
        let live = state.is_running() || state.is_busy();
        if !live {
            self.lsp_offer_missing(&key.project_root, Some(&key.server), window, cx);
        }
        if !live && !self.lsp_folder_on(&key.project_root, cx) {
            self.set_lsp_enabled(key.project_root, true, window, cx);
            return;
        }
        self.lsp.update(cx, |lsp, cx| {
            if live {
                lsp.registry.stop(&key);
            } else {
                lsp.registry.start(&key);
            }
            cx.notify();
        });
    }

    pub(crate) fn lsp_restart_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lsp_menu(window, cx);
        let roots = self.available_roots();
        self.lsp.update(cx, |lsp, cx| {
            for root in roots {
                lsp.registry.restart_folder(&root);
            }
            cx.notify();
        });
    }

    fn lsp_stop_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lsp_menu(window, cx);
        for root in self.available_roots() {
            if self.lsp_folder_on(&root, cx) {
                self.set_lsp_enabled(root, false, window, cx);
            }
        }
        cx.notify();
    }

    fn available_roots(&self) -> Vec<PathBuf> {
        self.workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| p.root.clone())
            .collect()
    }
}

/// The status bar item: a spinner and what runs, the lightning icon and the
/// number of running servers (US1.4–5, US1.7).
pub(crate) fn item(shell: &Shell, window: &Window, cx: &mut Context<Shell>) -> AnyElement {
    let lsp = shell.lsp.read(cx);
    let states = lsp.registry.states();
    let running = states.iter().filter(|(_, s)| s.is_running()).count();
    let busy = busy_text(&states);
    let failed = states
        .iter()
        .any(|(_, s)| matches!(s, ServerState::Failed { .. }));
    let tint = if failed {
        theme::DANGER
    } else if busy.is_some() {
        theme::WARNING
    } else if running > 0 {
        theme::SUCCESS
    } else {
        theme::SUBTLE
    };
    let open = shell.lsp_menu.is_some();
    let tip = format!(
        "{running} language servers running in {}",
        shell.workspace.name()
    );
    let mut wrap = div().relative().flex().child(
        div()
            .id("status-lsp")
            .h(size(theme::STATUS_BAR_HEIGHT))
            .px(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .cursor_pointer()
            .when(open, |b| b.bg(color(theme::ELEVATED)))
            .aria_label(format!("Language servers: {tip}"))
            .children(busy.map(|text| {
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .child(spinning(
                        codicon(Codicon::Loading, theme::TEXT_SM, theme::WARNING),
                        "status-lsp-spinner",
                    ))
                    .child(
                        div()
                            .id("status-lsp-busy")
                            .text_color(color(theme::MUTED))
                            .aria_label(text.clone())
                            .child(text)
                            .test_support(),
                    )
            }))
            .child(codicon(Codicon::SymbolEvent, LIGHTNING, tint))
            .child(
                div()
                    .id("status-lsp-count")
                    .aria_label(running.to_string())
                    .child(running.to_string())
                    .test_support(),
            )
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_lsp_menu(window, cx)),
            )
            .test_support(),
    );
    if open {
        wrap = wrap.child(
            div()
                .absolute()
                .right_0()
                .top(size(-theme::SPACE_4))
                .child(deferred(
                    anchored()
                        .anchor(Anchor::BottomRight)
                        .child(menu(shell, window, cx)),
                )),
        );
    }
    wrap.into_any_element()
}

/// A click beside the open menu closes it.
pub(crate) fn backdrop(cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("lsp-menu-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| this.close_lsp_menu(window, cx)),
        )
        .test_support()
        .into_any_element()
}

fn separator() -> Div {
    div()
        .h(px(1.))
        .my(size(theme::SPACE_5))
        .bg(color(theme::BORDER_STRONG))
}

/// A menu item: 26 high, inset 5, rounded.
fn menu_item(id: String, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(size(ROW_HEIGHT))
        .mx(size(theme::SPACE_5))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_FILTER))
        .cursor_pointer()
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .hover(|s| s.bg(color(theme::SELECTED)))
        .child(label)
}

fn frame(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .w(size(width))
        .flex()
        .flex_col()
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .shadow_lg()
        .occlude()
        .text_size(size(theme::TEXT_BASE))
        .whitespace_nowrap()
}

/// Collapse All while any of `folders` is open, else Expand All.
fn fold_all_button(shell: &Shell, folders: Vec<PathBuf>, cx: &mut Context<Shell>) -> AnyElement {
    let any_open = folders.iter().any(|f| !shell.lsp_collapsed.contains(f));
    let (id, label, glyph) = if any_open {
        ("lsp-collapse", "Collapse All", Codicon::CollapseAll)
    } else {
        ("lsp-expand", "Expand All", Codicon::ExpandAll)
    };
    div()
        .id(id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::SELECTED)))
        .aria_label(label)
        .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.lsp_fold(&folders, any_open, cx)),
        )
        .test_support()
        .into_any_element()
}

/// The folder search field.
fn search_box(query: &Entity<InputState>) -> AnyElement {
    div()
        .id("lsp-search-box")
        .flex_shrink_0()
        .mx(size(theme::SPACE_8))
        .my(size(theme::SPACE_4))
        .h(size(theme::GRAPH_FILTER_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_7))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(theme::PRIMARY))
        .rounded(size(theme::RADIUS_FILTER))
        .child(codicon(Codicon::Search, 13., theme::MUTED))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(query)
                    .id("lsp-search")
                    .appearance(false)
                    .px_0()
                    .h(size(theme::GRAPH_FILTER_HEIGHT - 4.))
                    .text_size(size(theme::TEXT_TAB)),
            ),
        )
        .test_support()
        .into_any_element()
}

/// The menu: its title, the search field, the folders (scrolled when they do not fit
/// between the title bar and the status bar) and the actions under them.
fn menu(shell: &Shell, window: &Window, cx: &mut Context<Shell>) -> AnyElement {
    let Some(open_menu) = &shell.lsp_menu else {
        return div().into_any_element();
    };
    let sub = open_menu.sub.clone();
    let query = open_menu.query.clone();
    let text = query.read(cx).value().to_string();
    let now = Instant::now();
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(size(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(format!(
            "LANGUAGE SERVERS \u{b7} {}",
            shell.workspace.name()
        ));
    // The rows keep their height; the folders' box scrolls them.
    let mut list = div().flex_shrink_0().flex().flex_col();
    let folders: Vec<_> = {
        let lsp = shell.lsp.read(cx);
        shell
            .workspace
            .projects
            .iter()
            .filter(|p| p.available && list_matches(&p.name, "", &text))
            .map(|p| {
                (
                    p.name.clone(),
                    p.root.clone(),
                    lsp.plan(&p.root).map(|plan| plan.state),
                    lsp.language(&p.root),
                    lsp.shown_servers(&p.root),
                    shell.lsp_install_rows(&p.root, cx),
                )
            })
            .collect()
    };
    // The folders with rows to fold.
    let foldable: Vec<PathBuf> = folders
        .iter()
        .filter(|(_, _, _, _, servers, installs)| !servers.is_empty() || !installs.is_empty())
        .map(|(_, root, ..)| root.clone())
        .collect();
    if folders.is_empty() && !text.trim().is_empty() {
        list = list.child(
            div()
                .id("lsp-search-none")
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child("No matches")
                .test_support(),
        );
    }
    for (name, root, switch, language, servers, install_rows) in folders {
        let can_fold = foldable.contains(&root);
        let folded = shell.lsp_collapsed.contains(&root);
        let fold_root = root.clone();
        let states: Vec<ServerState> = servers.iter().map(|(_, s)| s.clone()).collect();
        let summary = summary(switch, &states);
        let on = switch == Some(FolderSwitch::On);
        let action = if on { "Stop" } else { "Start" };
        let tip = format!("{action} the language servers of {name}");
        let folder_root = root.clone();
        list = list.child(
            div()
                .id(format!("lsp-folder-{name}"))
                .h(size(FOLDER_ROW_HEIGHT))
                .mt(size(theme::SPACE_4))
                .pl(size(theme::SPACE_8))
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .when(can_fold, |row| {
                    row.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.lsp_fold(std::slice::from_ref(&fold_root), !folded, cx)
                        },
                    ))
                })
                .child(
                    div()
                        .w(size(theme::TEXT_SM))
                        .flex_shrink_0()
                        .children(can_fold.then(|| {
                            let chevron = if folded {
                                Codicon::ChevronRight
                            } else {
                                Codicon::ChevronDown
                            };
                            codicon(chevron, theme::TEXT_SM, theme::MUTED)
                        })),
                )
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .children(language.map(|language| {
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(language)
                }))
                .child(div().flex_1())
                .child(
                    div()
                        .id(format!("lsp-folder-summary-{name}"))
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .aria_label(summary.clone())
                        .child(summary)
                        .test_support(),
                )
                .child(
                    div()
                        .id(format!("lsp-folder-toggle-{name}"))
                        .h(size(BUTTON_HEIGHT))
                        .px(size(theme::SPACE_8))
                        .flex()
                        .items_center()
                        .rounded(size(theme::RADIUS_CHIP))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .cursor_pointer()
                        .hover(|s| s.bg(color(theme::SELECTED)))
                        .aria_label(tip.clone())
                        .child(action)
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            // Not a click on the row, which folds it.
                            cx.stop_propagation();
                            this.close_lsp_menu(window, cx);
                            if !on {
                                this.lsp_offer_missing(&folder_root, None, window, cx);
                            }
                            this.set_lsp_enabled(folder_root.clone(), !on, window, cx);
                        }))
                        .test_support(),
                )
                .test_support(),
        );
        if folded {
            continue;
        }
        for (def, state) in servers {
            let key = ServerKey {
                project_root: root.clone(),
                server: def.name.clone(),
            };
            let open = sub.as_ref() == Some(&key);
            let live = !matches!(state, ServerState::Off | ServerState::Stopped);
            let row_key = key.clone();
            let waiting = idle(on, &state);
            let row_text = if waiting { "Idle" } else { short_state(&state) };
            let state_line = if waiting {
                "Idle \u{b7} starts once the folder is read".to_owned()
            } else {
                long_state(&state, now)
            };
            let mut row = div().relative().child(
                div()
                    .id(format!("lsp-server-{name}-{}", def.name))
                    .h(size(ROW_HEIGHT))
                    .mx(size(theme::SPACE_5))
                    .pl(size(SERVER_INDENT))
                    .pr(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_FILTER))
                    .cursor_pointer()
                    .when(open, |r| r.bg(color(theme::SELECTED)))
                    .hover(|r| r.bg(color(theme::SELECTED)))
                    .child(dot(dot_color(&state), STATUS_DOT))
                    .child(
                        div()
                            .text_color(color(if live {
                                theme::FOREGROUND_BRIGHT
                            } else {
                                theme::MUTED
                            }))
                            .child(def.name.clone()),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id(format!("lsp-server-state-{name}-{}", def.name))
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .aria_label(row_text)
                            .child(row_text)
                            .test_support(),
                    )
                    .child(codicon(Codicon::ChevronRight, theme::TEXT_SM, theme::MUTED))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_lsp_submenu(row_key.clone(), cx)
                    }))
                    .test_support(),
            );
            if open {
                row = row.child(
                    div()
                        .absolute()
                        .left(size(-theme::SPACE_4))
                        .top(size(-theme::SPACE_6))
                        .child(deferred(
                            anchored()
                                .anchor(Anchor::TopRight)
                                .child(submenu(key, &state, state_line, cx)),
                        )),
                );
            }
            list = list.child(row);
        }
        for row in install_rows {
            list = list.child(install_row(&name, &root, row, cx));
        }
    }
    let actions = div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(separator())
        .child(
            menu_item("lsp-restart-all".into(), "Restart All Servers")
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.lsp_restart_all(window, cx)
                    }),
                )
                .test_support(),
        )
        .child(
            menu_item("lsp-stop-all".into(), "Stop All Servers")
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.lsp_stop_all(window, cx)),
                )
                .test_support(),
        )
        .child(separator())
        .child(
            menu_item("lsp-settings".into(), "Language Server Settings\u{2026}")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.close_lsp_menu(window, cx);
                    this.open_lsp_settings(cx);
                }))
                .test_support(),
        );
    let room = window.viewport_size().height
        - size(theme::TITLE_BAR_HEIGHT + theme::STATUS_BAR_HEIGHT + 2. * theme::SPACE_8);
    frame("lsp-menu", MENU_WIDTH)
        .max_h(room)
        .py(size(theme::SPACE_6))
        .child(
            div()
                .flex_shrink_0()
                .h(size(theme::ICON_BUTTON_SIZE_SMALL))
                .pl(size(theme::SPACE_12))
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .child(title)
                .children((!foldable.is_empty()).then(|| fold_all_button(shell, foldable, cx))),
        )
        .child(search_box(&query))
        .child(
            div()
                .id("lsp-menu-folders")
                .min_h_0()
                .flex_shrink(1.)
                .overflow_y_scroll()
                .child(list)
                .test_support(),
        )
        .child(actions)
        .test_support()
        .into_any_element()
}

/// A known language of the folder that is not on the machine, and what
/// can be done about it (`053` FR-011).
fn install_row(
    name: &str,
    root: &std::path::Path,
    row: crate::lsp_offer::InstallRow,
    cx: &mut Context<Shell>,
) -> AnyElement {
    use crate::lsp_offer::RowAction;
    let id = format!("lsp-install-{name}-{}", row.package.name());
    let label = match row.action {
        Some(RowAction::Install) => Some("Install"),
        Some(RowAction::Settings) => Some("Settings"),
        None => None,
    };
    let root = root.to_path_buf();
    div()
        .id(id.clone())
        .h(size(ROW_HEIGHT))
        .mx(size(theme::SPACE_5))
        .pl(size(SERVER_INDENT))
        .pr(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(dot(theme::SUBTLE, STATUS_DOT))
        .child(
            div()
                .id(format!("{id}-text"))
                .flex_1()
                .truncate()
                .text_color(color(theme::MUTED))
                .aria_label(row.text.clone())
                .child(row.text.clone())
                .test_support(),
        )
        .children(label.map(|label| {
            div()
                .id(format!("{id}-action"))
                .h(size(BUTTON_HEIGHT))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .rounded(size(theme::RADIUS_CHIP))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .cursor_pointer()
                .hover(|s| s.bg(color(theme::SELECTED)))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_lsp_menu(window, cx);
                    match row.action {
                        Some(RowAction::Install) => {
                            this.lsp_reoffer(&row, root.clone(), window, cx)
                        }
                        _ => this.open_lsp_settings(cx),
                    }
                }))
                .test_support()
        }))
        .test_support()
        .into_any_element()
}

fn submenu(
    key: ServerKey,
    state: &ServerState,
    state_line: String,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let live = state.is_running() || state.is_busy();
    let (logs, restart, stop) = (key.clone(), key.clone(), key);
    frame("lsp-submenu", SUBMENU_WIDTH)
        .py(size(theme::SPACE_5))
        .child(
            div()
                .id("lsp-submenu-state")
                .h(size(ROW_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(dot(dot_color(state), STATUS_DOT))
                .aria_label(state_line.clone())
                .child(div().truncate().child(state_line))
                .test_support(),
        )
        .child(separator().my(size(theme::SPACE_4)))
        .child(
            menu_item("lsp-view-logs".into(), "View Logs")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.close_lsp_menu(window, cx);
                    this.open_lsp_log(logs.clone(), window, cx);
                }))
                .test_support(),
        )
        .child(
            menu_item("lsp-restart".into(), "Restart Server")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.lsp_restart_server(restart.clone(), window, cx)
                }))
                .test_support(),
        )
        .child(
            menu_item(
                "lsp-stop".into(),
                if live { "Stop Server" } else { "Start Server" },
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.lsp_stop_or_start(stop.clone(), window, cx)
            }))
            .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;
    use serde_json::{Value, json};

    use super::*;
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present};
    use crate::lsp::tests::{
        PROJ, act, open_lsp, received, settings_on, user_text, wait, written_switch,
    };

    fn settings_off() -> Value {
        let mut settings = settings_on();
        settings["lsp"]["folders"][PROJ]["enabled"] = json!(false);
        settings
    }

    /// Nothing is ever written inside the folder (Clarifications 2026-12-18).
    fn folder_untouched(o: &Opened) {
        assert!(!o.proj().join(".coris").join("settings.json").exists());
    }

    fn open_a(cx: &mut TestAppContext, o: &Opened) {
        let path = o.proj().join("a.txt");
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
    }

    fn state(cx: &mut TestAppContext, o: &Opened) -> ServerState {
        let key = ServerKey {
            project_root: o.proj(),
            server: "fake".into(),
        };
        cx.update(|cx| o.shell.read(cx).lsp.read(cx).registry.state(&key))
    }

    fn wait_state(cx: &mut TestAppContext, o: &Opened, what: &str, f: fn(&ServerState) -> bool) {
        let shell = o.shell.clone();
        let key = ServerKey {
            project_root: o.proj(),
            server: "fake".into(),
        };
        wait(cx, what, move |cx| {
            cx.update(|cx| f(&shell.read(cx).lsp.read(cx).registry.state(&key)))
        });
    }

    fn open_menu(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "status-lsp");
        assert!(present(cx, o.window, "lsp-menu"));
    }

    #[gpui_kit::test]
    fn off_folders_run_nothing_and_start_turns_one_on(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, settings_off(), true, &script);
        open_a(cx, &o);
        assert_eq!(label(cx, o.window, "status-lsp-count"), "0");
        assert!(script.recorder.messages().is_empty(), "off: nothing runs");

        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert!(!present(cx, o.window, "lsp-menu"), "the menu closes");
        assert_eq!(written_switch(&o), Some(true));
        folder_untouched(&o);
        wait_state(cx, &o, "running", ServerState::is_running);
        assert_eq!(label(cx, o.window, "status-lsp-count"), "1");

        open_menu(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert_eq!(written_switch(&o), Some(false));
        folder_untouched(&o);
        assert_eq!(state(cx, &o), ServerState::Off);
        received(cx, &script, "exit", 1);
    }

    /// US1 s1a: a repository's own settings cannot turn its servers on.
    #[gpui_kit::test]
    fn a_folders_own_file_cannot_turn_it_on(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, settings_off(), true, &script);
        let dir = o.proj().join(".coris");
        let key = coris_settings::folder_key(&o.proj());
        let own = json!({ "lsp": { "enabled": true, "folders": { key: { "enabled": true } } } });
        crate::files::tests::write(&dir, "settings.json", &own.to_string());
        act(cx, &o, move |s, _, cx| {
            s.reload_settings_in(&coris_project::FsEvent::DirChanged(dir), cx)
        });
        open_a(cx, &o);
        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        assert!(script.recorder.messages().is_empty(), "nothing runs");
    }

    #[gpui_kit::test]
    fn an_untrusted_folder_asks_first_and_trusting_it_starts(cx: &mut TestAppContext) {
        let script = Script::default();
        // On in the user settings: not trusted still runs nothing.
        let o = open_lsp(cx, settings_on(), false, &script);
        let before = user_text(&o);
        open_a(cx, &o);
        assert!(script.recorder.messages().is_empty());
        open_menu(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "Not trusted"
        );

        click(cx, o.window, "lsp-folder-toggle-proj");
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(user_text(&o), before, "Cancel writes nothing");
        assert!(script.recorder.messages().is_empty());

        open_menu(cx, &o);
        click(cx, o.window, "lsp-folder-toggle-proj");
        click(cx, o.window, "dialog-confirm");
        let root = o.proj();
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&root).unwrap()));
        assert_eq!(user_text(&o), before, "already on: nothing to write");
        folder_untouched(&o);
        wait_state(cx, &o, "running", ServerState::is_running);

        // Losing trust stops it.
        act(cx, &o, |s, w, cx| s.set_folder_trust(root, false, w, cx));
        assert_eq!(state(cx, &o), ServerState::Off);
        received(cx, &script, "exit", 1);
    }

    #[gpui_kit::test]
    fn server_rows_stop_start_and_show_failures(cx: &mut TestAppContext) {
        let script = Script {
            crash_on: Some("textDocument/didSave".into()),
            stderr: vec!["boom".into()],
            ..Default::default()
        };
        let o = open_lsp(cx, settings_on(), true, &script);
        let before = user_text(&o);
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);

        open_menu(cx, &o);
        click(cx, o.window, "lsp-server-proj-fake");
        assert!(label(cx, o.window, "lsp-submenu-state").starts_with("Running"));
        click(cx, o.window, "lsp-stop");
        assert_eq!(state(cx, &o), ServerState::Stopped);
        assert_eq!(user_text(&o), before, "stopping a server writes nothing");
        folder_untouched(&o);
        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-server-state-proj-fake"), "Stopped");
        click(cx, o.window, "lsp-server-proj-fake");
        click(cx, o.window, "lsp-stop");
        wait_state(cx, &o, "running again", ServerState::is_running);

        // Two crashes: restarted once, then failed with the reason.
        for n in 1..=2 {
            act(cx, &o, |s, _, cx| s.save_active(cx));
            if n == 1 {
                received(cx, &script, "initialize", 3);
                wait_state(cx, &o, "restarted", ServerState::is_running);
            }
        }
        wait_state(cx, &o, "failed", |s| {
            matches!(s, ServerState::Failed { .. })
        });
        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-server-state-proj-fake"), "Failed");
        click(cx, o.window, "lsp-server-proj-fake");
        assert!(label(cx, o.window, "lsp-submenu-state").contains("boom"));
        click(cx, o.window, "lsp-restart");
        wait_state(cx, &o, "restarted from the menu", ServerState::is_running);
    }

    #[gpui_kit::test]
    fn a_menu_taller_than_the_window_scrolls_its_folders(cx: &mut TestAppContext) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        let mut workspace = coris_workspace::Workspace::single(o.proj());
        for i in 0..40 {
            let folder = o.dir.path().join(format!("folder-{i:02}"));
            std::fs::create_dir_all(&folder).unwrap();
            workspace.add_folder(folder).unwrap();
        }
        act(cx, &o, |s, w, cx| s.open_workspace(workspace, w, cx));
        open_menu(cx, &o);
        let bounds = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            crate::git_panel::tests::with(cx, o.window, move |w, _| w.find(id).bounds())
        };
        let window = crate::git_panel::tests::with(cx, o.window, |w, _| w.viewport_size());
        let menu = bounds(cx, "lsp-menu");
        assert!(menu.top() >= gpui_kit::px(0.) && menu.bottom() <= window.height);
        // The actions stay in the menu; the last folder is below the fold.
        assert!(bounds(cx, "lsp-settings").bottom() <= menu.bottom());
        let folders = bounds(cx, "lsp-menu-folders");
        assert!(bounds(cx, "lsp-folder-folder-39").top() > folders.bottom());
        let delta =
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-5000.)));
        crate::git_panel::tests::with(cx, o.window, |w, cx| {
            w.scroll("lsp-menu-folders", delta, cx)
        });
        assert!(bounds(cx, "lsp-folder-folder-39").bottom() <= folders.bottom());
        assert!(present(cx, o.window, "lsp-menu"), "scrolling keeps it open");
    }

    #[gpui_kit::test]
    fn the_menu_searches_and_folds_its_folders(cx: &mut TestAppContext) {
        use crate::git_panel::tests::with;
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        let mut workspace = coris_workspace::Workspace::single(o.proj());
        let web = o.dir.path().join("web");
        std::fs::create_dir_all(&web).unwrap();
        workspace.add_folder(web).unwrap();
        act(cx, &o, |s, w, cx| s.open_workspace(workspace, w, cx));
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        let before = with(cx, o.window, |w, cx| w.focused(cx));

        // Opening focuses the field; typing keeps the folders that match.
        open_menu(cx, &o);
        with(cx, o.window, |w, cx| w.input("WE", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "lsp-folder-web"));
        assert!(!present(cx, o.window, "lsp-folder-proj"));
        with(cx, o.window, |w, cx| w.input("x", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "lsp-search-none"));
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert!(!present(cx, o.window, "lsp-menu"));
        assert_eq!(with(cx, o.window, |w, cx| w.focused(cx)), before);

        // A folder's row folds it, and the menu keeps that when it reopens.
        open_menu(cx, &o);
        assert!(present(cx, o.window, "lsp-folder-proj"), "a new search");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-folder-proj");
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-menu-backdrop");
        open_menu(cx, &o);
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));

        // The title's button does it for every folder.
        click(cx, o.window, "lsp-expand");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-collapse");
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));

        // Stop on a folded row stops the servers and does not unfold it.
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert_eq!(state(cx, &o), ServerState::Off);
        open_menu(cx, &o);
        assert!(present(cx, o.window, "lsp-expand"));
    }

    #[gpui_kit::test]
    fn start_in_the_menu_runs_the_folders_servers_with_no_file_open(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, settings_off(), true, &script);
        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        click(cx, o.window, "lsp-folder-toggle-proj");
        wait_state(cx, &o, "running", ServerState::is_running);
        assert!(script.recorder.with("textDocument/didOpen").is_empty());
        open_menu(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
    }

    #[gpui_kit::test]
    fn a_folder_that_is_on_runs_its_servers_before_any_file_opens(cx: &mut TestAppContext) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        // `proj` has `a.txt`: the fake starts without a file open.
        wait_state(cx, &o, "running", ServerState::is_running);
        open_menu(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
        assert_eq!(label(cx, o.window, "lsp-server-state-proj-fake"), "Running");
        click(cx, o.window, "lsp-server-proj-fake");
        click(cx, o.window, "lsp-stop");
        wait_state(cx, &o, "stopped", |s| *s == ServerState::Stopped);
        // Stopped for this run, it stays stopped when the plan comes again.
        act(cx, &o, |s, _, cx| s.refresh_lsp(cx));
        open_menu(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-server-state-proj-fake"), "Stopped");
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "0 of 1 running"
        );
    }

    #[gpui_kit::test]
    fn escape_and_a_click_outside_close_the_menu(cx: &mut TestAppContext) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        open_menu(cx, &o);
        click(cx, o.window, "lsp-menu-backdrop");
        assert!(!present(cx, o.window, "lsp-menu"));
        open_menu(cx, &o);
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert!(!present(cx, o.window, "lsp-menu"));
    }

    #[gpui_kit::test]
    fn view_logs_opens_the_log_in_a_tab(cx: &mut TestAppContext) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        open_menu(cx, &o);
        click(cx, o.window, "lsp-server-proj-fake");
        click(cx, o.window, "lsp-view-logs");
        let (name, text) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let editors = shell.editors.read(cx);
            let doc = editors.docs().last().unwrap();
            (
                doc.path.file_name().unwrap().to_string_lossy().into_owned(),
                doc.state.read(cx).value().to_string(),
            )
        });
        assert_eq!(name, "fake (proj) log");
        assert!(text.contains("initialize"), "{text}");
    }

    #[gpui_kit::test]
    fn the_palette_turns_folders_on_and_off(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, settings_off(), true, &script);
        let commands = cx.update(|cx| o.shell.read(cx).lsp_commands());
        let titles: Vec<&str> = commands.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Language servers: turn on for proj",
                "Language servers: turn off for proj",
                "Language servers: restart for proj"
            ]
        );
        let on = commands[0].0.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.run_lsp_command(&on, w, cx))
        });
        assert_eq!(written_switch(&o), Some(true));
        folder_untouched(&o);
        let off = commands[1].0.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.run_lsp_command(&off, w, cx))
        });
        assert_eq!(written_switch(&o), Some(false));
        folder_untouched(&o);
    }

    #[test]
    fn summaries_read_as_the_design() {
        let running = ServerState::Running {
            since: Instant::now(),
            progress: None,
        };
        let starting = ServerState::Starting { progress: None };
        let on = Some(FolderSwitch::On);
        assert_eq!(
            summary(on, &[running.clone(), starting]),
            "1 of 2 running \u{b7} 1 starting"
        );
        assert_eq!(summary(Some(FolderSwitch::Off), &[running]), "Stopped");
        assert_eq!(summary(on, &[]), "No language server");
        assert_eq!(summary(Some(FolderSwitch::NotTrusted), &[]), "Not trusted");
        assert_eq!(
            long_state(&ServerState::Failed { reason: "x".into() }, Instant::now()),
            "Failed: x"
        );
    }
}
