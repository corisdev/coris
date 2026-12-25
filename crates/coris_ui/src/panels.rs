//! Dragging the borders of the sessions and right sidebars and of the
//! PROBLEMS panel (`003` User Story 6, `EditorDetails.dc.html` card 3). The ranges and the snap are
//! `coris_workspace::PanelRange`'s; this draws the handles and the size
//! label and keeps the sizes.

use coris_workspace::{
    CENTER_MIN_HEIGHT, CENTER_MIN_WIDTH, PROBLEMS_PANEL, PanelRange, RIGHT_PANEL, SESSIONS_PANEL,
};
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::{
    AnyElement, AppContext as _, Axis, Context, DragMoveEvent, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, Styled as _, TestSupportExt as _, Window,
    div, relative,
};

use crate::Shell;
use crate::theme::{self, color, size};

/// Which panel a border resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Sessions,
    Right,
    /// The PROBLEMS panel, under the center.
    Bottom,
}

impl Side {
    fn range(self) -> PanelRange {
        match self {
            Side::Sessions => SESSIONS_PANEL,
            Side::Right => RIGHT_PANEL,
            Side::Bottom => PROBLEMS_PANEL,
        }
    }
}

/// What a border drag carries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PanelDrag(pub Side);

/// The drag draws nothing under the pointer: the panel itself moves.
pub(crate) struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The handle on the inner border of a panel; a double click puts back the
/// default size.
pub(crate) fn handle(side: Side, cx: &mut Context<Shell>) -> impl IntoElement {
    let (id, axis, edge) = match side {
        Side::Sessions => ("sessions-resize", Axis::Horizontal, HandleEdge::Trailing),
        Side::Right => ("right-resize", Axis::Horizontal, HandleEdge::Leading),
        Side::Bottom => ("problems-resize", Axis::Vertical, HandleEdge::Leading),
    };
    resize_handle::<PanelDrag, NoGhost>(id, axis)
        .inside(edge)
        .on_drag(PanelDrag(side), |_, _, _, cx| cx.new(|_| NoGhost))
        // The band hides the row under it: a drag let go on it ends here.
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.panel_drag.is_some() {
                    this.end_panel_drag(cx);
                }
            }),
        )
        .on_double_click(cx.listener(move |this, _, _, cx| {
            this.set_panel_width(side, side.range().default, cx);
            this.save_layout(cx);
        }))
}

/// "352 px" by the border while it is dragged.
pub(crate) fn width_label(shell: &Shell, side: Side, cx: &Context<Shell>) -> Option<AnyElement> {
    if shell.panel_drag.map(|(s, _)| s) != Some(side) || !cx.has_active_drag() {
        return None;
    }
    let label = div()
        .id("panel-width")
        .absolute()
        .top(relative(0.46))
        .px(size(theme::SPACE_6))
        .py(size(theme::SPACE_2))
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .text_size(theme::code(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .font_family(crate::widgets::Fonts::mono(cx))
        .child(format!("{} px", shell.panel_width(side).round()))
        .test_support();
    Some(
        match side {
            Side::Sessions => label.right(size(theme::SPACE_8)),
            Side::Right => label.left(size(theme::SPACE_8)),
            Side::Bottom => label.left(relative(0.48)).top(size(theme::SPACE_8)),
        }
        .into_any_element(),
    )
}

impl Shell {
    pub(crate) fn panel_width(&self, side: Side) -> f32 {
        match side {
            Side::Sessions => self.sessions_width,
            Side::Right => self.right_width,
            Side::Bottom => self.problems_height,
        }
    }

    fn set_panel_width(&mut self, side: Side, width: f32, cx: &mut Context<Self>) {
        match side {
            Side::Sessions => self.sessions_width = width,
            Side::Right => self.right_width = width,
            Side::Bottom => self.problems_height = width,
        }
        cx.notify();
    }

    /// Follows a border drag over the row of the three columns: below the
    /// minimum the panel closes, and the center keeps `CENTER_MIN_WIDTH` and
    /// `CENTER_MIN_HEIGHT`.
    pub(crate) fn drag_panel(&mut self, event: &DragMoveEvent<PanelDrag>, cx: &mut Context<Self>) {
        let PanelDrag(side) = *event.drag(cx);
        let (bounds, at) = (event.bounds, event.event.position);
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let (wanted, room) = match side {
            Side::Sessions => (
                f32::from(at.x - bounds.left()),
                width - self.right_shown_width(cx) - CENTER_MIN_WIDTH,
            ),
            Side::Right => (
                f32::from(bounds.right() - at.x),
                if self.sessions_hidden {
                    width - CENTER_MIN_WIDTH
                } else {
                    width - self.sessions_width - CENTER_MIN_WIDTH
                },
            ),
            Side::Bottom => (
                f32::from(bounds.bottom() - at.y),
                height - CENTER_MIN_HEIGHT,
            ),
        };
        let start = match self.panel_drag {
            Some((s, start)) if s == side => start,
            _ => self.panel_width(side),
        };
        self.panel_drag = Some((side, start));
        match side.range().drag(wanted, room) {
            Some(width) => self.set_panel_width(side, width, cx),
            None => {
                // Closed, it opens again as it was before the drag.
                self.end_panel_drag(cx);
                self.set_panel_width(side, start, cx);
                match side {
                    Side::Sessions => self.sessions_hidden = true,
                    Side::Right => self.hide_right_sidebar(cx),
                    Side::Bottom => self.problems = None,
                }
                cx.notify();
            }
        }
    }

    /// A drag of a border ended: the widths are saved with the layout.
    pub(crate) fn end_panel_drag(&mut self, cx: &mut Context<Self>) {
        self.panel_drag = None;
        self.save_layout(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, point, px};

    use crate::files::tests::{Opened, open_proj};
    use crate::git_panel::tests::{present, with};
    use crate::theme;

    fn width(cx: &mut TestAppContext, o: &Opened, id: &'static str) -> f32 {
        with(cx, o.window, move |w, cx| {
            w.render_frame(cx);
            f32::from(w.find(id).bounds().size.width)
        })
    }

    /// Drags the handle `id` by `dx` from its middle.
    fn drag(cx: &mut TestAppContext, o: &Opened, id: &'static str, dx: f32) {
        with(cx, o.window, move |w, cx| {
            w.render_frame(cx);
            let from = w.find(id).bounds().center();
            w.drag(from, point(from.x + px(dx), from.y), cx);
        });
        cx.run_until_parked();
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= 4.
    }

    #[gpui_kit::test]
    fn dragging_a_border_resizes_its_sidebar_and_is_saved(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        drag(cx, &o, "sessions-resize", 60.);
        let sessions = width(cx, &o, "sessions");
        assert!(
            near(sessions, theme::LEFT_SIDEBAR_WIDTH + 60.),
            "{sessions}"
        );
        drag(cx, &o, "right-resize", -100.);
        let right = width(cx, &o, "right-sidebar");
        assert!(near(right, theme::RIGHT_SIDEBAR_WIDTH + 100.), "{right}");
        assert!(
            !present(cx, o.window, "panel-width"),
            "the label goes with the drag"
        );
        let shell = o.shell.clone();
        let saved = cx.update(|cx| {
            let s = shell.read(cx);
            let key = s.workspace.key().expect("a folder workspace");
            let layout = s.state.load_layout(&key).unwrap().unwrap();
            (layout.sessions_width, layout.right_width)
        });
        assert_eq!(saved, (Some(sessions), Some(right)));
        // A double click puts back the default.
        with(cx, o.window, |w, cx| w.double_click("sessions-resize", cx));
        assert_eq!(width(cx, &o, "sessions"), theme::LEFT_SIDEBAR_WIDTH);
    }

    /// `019` US3.7 to 3.9.
    #[gpui_kit::test]
    fn the_problems_panel_is_dragged_from_its_top_border(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        with(cx, o.window, |w, cx| w.click("toggle-panel", cx));
        let height = |cx: &mut TestAppContext, id: &'static str| {
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                f32::from(w.find(id).bounds().size.height)
            })
        };
        let up = |cx: &mut TestAppContext, dy: f32| {
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                let from = w.find("problems-resize").bounds().center();
                w.drag(from, point(from.x, from.y - px(dy)), cx);
            });
            cx.run_until_parked();
        };
        let default = coris_workspace::PROBLEMS_PANEL.default;
        assert_eq!(height(cx, "problems"), default);
        up(cx, 120.);
        let taller = height(cx, "problems");
        assert!(near(taller, default + 120.), "{taller}");
        let saved = cx.update(|cx| {
            let s = o.shell.read(cx);
            let key = s.workspace.key().unwrap();
            s.state.load_layout(&key).unwrap().unwrap().problems_height
        });
        assert_eq!(saved, Some(taller));

        up(cx, 3000.);
        let center = height(cx, "center");
        assert!(near(center, coris_workspace::CENTER_MIN_HEIGHT), "{center}");
        // A height saved in a taller window leaves room for the center.
        cx.update(|cx| o.shell.update(cx, |s, _| s.problems_height = 3000.));
        let center = height(cx, "center");
        assert!(near(center, coris_workspace::CENTER_MIN_HEIGHT), "{center}");
        with(cx, o.window, |w, cx| w.double_click("problems-resize", cx));
        assert_eq!(height(cx, "problems"), default);

        up(cx, -200.);
        assert!(!present(cx, o.window, "problems"), "it snaps closed");
        with(cx, o.window, |w, cx| w.click("toggle-panel", cx));
        assert_eq!(height(cx, "problems"), default, "as it was");
    }

    #[gpui_kit::test]
    fn the_center_keeps_its_minimum_and_a_short_drag_closes_the_panel(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let window: Pixels = with(cx, o.window, |w, _| w.viewport_size().width);
        drag(cx, &o, "right-resize", -2000.);
        let right = width(cx, &o, "right-sidebar");
        let center = f32::from(window) - theme::LEFT_SIDEBAR_WIDTH - right;
        assert!(right <= coris_workspace::RIGHT_PANEL.max);
        assert!(center >= coris_workspace::CENTER_MIN_WIDTH - 1., "{center}");
        drag(cx, &o, "sessions-resize", -150.);
        assert!(
            !present(cx, o.window, "sessions"),
            "below 200 it snaps closed"
        );
        let kept = cx.update(|cx| o.shell.read(cx).sessions_width);
        assert_eq!(
            kept,
            theme::LEFT_SIDEBAR_WIDTH,
            "reopening shows it as it was"
        );
    }
}
