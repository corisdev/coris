//! Rows of the small menus drawn in the window (the Explorer's and the
//! Search tab's "…" menus), styled after `Menus.dc.html`.

use gpui_kit::{
    AnyElement, ClickEvent, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div,
};

use crate::theme::{self, color, size};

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

pub(crate) fn separator() -> AnyElement {
    div()
        .h(size(1.))
        .my(size(theme::MENU_PADDING))
        .bg(color(theme::BORDER_STRONG))
        .into_any_element()
}
