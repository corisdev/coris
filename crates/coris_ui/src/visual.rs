//! Screenshots of the real window, rendered off screen with Metal, to compare
//! with the design by eye (`docs/DESIGN-SYNC.md`):
//!
//! ```sh
//! cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [files|search[=query]|changes|graph|rebase=<summary>]
//! ```

use std::path::Path;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{AppContext as _, VisualTestAppContext, px, size};

use crate::startup::{Boot, open_path};
use crate::widgets::Fonts;
use crate::{
    RightTab, Shell, apply_theme, assets, editing, git_panel, searching, terminals, theme,
};

/// Opens `folder` in a 1440×900 off-screen window, shows `view` in the right
/// sidebar and writes the frame to `out`. Must run on the main thread.
pub fn screenshot(folder: &Path, out: &Path, view: &str) {
    let (view, query) = view.split_once('=').unwrap_or((view, ""));
    let right = match view {
        "search" => RightTab::Search,
        "changes" => RightTab::Changes,
        _ => RightTab::Files,
    };
    let mut cx = VisualTestAppContext::with_asset_source(
        gpui_kit::platform::current_platform(false),
        Arc::new(assets::Assets),
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        Fonts::install(cx);
        apply_theme(cx);
        git_panel::init(cx);
        editing::init(cx);
        searching::init(cx);
        terminals::init(cx);
    });
    let workspace = open_path(&folder.canonicalize().expect("the folder exists")).expect("opens");
    let user_dir = std::env::temp_dir().join("coris-shot");
    let mut shell = None;
    let window = cx
        .open_offscreen_window(
            size(px(theme::WINDOW_WIDTH), px(theme::WINDOW_HEIGHT)),
            |window, cx| {
                let boot = Boot::for_test(workspace, &user_dir);
                let view = cx.new(|cx| Shell::new(boot, window, cx));
                shell = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .expect("an off-screen window");
    let shell = shell.expect("the window ran its builder");
    for _ in 0..20 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update(|cx| shell.update(cx, |shell, cx| shell.select_right(right, cx)));
    if !query.is_empty() {
        let search = cx.update(|cx| shell.read(cx).search.clone());
        cx.update_window(window.into(), |_, window, cx| {
            search.update(cx, |search, cx| search.set_query(query, window, cx))
        })
        .expect("the window is open");
    }
    if view == "graph" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
        // `graph=filter` opens the Branches list.
        if query == "filter" {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    shell.graph.update(cx, |graph, cx| {
                        graph.menu = Some(crate::graph_view::GraphMenu::Filter);
                        cx.notify();
                    })
                })
            });
        }
        // `graph=N` opens the details of the Nth commit.
        if let Ok(at) = query.parse::<usize>() {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    let id = shell
                        .graph
                        .read(cx)
                        .rows
                        .get(at)
                        .map(|r| r.commit.id.clone());
                    shell.graph_select(id, cx);
                })
            });
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `rebase=<summary>` opens Interactive Rebase onto that commit.
    if view == "rebase" {
        let wait = |cx: &mut VisualTestAppContext| {
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        };
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        wait(&mut cx);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let onto = shell
                    .graph
                    .read(cx)
                    .rows
                    .iter()
                    .find(|r| r.commit.summary == query)
                    .map(|r| r.commit.id.clone());
                if let Some(onto) = onto {
                    shell.open_rebase(0, onto, window, cx);
                }
            })
        })
        .expect("the window is open");
        wait(&mut cx);
    }
    if view == "terminal" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_terminal(window, cx))
        })
        .expect("the window is open");
        let pane = cx.update(|cx| {
            shell
                .read(cx)
                .terminals
                .active_tab()
                .map(|t| t.pane.clone())
        });
        if let Some(pane) = pane {
            let cmd = if query.is_empty() {
                "ls -la; echo; printf '\\033[31mred\\033[32m green\\033[34m blue\\033[0m\\n'\r"
            } else {
                query
            };
            cx.update(|cx| pane.update(cx, |p, _| p.terminal.text(cmd)));
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    for _ in 0..20 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).expect("a screenshot");
    image.save(&out).expect("the screenshot is written");
}
