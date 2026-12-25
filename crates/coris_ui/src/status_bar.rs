//! Status bar: branch, sync state, problems, language server and agent link.

use std::path::Path;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use coris_git::RefKind;

use crate::git_panel::{RepoId, Running, sync_counts};
use crate::graph_view::GraphStatus;
use crate::icons::{Codicon, codicon};
use crate::sample;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

/// The branch the bar names, and what Sync would move.
pub struct BranchStatus {
    name: String,
    sync: Option<SyncStatus>,
}

/// What a click on the item beside the branch does (`067`).
struct SyncStatus {
    repo: RepoId,
    /// The commits behind and ahead of the upstream; `None` for a branch
    /// with no upstream, which is published.
    counts: Option<(usize, usize)>,
    running: bool,
}

impl Shell {
    /// The branch of the Git Graph's repository while its tab is active,
    /// else of the active file's, else of the selected session's, else of
    /// the first one.
    pub(crate) fn branch_status(&self, cx: &App) -> Option<BranchStatus> {
        let repos = &self.git.read(cx).repos;
        let holding = |path: &Path| {
            repos
                .iter()
                .enumerate()
                .filter(|(_, b)| path.starts_with(&b.root))
                .max_by_key(|(_, b)| b.root.components().count())
                .map(|(ix, _)| ix)
        };
        let file = self
            .active_doc()
            .and_then(|id| holding(&self.editors.read(cx).doc(id)?.key));
        let repo = if self.center == CenterTab::Graph {
            self.graph.read(cx).repo
        } else if file.is_some() {
            file
        } else if let Some(session) = self.agents.read(cx).selected() {
            let workdir = &session.info.workdir;
            let repo = holding(&crate::editor::canonical(workdir.dir()));
            // A worktree the git panel does not list.
            if repo.is_none()
                && let Some(branch) = workdir.branch()
            {
                return Some(BranchStatus {
                    name: branch.to_owned(),
                    sync: None,
                });
            }
            repo
        } else {
            None
        };
        let repo = repo.unwrap_or(0);
        let block = repos.get(repo)?;
        let counts = sync_counts(block);
        // A branch with a commit, and a remote to publish it to.
        let publish = counts.is_none()
            && (block.refs.iter()).any(|r| r.kind == RefKind::Branch && r.current)
            && block.refs.iter().any(|r| r.kind == RefKind::Remote);
        Some(BranchStatus {
            name: block.status.as_ref()?.head.label().to_owned(),
            sync: (counts.is_some() || publish).then(|| SyncStatus {
                repo,
                counts,
                running: match &block.running {
                    Some(Running::Sync) => counts.is_some(),
                    Some(Running::Push(_)) => publish,
                    _ => false,
                },
            }),
        })
    }
}

/// Sync Changes, as VS Code's: the commits to pull and push, when there are
/// any, and a click that moves them. Publish Branch with no upstream.
fn sync_item(sync: SyncStatus, cx: &mut Context<Shell>) -> AnyElement {
    let SyncStatus {
        repo,
        counts,
        running,
    } = sync;
    let label = match counts {
        Some(_) if running => "Synchronizing Changes\u{2026}".to_owned(),
        Some((behind, ahead)) => {
            format!("Synchronize Changes, {behind} behind, {ahead} ahead")
        }
        None if running => "Publishing Branch\u{2026}".to_owned(),
        None => "Publish Branch".to_owned(),
    };
    let icon = if counts.is_none() && !running {
        Codicon::CloudUpload
    } else {
        Codicon::Sync
    };
    let glyph = codicon(icon, theme::ICON_SIZE_SMALL, theme::FOREGROUND);
    let glyph = if running {
        crate::widgets::spinning(glyph, "status-sync-spinner")
    } else {
        glyph.into_any_element()
    };
    let tip = label.clone();
    div()
        .id("status-sync")
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .cursor_pointer()
        .aria_label(label)
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(glyph)
        .children(
            counts
                .filter(|(behind, ahead)| behind + ahead > 0)
                .map(|(behind, ahead)| format!("{behind}\u{2193} {ahead}\u{2191}")),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.git.update(cx, |git, cx| git.sync(repo, window, cx))
        }))
        .test_support()
        .into_any_element()
}

/// `position` is the active file's cursor, one-based, when a file tab is
/// active. `graph` is the shown repository's state while the Git Graph tab is
/// active. `problems` is `None` while the folder's language servers are off
/// (`067`). `settings` is set while the
/// Settings tab is active: the file of the last settings write, if any; the
/// bar then reads only "Settings" and where it was saved (`007` R7).
/// `merge` is set while a merge tab is active: the repository's conflicted
/// files and what is being merged (`032` US1.16). `git_remote` says what a
/// running call to a remote does, with a turning sync icon (`042`); `waiting`
/// what the user waits for from a language server (`075`).
#[allow(clippy::too_many_arguments)]
pub fn render(
    branch: Option<BranchStatus>,
    position: Option<(u32, u32)>,
    image: Option<crate::image_view::ImageStatus>,
    graph: Option<GraphStatus>,
    rebase: Option<String>,
    merge: Option<(usize, String)>,
    pane_branches: Option<[Option<String>; 2]>,
    settings: Option<Option<String>>,
    git_remote: Option<String>,
    waiting: Option<&'static str>,
    lsp: AnyElement,
    problems: Option<(usize, usize)>,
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
    let agent_name = agents
        .read(cx)
        .selected()
        .map(|s| s.info.agent_name.clone());
    // The Git Graph's state wins over the panes'.
    let pane_branches = pane_branches.filter(|_| graph.is_none());
    let split = pane_branches.is_some();
    let (branch, sync) = match branch.filter(|_| !split) {
        Some(branch) => (Some(branch.name), branch.sync),
        None => (None, None),
    };
    bar()
        .children(branch.map(|branch| {
            div()
                .id("status-branch")
                .cursor_pointer()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_SM))
                .aria_label(branch.clone())
                .child(branch)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.show_graph(window, cx)),
                )
                .test_support()
        }))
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
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(b)
                }))
                .test_support()
        }))
        .children(sync.map(|sync| sync_item(sync, cx)))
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
        .children(problems.map(|(errors, warnings)| {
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
                .test_support()
        }))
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
        .children(waiting.map(|text| {
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(crate::widgets::spinning(
                    crate::icons::codicon(
                        crate::icons::Codicon::Sync,
                        theme::ICON_SIZE_SMALL,
                        theme::PRIMARY,
                    ),
                    "status-waiting-spinner",
                ))
                .child(
                    div()
                        .id("status-waiting")
                        .role(Role::Status)
                        .aria_label(text)
                        .child(text)
                        .test_support(),
                )
                .child(
                    div()
                        .id("status-waiting-cancel")
                        .role(Role::Button)
                        .cursor_pointer()
                        .aria_label("Cancel")
                        .text_color(color(theme::PRIMARY))
                        .child("Cancel")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_waiting(cx)))
                        .test_support(),
                )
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
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext};

    use crate::files::tests::open_proj;
    use crate::git_panel::tests::{click, label, present};

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// `067`: the bar counts the real commits, and a click syncs them.
    #[gpui_kit::test]
    fn the_bar_counts_the_commits_and_a_click_syncs_them(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            let origin = proj.with_file_name("origin.git");
            git(proj, &["init", "-q", "-b", "trunk"]);
            git(proj, &["commit", "-q", "--allow-empty", "-m", "one"]);
            git(
                proj,
                &[
                    "init",
                    "-q",
                    "--bare",
                    "-b",
                    "trunk",
                    origin.to_str().unwrap(),
                ],
            );
            git(proj, &["remote", "add", "origin", origin.to_str().unwrap()]);
        });
        let root = o.proj();
        cx.update_window(o.window.into(), |_, window, cx| {
            o.shell.update(cx, |shell, cx| {
                shell.state.set_trusted(&root, true).unwrap();
                shell.sync_git(window, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "status-branch"), "trunk");
        // No upstream yet: the click publishes the branch.
        assert_eq!(label(cx, o.window, "status-sync"), "Publish Branch");
        click(cx, o.window, "status-sync");
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(
            label(cx, o.window, "status-sync"),
            "Synchronize Changes, 0 behind, 0 ahead"
        );

        git(&root, &["commit", "-q", "--allow-empty", "-m", "two"]);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "git-refresh");
        assert_eq!(
            label(cx, o.window, "status-sync"),
            "Synchronize Changes, 0 behind, 1 ahead"
        );

        click(cx, o.window, "status-sync");
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(
            label(cx, o.window, "status-sync"),
            "Synchronize Changes, 0 behind, 0 ahead"
        );
        assert_eq!(
            git(&o.dir.path().join("origin.git"), &["rev-parse", "trunk"]),
            git(&root, &["rev-parse", "HEAD"])
        );
    }

    #[gpui_kit::test]
    fn without_a_repository_or_a_remote_nothing_is_made_up(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        assert!(!present(cx, o.window, "status-branch"));
        assert!(!present(cx, o.window, "status-sync"));
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "trunk"]);
            git(proj, &["commit", "-q", "--allow-empty", "-m", "one"]);
        });
        assert_eq!(label(cx, o.window, "status-branch"), "trunk");
        assert!(!present(cx, o.window, "status-sync"));
    }
}
