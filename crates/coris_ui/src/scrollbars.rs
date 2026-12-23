//! The scrollbar of the lists that open at the top of the window (`083` US2):
//! the quick pick, the branch and theme pickers and the language servers
//! panel. On macOS it shows only while the list scrolls; elsewhere it follows
//! the system.

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Global, IntoElement, ParentElement as _, ScrollHandle, Styled as _, div};

use crate::theme::size;

/// The track, no wider than the thumb and its inset, so that it ends before
/// the buttons of the rows.
const TRACK: f32 = 12.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum System {
    MacOs,
    Windows,
    /// Linux, with GNOME's overlay scrolling when it is known.
    Linux {
        overlay: Option<bool>,
    },
}

/// GNOME's `overlay-scrolling`. GPUI does not read it: on Linux it always
/// says that scrollbars stay.
#[derive(Default)]
struct Overlay(Option<bool>);

impl Global for Overlay {}

/// When the scrollbar shows; `None` leaves it to the component, which reads
/// the setting of Windows.
fn mode(system: System) -> Option<ScrollbarMode> {
    match system {
        System::MacOs => Some(ScrollbarMode::Scrolling),
        System::Windows => None,
        System::Linux {
            overlay: Some(true),
        } => Some(ScrollbarMode::Hover),
        System::Linux { .. } => Some(ScrollbarMode::Always),
    }
}

fn system(cx: &App) -> System {
    if cfg!(target_os = "macos") {
        System::MacOs
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux {
            overlay: cx.try_global::<Overlay>().and_then(|o| o.0),
        }
    }
}

/// `XDG_CURRENT_DESKTOP` is a list, such as `ubuntu:GNOME`.
fn is_gnome(desktop: &str) -> bool {
    desktop
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("GNOME"))
}

/// What `gsettings get` printed.
fn parse(answer: &str) -> Option<bool> {
    answer.trim().parse().ok()
}

/// Asks GNOME for its setting, once, off the UI thread.
pub(crate) fn init(cx: &mut App) {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !cfg!(target_os = "linux") || !is_gnome(&desktop) {
        return;
    }
    let answer = cx.background_executor().spawn(async {
        let output = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "overlay-scrolling"])
            .output()
            .ok()?;
        parse(&String::from_utf8_lossy(&output.stdout))
    });
    cx.spawn(async move |cx| {
        let overlay = answer.await;
        cx.update(|cx| cx.set_global(Overlay(overlay)));
    })
    .detach();
}

/// The scrollbar of the list scrolled by `handle`, over the box it is a child
/// of. That box holds the list and does not scroll itself, or the scrollbar
/// would move away with the rows.
pub(crate) fn top_dropdown(handle: &ScrollHandle, cx: &App) -> impl IntoElement + use<> {
    div().absolute().inset_0().child(
        Scrollbar::vertical(handle)
            .id("top-dropdown-scrollbar")
            .viewport_from_layout()
            .styles(|styles| styles.track(|track| track.width(size(TRACK))))
            .when_some(mode(system(cx)), Scrollbar::mode),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Bounds, Pixels, ScrollDelta, TestAppContext, WindowHandle, point, px};

    use super::*;
    use crate::git_panel::tests::with;

    #[test]
    fn each_system_shows_scrollbars_its_way() {
        let linux = |overlay| mode(System::Linux { overlay });
        assert_eq!(mode(System::MacOs), Some(ScrollbarMode::Scrolling));
        assert_eq!(mode(System::Windows), None);
        assert_eq!(linux(Some(true)), Some(ScrollbarMode::Hover));
        assert_eq!(linux(Some(false)), Some(ScrollbarMode::Always));
        assert_eq!(linux(None), Some(ScrollbarMode::Always));
    }

    #[test]
    fn only_gnome_is_asked_and_only_a_clear_answer_counts() {
        assert!(is_gnome("GNOME") && is_gnome("ubuntu:GNOME"));
        assert!(!is_gnome("KDE") && !is_gnome("") && !is_gnome("X-Cinnamon"));
        assert_eq!(parse("true\n"), Some(true));
        assert_eq!(parse("false\n"), Some(false));
        assert_eq!(parse(""), None);
        assert_eq!(parse("No such key"), None);
    }

    pub(crate) fn bounds(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        id: &str,
    ) -> Bounds<Pixels> {
        let id = id.to_owned();
        with(cx, window, |w, _| w.find(id).bounds())
    }

    /// Scrolls the list `id` a little, so that its scrollbar shows on every
    /// system, then drags the thumb down. The first row, `row`, must follow.
    pub(crate) fn drag_scrolls(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        id: &str,
        row: &str,
    ) {
        let start = bounds(cx, window, row).top();
        let list = id.to_owned();
        with(cx, window, |w, cx| {
            w.scroll(list, ScrollDelta::Pixels(point(px(0.), px(-4.))), cx)
        });
        cx.run_until_parked();
        // Shown now, it takes the press at the next frame.
        with(cx, window, |_, _| {});
        with(cx, window, |_, _| {});
        let before = bounds(cx, window, row).top();
        assert!(before < start, "the wheel scrolls");
        let list = bounds(cx, window, id);
        let from = point(list.right() - px(7.), list.top() + px(20.));
        let to = from + point(px(0.), px(60.));
        with(cx, window, |w, cx| w.drag(from, to, cx));
        cx.run_until_parked();
        let after = bounds(cx, window, row).top();
        assert!(after < before - px(20.), "{after:?} after {before:?}");
    }
}
