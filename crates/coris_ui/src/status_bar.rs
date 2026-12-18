//! Status bar: branch, sync state, problems, language server and agent link.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::Shell;
use crate::graph_view::GraphStatus;
use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// `position` is the active file's cursor, one-based, when a file tab is
/// active. `graph` is the shown repository's state while the Git Graph tab is
/// active; it replaces the sample branch. `settings` is set while the
/// Settings tab is active: the file of the last settings write, if any; the
/// bar then reads only "Settings" and where it was saved (`007` R7).
/// `merge` is set while a merge tab is active: the repository's conflicted
/// files and what is being merged (`032` US1.16). `git_remote` says what a
/// running call to a remote does, with a turning sync icon (`042`).
#[allow(clippy::too_many_arguments)]
pub fn render(
    position: Option<(u32, u32)>,
    image: Option<crate::image_view::ImageStatus>,
    graph: Option<GraphStatus>,
    rebase: Option<String>,
    merge: Option<(usize, String)>,
    pane_branches: Option<[Option<String>; 2]>,
    settings: Option<Option<String>>,
    git_remote: Option<String>,
    lsp: AnyElement,
    problems: (usize, usize),
    agents: &gpui_kit::Entity<crate::agent_sessions::AgentSessions>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    if let Some(saved) = settings {
        return bar()
            .child(div().id("status-settings").child("Settings").test_support())
            .child(div().flex_1())
            .children(saved.map(|file| {
                let text = format!("Saved to {file}");
                div()
                    .id("status-saved")
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
            }))
            .test_support()
            .into_any_element();
    }
    let (agent_name, session_branch) = {
        let agents = agents.read(cx);
        let selected = agents.selected();
        (
            selected.map(|s| s.info.agent_name.clone()),
            selected.and_then(|s| s.info.workdir.branch().map(str::to_owned)),
        )
    };
    let (errors, warnings) = problems;
    let (ahead, behind) = sample::AHEAD_BEHIND;
    // The Git Graph's state wins over the panes'.
    let pane_branches = pane_branches.filter(|_| graph.is_none());
    let split = pane_branches.is_some();
    let (branch, counts) = match &graph {
        Some(g) => (
            g.branch.clone(),
            g.counts.map(|(a, b)| format!("\u{2191}{a} \u{2193}{b}")),
        ),
        None => (
            session_branch.unwrap_or_else(|| "main".to_owned()),
            Some(format!("\u{2191}{ahead} \u{2193}{behind}")),
        ),
    };
    bar()
        .when(!split, |bar| {
            bar.child(
                div()
                    .id("status-branch")
                    .cursor_pointer()
                    .font_family(Fonts::mono(cx))
                    .aria_label(branch.clone())
                    .child(branch)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.show_graph(window, cx)),
                    )
                    .test_support(),
            )
        })
        .children(pane_branches.map(|branches| {
            let branches: Vec<String> = branches.into_iter().flatten().collect();
            let text = std::iter::once("2 panes".to_owned())
                .chain(branches.iter().cloned())
                .collect::<Vec<_>>()
                .join(" ");
            div()
                .id("status-panes")
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .aria_label(text)
                .child("2 panes")
                .children(branches.into_iter().map(|b| {
                    div()
                        .font_family(Fonts::mono(cx))
                        .text_color(color(theme::MUTED))
                        .child(b)
                }))
                .test_support()
        }))
        .children(counts.filter(|_| !split))
        .children(graph.as_ref().map(|g| {
            div()
                .id("status-changes")
                .child(format!("{} staged \u{b7} {} changed", g.staged, g.changed))
                .test_support()
        }))
        .children(graph.as_ref().filter(|g| g.conflicts > 0).map(|g| {
            div()
                .id("status-conflicts")
                .text_color(color(theme::WARNING))
                .child(format!("{} conflicts", g.conflicts))
                .test_support()
        }))
        .children(merge.as_ref().filter(|(n, _)| *n > 0).map(|(n, _)| {
            let text = if *n == 1 {
                "1 conflict".to_owned()
            } else {
                format!("{n} conflicts")
            };
            div()
                .id("status-conflicts")
                .text_color(color(theme::WARNING))
                .aria_label(text.clone())
                .child(text)
                .test_support()
        }))
        .child(
            div()
                .id("status-problems")
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .cursor_pointer()
                .aria_label(format!(
                    "{errors} {}, {warnings} {}",
                    if errors == 1 { "error" } else { "errors" },
                    if warnings == 1 { "warning" } else { "warnings" }
                ))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_problems(cx)))
                .child(div().text_color(color(theme::DANGER)).child("\u{25cf}"))
                .child(errors.to_string())
                .child(
                    div()
                        .pl(size(theme::SPACE_8))
                        .text_color(color(theme::WARNING))
                        .child("\u{25b2}"),
                )
                .child(warnings.to_string())
                .test_support(),
        )
        .child(div().flex_1())
        .children(git_remote.map(|text| {
            div()
                .id("status-git-remote")
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .aria_label(text.clone())
                .child(crate::widgets::spinning(
                    crate::icons::codicon(
                        crate::icons::Codicon::Sync,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ),
                    "status-git-spinner",
                ))
                .child(text)
                .test_support()
        }))
        .when(split, |bar| {
            bar.child(
                div()
                    .id("status-drag-hint")
                    .text_color(color(theme::MUTED))
                    .child("Drag a tab to an edge to split")
                    .test_support(),
            )
        })
        .children(rebase.map(|text| {
            div()
                .id("status-rebase")
                .cursor_pointer()
                .aria_label(text.clone())
                .child(text)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.show_rebase(window, cx)),
                )
                .test_support()
        }))
        .children(merge.map(|(_, text)| {
            div()
                .id("status-merging")
                .aria_label(text.clone())
                .child(text)
                .test_support()
        }))
        .children(graph.as_ref().map(|g| {
            div()
                .id("status-graph-count")
                .aria_label(format!("{} commits shown of {}", g.shown, g.total))
                .child(format!("{} commits shown of {}", g.shown, g.total))
                .test_support()
        }))
        .children(
            image
                .as_ref()
                .map(|image| crate::image_view::status(image, cx)),
        )
        .children(position.filter(|_| image.is_none()).map(|(line, column)| {
            div()
                .id("cursor-position")
                .aria_label(format!("Ln {line}, Col {column}"))
                .child(format!("Ln {line}, Col {column}"))
                .test_support()
        }))
        .child(lsp)
        .children(agent_name.map(|agent| format!("{agent} \u{b7} {}", sample::AGENT_PROTOCOL)))
        .test_support()
        .into_any_element()
}

/// The bar itself, before its items.
/// The status bar of the welcome screen (`009` R3): "Ready", or the clone
/// that runs.
pub fn welcome(cloning: Option<gpui_kit::SharedString>) -> AnyElement {
    let text = match cloning {
        Some(name) => format!("Cloning {name}\u{2026}"),
        None => "Ready".to_owned(),
    };
    bar()
        .child(
            div()
                .id("status-welcome")
                .text_color(color(theme::MUTED))
                .aria_label(text.clone())
                .child(text)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

fn bar() -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("status-bar")
        .h(size(theme::STATUS_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_16))
        .px(size(theme::SPACE_12))
        .bg(color(theme::PANEL))
        .border_t_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
}
