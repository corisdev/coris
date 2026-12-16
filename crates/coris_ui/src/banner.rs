//! The window banner under the title bar: one line for the whole app
//! (`Notifications.dc.html`). At most one is shown.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::theme::{self, color, size};
use crate::widgets::icon;

/// What a banner's button does.
pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A warning (a problem to fix) or an info line (an update ready).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Info,
}

/// A banner with its element id; its buttons are `<id>-action` and
/// `<id>-dismiss`.
pub struct Banner {
    pub id: &'static str,
    pub text: String,
    pub tone: Tone,
    /// The link-coloured button on the right, and what it does.
    pub action: Option<(SharedString, Handler)>,
    /// The × button.
    pub dismiss: Option<Handler>,
}

impl Banner {
    pub fn warning(id: &'static str, text: String) -> Self {
        Self {
            id,
            text,
            tone: Tone::Warning,
            action: None,
            dismiss: None,
        }
    }
}

pub fn render(banner: &Banner) -> AnyElement {
    let info = banner.tone == Tone::Info;
    let button = |suffix: &str, handler: Handler| {
        div()
            .id(ElementId::Name(format!("{}-{suffix}", banner.id).into()))
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, window, cx| handler(window, cx))
            .test_support()
    };
    div()
        .id(ElementId::Name(banner.id.into()))
        .h(size(theme::BANNER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .bg(color(if info {
            theme::BANNER_INFO
        } else {
            theme::BANNER_WARNING
        }))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(if info {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::WARNING
        }))
        .when(info, |el| {
            el.child(icon(IconName::Info, theme::BANNER_ICON, theme::PRIMARY))
        })
        .child(div().min_w_0().truncate().child(banner.text.clone()))
        .child(div().flex_1())
        .when_some(banner.action.clone(), |el, (label, handler)| {
            el.child(
                button("action", handler)
                    .text_color(color(theme::PRIMARY))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
        })
        .when_some(banner.dismiss.clone(), |el, handler| {
            el.child(
                button("dismiss", handler)
                    .w(size(theme::SPACE_18))
                    .flex()
                    .justify_center()
                    .text_size(size(theme::TEXT_TITLE))
                    .text_color(color(theme::MUTED))
                    .child("×"),
            )
        })
        .test_support()
        .into_any_element()
}
