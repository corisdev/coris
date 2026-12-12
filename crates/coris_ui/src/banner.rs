//! The window banner under the title bar: one line for the whole app
//! (`Notifications.dc.html`). At most one is shown.

use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, TestSupportExt as _, div,
};

use crate::theme::{self, color, size};

/// A banner with its element id.
pub struct Banner {
    pub id: &'static str,
    pub text: String,
}

pub fn render(banner: &Banner) -> AnyElement {
    div()
        .id(ElementId::Name(banner.id.into()))
        .h(size(theme::BANNER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .bg(color(theme::BANNER_WARNING))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::WARNING))
        .child(div().min_w_0().truncate().child(banner.text.clone()))
        .test_support()
        .into_any_element()
}
