//! The menu of the title bar's workspace chip (`specs/001-app-shell`,
//! Clarifications): open, add, remove and save. The design draws the chip
//! with ▾ but no menu; this one is styled after `Menus.dc.html`.

use coris_workspace::{ProjectId, Workspace};
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div,
};

use crate::Shell;
use crate::theme::{self, color, size};

pub fn render(workspace: &Workspace, names: &[String], cx: &mut Context<Shell>) -> AnyElement {
    let can_remove = workspace.projects.len() > 1;
    let mut menu = div()
        .id("workspace-menu")
        .absolute()
        .top(size(theme::TITLE_BAR_HEIGHT))
        .left(size(theme::WORKSPACE_MENU_LEFT))
        .w(size(theme::MENU_WIDTH))
        .py(size(theme::MENU_PADDING))
        .flex()
        .flex_col()
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .shadow_lg()
        .text_size(size(theme::TEXT_BASE))
        .child(item(
            "menu-open-folder",
            "Open folder…",
            true,
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_menu(cx);
                this.open_folder_dialog(window, cx)
            }),
        ))
        .child(item(
            "menu-open-workspace",
            "Open workspace file…",
            true,
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_menu(cx);
                this.open_workspace_dialog(window, cx)
            }),
        ))
        .child(item(
            "menu-add-folder",
            "Add folder to workspace…",
            true,
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_menu(cx);
                this.pick_folder_to_add(window, cx)
            }),
        ))
        .child(separator())
        .child(
            div()
                .h(size(theme::MENU_ITEM_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("Remove folder"),
        );
    for (project, name) in workspace.projects.iter().zip(names) {
        let id: ProjectId = project.id;
        menu = menu.child(item(
            &format!("menu-remove-{name}"),
            name,
            can_remove,
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.close_menu(cx);
                this.request_remove_folder(id, window, cx)
            }),
        ));
    }
    menu = menu.child(separator()).child(item(
        "menu-save-as",
        "Save workspace as…",
        !workspace.projects.is_empty(),
        cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close_menu(cx);
            this.save_as_dialog(window, cx)
        }),
    ));

    // A click anywhere else closes the menu.
    div()
        .id("workspace-menu-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| this.close_menu(cx)))
        .child(menu)
        .test_support()
        .into_any_element()
}

pub(crate) fn item(
    id: &str,
    label: &str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let row = div()
        .id(ElementId::Name(id.to_owned().into()))
        .h(size(theme::MENU_ITEM_HEIGHT))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .child(label.to_owned());
    if enabled {
        row.cursor_pointer()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .hover(|style| style.bg(color(theme::SELECTED)))
            .on_click(on_click)
            .test_support()
            .into_any_element()
    } else {
        row.text_color(color(theme::SUBTLE))
            .test_support()
            .into_any_element()
    }
}

fn separator() -> AnyElement {
    div()
        .h(size(1.))
        .my(size(theme::MENU_PADDING))
        .bg(color(theme::BORDER_STRONG))
        .into_any_element()
}
