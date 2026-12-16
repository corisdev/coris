//! Banners (`013-dialogs`, `Notifications.dc.html`): a state that lasts,
//! with one action. A banner stays until its state ends: its owner gives
//! one while the state holds. There are three places, at most one banner in
//! each: the window (under the title bar), a region (under the tab bar of
//! the column it concerns) and a panel (the first item of that panel).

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

/// Where a banner sits. A window or region banner is a strip across its
/// place; a panel banner is inset, outlined, and has no dismiss button: it
/// leaves when the panel's state ends.
// Region and panel banners wait for their first states, which belong to
// other specs (a merge in progress, a worktree removed outside): until then
// only the tests and the design screenshots build them.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(test, feature = "visual-test")), allow(dead_code))]
pub enum Place {
    Window,
    Region,
    Panel,
}

/// A banner with its element id; its buttons are `<id>-action` and
/// `<id>-dismiss`.
pub struct Banner {
    pub id: &'static str,
    pub place: Place,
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
            place: Place::Window,
            text,
            tone: Tone::Warning,
            action: None,
            dismiss: None,
        }
    }
}

pub fn render(banner: &Banner) -> AnyElement {
    let info = banner.tone == Tone::Info;
    let panel = banner.place == Place::Panel;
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
        .map(|el| {
            if panel {
                el.mx(size(theme::SPACE_8))
                    .mt(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(if info {
                        theme::BORDER_STRONG
                    } else {
                        theme::BANNER_WARNING_BORDER
                    }))
            } else {
                el.border_b_1().border_color(color(theme::BORDER))
            }
        })
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(if info {
            icon(IconName::Info, theme::BANNER_ICON, theme::PRIMARY)
        } else {
            icon(IconName::TriangleAlert, theme::BANNER_ICON, theme::WARNING)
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
        .when_some(banner.dismiss.clone().filter(|_| !panel), |el, handler| {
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Context, IntoElement, Render, TestAppContext, px};

    use super::*;

    /// A window that shows one banner of each place.
    struct Sample {
        pressed: Rc<Cell<u32>>,
    }

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let banner = |id: &'static str, place: Place| {
                let pressed = self.pressed.clone();
                Banner {
                    place,
                    action: Some((
                        "Resolve".into(),
                        Rc::new(move |_, _| pressed.set(pressed.get() + 1)),
                    )),
                    dismiss: Some(Rc::new(|_, _| {})),
                    ..Banner::warning(id, "Merge in progress \u{b7} 1 conflict".into())
                }
            };
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .child(render(&banner("banner-window", Place::Window)))
                .child(render(&banner("banner-region", Place::Region)))
                .child(render(&banner("banner-panel", Place::Panel)))
        }
    }

    #[gpui_kit::test]
    fn each_place_shows_its_banner_and_a_panel_banner_has_no_dismiss(cx: &mut TestAppContext) {
        crate::tests::setup(cx);
        let pressed = Rc::new(Cell::new(0));
        let state = pressed.clone();
        let window = cx.open_window(gpui_kit::size(px(400.), px(300.)), |window, cx| {
            let view = cx.new(|_| Sample { pressed: state });
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        let (strip, inset) = crate::git_panel::tests::with(cx, window, |w, _| {
            for id in ["banner-window", "banner-region", "banner-panel"] {
                assert_eq!(
                    w.find(id).bounds().size.height,
                    px(theme::BANNER_HEIGHT),
                    "{id}"
                );
            }
            assert!(w.try_find("banner-window-dismiss").is_some());
            assert!(w.try_find("banner-region-dismiss").is_some());
            assert!(w.try_find("banner-panel-dismiss").is_none());
            (
                w.find("banner-region").bounds(),
                w.find("banner-panel").bounds(),
            )
        });
        // A strip spans its place; a panel banner is inset by 8 on each side.
        assert_eq!(strip.size.width, px(400.));
        assert_eq!(inset.size.width, px(400. - 2. * theme::SPACE_8));
        assert_eq!(inset.origin.x, px(theme::SPACE_8));
        for id in ["banner-window-action", "banner-panel-action"] {
            crate::git_panel::tests::click(cx, window, id);
        }
        assert_eq!(pressed.get(), 2);
    }
}
