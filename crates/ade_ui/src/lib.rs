//! The GPUI layer: application shell and panels.
//!
//! This is the only library crate that depends on GPUI. Panels are thin views
//! over the core crates (`ade_workspace`, `ade_project`, `ade_git`, ...),
//! which hold the logic and are tested without a window.
//!
//! For now the shell is an empty window; the dock layout and file explorer
//! arrive with milestone M1.

use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
    TaskExt as _, TitlebarOptions, Window, WindowOptions, div,
};

pub const APP_NAME: &str = "ADE";

/// Starts the application and blocks until it quits.
pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            open_main_window(cx);
        });
}

fn open_main_window(cx: &mut App) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Shell)).detach_and_log_err(cx);
}

/// Root view of a workspace window.
struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child("ADE: Agent Development Environment")
    }
}
