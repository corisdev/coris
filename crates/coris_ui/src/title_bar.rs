//! Title bar: the command center (Back, Forward and the box
//! that opens the quick pick), the Update button while an update can be
//! applied (`047`), the panel toggles and Settings. The mark
//! and the session counters left it with design `dae88b2`, the workspace
//! chip once its items were in the menus (`003` FR-009, `035`).

use gpui_kit::component::TitleBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
    relative,
};

use coris_workspace::Workspace;
use coris_workspace::palette::binding_label;

use crate::Shell;
use crate::icons::{Codicon, codicon};
use crate::palette::{BACK_KEY, FORWARD_KEY};
use crate::theme::{self, color, size};
use crate::update_model::UpdateModel;

pub fn render(
    workspace: &Workspace,
    (can_back, can_forward): (bool, bool),
    (sessions_shown, panel_shown, right_shown): (bool, bool, bool),
    menu_bar: Option<AnyElement>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    TitleBar::new()
        .h(size(theme::TITLE_BAR_HEIGHT))
        .bg(color(theme::PANEL))
        .border_color(color(theme::BORDER))
        .pr(size(theme::SPACE_12))
        // Linux and Windows: the menus, at the left (`043`).
        .children(menu_bar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_12))
                .child(
                    div().flex_1().min_w_0().flex().justify_center().child(
                        div()
                            .id("command-center")
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_2))
                            .child(nav_button(
                                "nav-back",
                                Codicon::ArrowLeft,
                                "Go Back",
                                BACK_KEY,
                                can_back,
                                cx,
                                |this, window, cx| this.go_back(window, cx),
                            ))
                            .child(nav_button(
                                "nav-forward",
                                Codicon::ArrowRight,
                                "Go Forward",
                                FORWARD_KEY,
                                can_forward,
                                cx,
                                |this, window, cx| this.go_forward(window, cx),
                            ))
                            .child(command_box(workspace, cx)),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_2))
                        .children(update_button(cx))
                        .child(layout_button(
                            "toggle-sessions-sidebar",
                            if sessions_shown {
                                Codicon::LayoutSidebarLeft
                            } else {
                                Codicon::LayoutSidebarLeftOff
                            },
                            "Toggle Sessions Sidebar",
                            Some(crate::SESSIONS_SIDEBAR_KEY),
                            cx,
                            |this, cx| this.toggle_sessions_sidebar(cx),
                        ))
                        .child(layout_button(
                            "toggle-panel",
                            if panel_shown {
                                Codicon::LayoutPanel
                            } else {
                                Codicon::LayoutPanelOff
                            },
                            "Toggle Problems Panel",
                            None,
                            cx,
                            |this, cx| this.toggle_problems(cx),
                        ))
                        .child(layout_button(
                            "toggle-right-sidebar",
                            if right_shown {
                                Codicon::LayoutSidebarRight
                            } else {
                                Codicon::LayoutSidebarRightOff
                            },
                            "Toggle Right Sidebar",
                            Some(crate::RIGHT_SIDEBAR_KEY),
                            cx,
                            |this, cx| this.toggle_right_sidebar(cx),
                        )),
                )
                .child(
                    div()
                        .id("title-settings")
                        .flex()
                        .cursor_pointer()
                        .aria_label("Settings")
                        .child(codicon(
                            Codicon::SettingsGear,
                            theme::TITLE_BAR_ICON_SIZE,
                            theme::MUTED,
                        ))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_settings(cx)))
                        .test_support(),
                ),
        )
}

/// The title bar of the welcome screen (`009` R3): only "No workspace
/// open", muted. The mark stays out, as on every other screen (`10401d7`).
pub fn welcome(menu_bar: Option<AnyElement>) -> impl IntoElement {
    TitleBar::new()
        .h(size(theme::TITLE_BAR_HEIGHT))
        .bg(color(theme::PANEL))
        .border_color(color(theme::BORDER))
        .pr(size(theme::SPACE_12))
        .children(menu_bar)
        .child(
            div().flex_1().flex().justify_center().child(
                div()
                    .id("command-center")
                    .text_color(color(theme::MUTED))
                    .aria_label(command_center_name(&Workspace::default()))
                    .child(command_center_name(&Workspace::default()))
                    .test_support(),
            ),
        )
}

/// Update (`047`): downloads the offered version, then restarts into it;
/// while the download runs it fills from the left and shows how far it is.
fn update_button(cx: &mut Context<Shell>) -> Option<AnyElement> {
    let model = UpdateModel::global(cx)?;
    let (label, progress) = model.read(cx).button()?;
    let downloading = progress.is_some();
    Some(
        div()
            .id("title-update")
            .relative()
            .overflow_hidden()
            .mr(size(theme::SPACE_6))
            .h(size(theme::NAV_BUTTON_SIZE - 4.))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::PRIMARY))
            .text_size(theme::text(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .aria_label(label.clone())
            .map(|this| match progress {
                Some(done) => this
                    .bg(color(theme::ELEVATED))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(relative(done))
                            .bg(color(theme::PRIMARY))
                            .opacity(0.35),
                    ),
                None => this
                    .bg(color(theme::fill(theme::PRIMARY)))
                    .text_color(color(theme::ON_FILL))
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.9)),
            })
            .when(!downloading, |this| {
                this.on_click(move |_: &ClickEvent, _, cx| {
                    model.update(cx, |model, cx| model.press(cx))
                })
            })
            .child(div().relative().child(label))
            .test_support()
            .into_any_element(),
    )
}

/// A button that hides or shows a panel, drawn filled while it shows, as
/// VS Code's layout controls are; for one dragged closed (`003` US6).
fn layout_button(
    id: &'static str,
    glyph: Codicon,
    label: &'static str,
    key: Option<&'static str>,
    cx: &mut Context<Shell>,
    toggle: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
) -> AnyElement {
    let tip = match key {
        Some(key) => format!("{label} ({})", binding_label(key)),
        None => label.to_string(),
    };
    div()
        .id(id)
        .size(size(theme::NAV_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .aria_label(label)
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::ELEVATED)))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| toggle(this, cx)))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(codicon(glyph, theme::NAV_ICON_SIZE, theme::MUTED))
        .test_support()
        .into_any_element()
}

/// A Go Back or Go Forward button: dimmed, and not acting, when there is no
/// place that way (US4.1).
fn nav_button(
    id: &'static str,
    glyph: Codicon,
    label: &'static str,
    key: &'static str,
    enabled: bool,
    cx: &mut Context<Shell>,
    go: impl Fn(&mut Shell, &mut gpui_kit::Window, &mut Context<Shell>) + 'static,
) -> AnyElement {
    let tip = format!("{label} ({})", binding_label(key));
    div()
        .id(id)
        .size(size(theme::NAV_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .aria_label(label)
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.bg(color(theme::ELEVATED)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| go(this, window, cx)))
        })
        .when(!enabled, |this| this.opacity(theme::NAV_DISABLED_OPACITY))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(codicon(
            glyph,
            theme::NAV_ICON_SIZE,
            if enabled { theme::MUTED } else { theme::SUBTLE },
        ))
        .test_support()
        .into_any_element()
}

/// The 420-wide box with the name of the open folder or workspace; a click
/// opens the quick pick in Files mode.
fn command_box(workspace: &Workspace, cx: &mut Context<Shell>) -> AnyElement {
    let name = command_center_name(workspace);
    div()
        .id("command-center-box")
        .ml(size(theme::SPACE_4))
        .w(size(theme::COMMAND_FIELD_WIDTH))
        .h(size(theme::FIELD_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .justify_center()
        .gap(size(theme::SPACE_7))
        .cursor_pointer()
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
        .aria_label(name.clone())
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_palette(window, cx)))
        .child(codicon(
            Codicon::Search,
            theme::SEARCH_ICON_SIZE,
            theme::MUTED,
        ))
        .child(div().min_w_0().truncate().child(name))
        .test_support()
        .into_any_element()
}

/// What the command center names: "<name> (Workspace)" for a saved
/// workspace file or an Untitled one, the folder's name for one folder, and a line saying so
/// with none (FR-015).
pub(crate) fn command_center_name(workspace: &Workspace) -> String {
    if workspace.projects.is_empty() && !workspace.untitled {
        "No workspace open".into()
    } else if workspace.file.is_some() {
        format!("{} (Workspace)", workspace.name())
    } else {
        workspace.name()
    }
}
