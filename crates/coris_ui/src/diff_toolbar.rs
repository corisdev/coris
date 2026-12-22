//! The diff tab's title toolbar and its More Actions menu (`041`), as VS
//! Code's diff editor with Claude Code and GitLens: add to the chat, open
//! the file, previous and next change, collapse unchanged regions, the
//! file's previous and next revision and the commit of a line.

use std::path::PathBuf;
use std::sync::Arc;

use coris_git::{CommitId, DiffSide, Repository};
use coris_workspace::palette::binding_label;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Point, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, anchored, deferred, div,
};

use crate::diff_view::{DiffId, DiffKey, DiffMode};
use crate::git_panel::HunkOp;
use crate::icons::Codicon;
use crate::theme;
use crate::title_menu::{
    disabled, disabled_because, item, line, list, submenu, tool, tool_separator, tool_with,
};
use crate::{CenterTab, Shell};

/// The open More Actions menu of a diff tab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OpenMenu {
    pub tab: DiffId,
    pub at: Point<Pixels>,
    pub sub: Option<Submenu>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Submenu {
    Annotations,
    View,
}

/// What a diff tab can do, from its key, its current change and the
/// sessions.
struct Can {
    agent: bool,
    previous_revision: bool,
    next_revision: bool,
    line_commit: bool,
    /// Stage Changes (`Unstaged`) or Unstage Changes (`Staged`) on its file.
    file_side: Option<DiffSide>,
    /// The side Stage/Unstage/Revert Selected Ranges act on.
    selected_side: Option<DiffSide>,
}

impl Shell {
    fn diff_can(&self, id: DiffId, cx: &App) -> Option<Can> {
        let diffs = self.diffs.read(cx);
        let tab = diffs.tab(id)?;
        let has_changes = tab.data.diffs.iter().any(|d| !d.hunks.is_empty());
        let (file_side, history, next) = match &tab.key {
            DiffKey::File { side, .. } => (Some(*side), true, false),
            DiffKey::CommitFile { .. } => (None, true, true),
            _ => (None, false, false),
        };
        let selected_side = match tab.key.side() {
            side @ (DiffSide::Unstaged | DiffSide::Staged)
                if tab.current.is_some() && !diffs.ignore_whitespace =>
            {
                Some(side)
            }
            _ => None,
        };
        Some(Can {
            agent: self.agents.read(cx).selected_id().is_some() && !tab.data.diffs.is_empty(),
            previous_revision: history,
            next_revision: next,
            line_commit: history && has_changes,
            file_side,
            selected_side,
        })
    }

    /// The toolbar at the right of the tab row of diff tab `id`.
    pub(crate) fn diff_toolbar(&self, id: DiffId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let can = self.diff_can(id, cx)?;
        let collapsed = self.diffs.read(cx).tab(id)?.collapsed;
        let agent = if can.agent {
            tool(
                "diff-toolbar-agent",
                "Add to the session\u{2019}s chat",
                Codicon::Sparkle,
                theme::AGENT,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.diff_add_to_chat(id, window, cx)
            }))
        } else {
            tool_with(
                "diff-toolbar-agent",
                "No agent session to add to",
                Codicon::Sparkle,
                theme::SUBTLE,
            )
        };
        let enabled = |on: bool,
                       button_id: &'static str,
                       label: &'static str,
                       off: &'static str,
                       glyph: Codicon| {
            if on {
                tool(button_id, label, glyph, theme::MUTED)
            } else {
                tool_with(button_id, off, glyph, theme::SUBTLE)
            }
        };
        Some(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(theme::size(theme::SPACE_2))
                .px(theme::size(theme::SPACE_8))
                .child(agent.test_support())
                .child(
                    tool(
                        "diff-toolbar-open-file",
                        "Open File",
                        Codicon::GoToFile,
                        theme::MUTED,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.diff_open_file(id, window, cx)
                    }))
                    .test_support(),
                )
                .child(
                    tool(
                        "diff-toolbar-prev",
                        "Previous Change",
                        Codicon::ArrowUp,
                        theme::MUTED,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.diffs
                            .update(cx, |diffs, cx| diffs.go_to_change(id, -1, cx))
                    }))
                    .test_support(),
                )
                .child(
                    tool(
                        "diff-toolbar-next",
                        "Next Change",
                        Codicon::ArrowDown,
                        theme::MUTED,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.diffs
                            .update(cx, |diffs, cx| diffs.go_to_change(id, 1, cx))
                    }))
                    .test_support(),
                )
                .child(
                    tool(
                        "diff-toolbar-collapse",
                        "Collapse Unchanged Regions",
                        if collapsed {
                            Codicon::MapFilled
                        } else {
                            Codicon::Map
                        },
                        theme::MUTED,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.diffs
                            .update(cx, |diffs, cx| diffs.set_collapsed(id, !collapsed, cx))
                    }))
                    .test_support(),
                )
                .child(tool_separator())
                .child(
                    enabled(
                        can.previous_revision,
                        "diff-toolbar-prev-revision",
                        "Open Changes with Previous Revision",
                        "Open Changes with Previous Revision \u{b7} not for this diff",
                        Codicon::ArrowLeft,
                    )
                    .when(can.previous_revision, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.diff_revision(id, -1, window, cx)
                        }))
                    })
                    .test_support(),
                )
                .child(
                    enabled(
                        can.line_commit,
                        "diff-toolbar-line-commit",
                        "Show the Commit of the Line",
                        "Show the Commit of the Line \u{b7} not for this diff",
                        Codicon::GitCommit,
                    )
                    .when(can.line_commit, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.diff_line_commit(id, window, cx)
                        }))
                    })
                    .test_support(),
                )
                .child(
                    enabled(
                        can.next_revision,
                        "diff-toolbar-next-revision",
                        "Open Changes with Next Revision",
                        "Open Changes with Next Revision \u{b7} this is the newest",
                        Codicon::ArrowRight,
                    )
                    .when(can.next_revision, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.diff_revision(id, 1, window, cx)
                        }))
                    })
                    .test_support(),
                )
                .child(
                    tool(
                        "diff-toolbar-more",
                        "More Actions\u{2026}",
                        Codicon::Ellipsis,
                        theme::MUTED,
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let at = event.position();
                        this.diffs.update(cx, |diffs, cx| {
                            diffs.menu = match diffs.menu {
                                Some(m) if m.tab == id => None,
                                _ => Some(OpenMenu {
                                    tab: id,
                                    at,
                                    sub: None,
                                }),
                            };
                            cx.notify();
                        })
                    }))
                    .test_support(),
                )
                .into_any_element(),
        )
    }

    /// The More Actions menu of diff tab `id`, when open: VS Code's rows,
    /// those of features Coris does not have disabled.
    pub(crate) fn diff_menu(&self, id: DiffId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.diffs.read(cx).menu.filter(|m| m.tab == id)?;
        let can = self.diff_can(id, cx)?;
        let (mode, ignore_whitespace) = {
            let diffs = self.diffs.read(cx);
            (diffs.mode, diffs.ignore_whitespace)
        };
        let collapsed = self.diffs.read(cx).tab(id)?.collapsed;
        let close = |this: &mut Shell, cx: &mut Context<Shell>| {
            this.diffs.update(cx, |diffs, cx| {
                diffs.menu = None;
                cx.notify();
            })
        };
        let open_sub = move |sub: Submenu| {
            move |this: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
                this.diffs.update(cx, |diffs, cx| {
                    if let Some(m) = &mut diffs.menu {
                        m.sub = (m.sub != Some(sub)).then_some(sub);
                    }
                    cx.notify();
                })
            }
        };
        let annotations = || {
            list("diff-menu-annotations")
                .child(disabled("diff-menu-blame", "Toggle File Blame").test_support())
                .child(disabled("diff-menu-heatmap", "Toggle File Heatmap").test_support())
                .child(disabled("diff-menu-changes", "Toggle File Changes").test_support())
                .child(line())
                .child(
                    disabled(
                        "diff-menu-annotation-settings",
                        "Open File Annotation Settings",
                    )
                    .test_support(),
                )
                .test_support()
        };
        let mode_item = |item_id: &'static str, label: &'static str, this: DiffMode| {
            item(item_id, label, mode == this, "")
                .on_click(cx.listener(move |shell, _: &ClickEvent, _, cx| {
                    close(shell, cx);
                    shell.diffs.update(cx, |diffs, cx| diffs.set_mode(this, cx))
                }))
                .test_support()
        };
        let view = || {
            list("diff-menu-view")
                .child(mode_item("diff-menu-unified", "Unified", DiffMode::Unified))
                .child(mode_item("diff-menu-split", "Split", DiffMode::Split))
                .child(line())
                .child(
                    item(
                        "diff-menu-collapse",
                        "Collapse Unchanged Regions",
                        collapsed,
                        "",
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        close(this, cx);
                        this.diffs
                            .update(cx, |diffs, cx| diffs.set_collapsed(id, !collapsed, cx))
                    }))
                    .test_support(),
                )
                .test_support()
        };
        let stage_file = match can.file_side {
            Some(side @ (DiffSide::Unstaged | DiffSide::Staged)) => item(
                "diff-menu-stage-file",
                if side == DiffSide::Unstaged {
                    "Stage Changes"
                } else {
                    "Unstage Changes"
                },
                false,
                "",
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                close(this, cx);
                this.diff_stage_file(id, window, cx)
            })),
            _ => disabled_because(
                "diff-menu-stage-file",
                "Stage Changes",
                "Only for working tree and index changes",
            ),
        };
        let no_selection = "Choose a change first: click one of its lines, or use Next Change";
        let stage_selected = match can.selected_side {
            Some(side) => {
                let op = if side == DiffSide::Unstaged {
                    HunkOp::Stage
                } else {
                    HunkOp::Unstage
                };
                item(
                    "diff-menu-stage-selected",
                    if side == DiffSide::Unstaged {
                        "Stage Selected Ranges"
                    } else {
                        "Unstage Selected Ranges"
                    },
                    false,
                    "",
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    close(this, cx);
                    this.diff_selected(id, op, window, cx)
                }))
            }
            None => disabled_because(
                "diff-menu-stage-selected",
                "Stage Selected Ranges",
                no_selection,
            ),
        };
        let revert_selected = match can.selected_side {
            Some(DiffSide::Unstaged) => item(
                "diff-menu-revert-selected",
                "Revert Selected Ranges",
                false,
                "",
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                close(this, cx);
                this.diff_selected(id, HunkOp::Discard, window, cx)
            })),
            _ => disabled_because(
                "diff-menu-revert-selected",
                "Revert Selected Ranges",
                no_selection,
            ),
        };
        let body = list("diff-menu")
            .child(
                item(
                    "diff-menu-whitespace",
                    "Show Leading/Trailing Whitespace Differences",
                    !ignore_whitespace,
                    "",
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    close(this, cx);
                    this.diffs.update(cx, |diffs, cx| {
                        diffs.set_ignore_whitespace(!ignore_whitespace, cx)
                    })
                }))
                .test_support(),
            )
            .child(
                submenu(
                    "diff-menu-annotations-open",
                    "File Annotations",
                    menu.sub == Some(Submenu::Annotations),
                    crate::title_menu::Side::Left,
                    annotations,
                )
                .on_click(cx.listener(open_sub(Submenu::Annotations)))
                .test_support(),
            )
            .child(
                item(
                    "diff-menu-split-right",
                    "Split Editor Right",
                    false,
                    &binding_label(crate::split::SPLIT_KEY),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    close(this, cx);
                    let tab = CenterTab::Diff(id);
                    this.split_tab(tab, coris_workspace::groups::Side::Right, window, cx);
                }))
                .test_support(),
            )
            .child(line())
            .child(
                submenu(
                    "diff-menu-view-open",
                    "Diff View",
                    menu.sub == Some(Submenu::View),
                    crate::title_menu::Side::Left,
                    view,
                )
                .on_click(cx.listener(open_sub(Submenu::View)))
                .test_support(),
            )
            .child(disabled("diff-menu-moved", "Show Moved Code Blocks").test_support())
            .child(line())
            .child(disabled("diff-menu-accessible", "Open Accessible Diff Viewer").test_support())
            .child(line())
            .child(stage_file.test_support())
            .child(stage_selected.test_support())
            .child(revert_selected.test_support())
            .child(line())
            .child(disabled("diff-menu-opened-editors", "Show Opened Editors").test_support())
            .child(line())
            .child(
                item(
                    "diff-menu-close-all",
                    "Close All",
                    false,
                    &binding_label("cmd-k w"),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    close(this, cx);
                    let group = this.groups.owner(&CenterTab::Diff(id));
                    this.close_group_tabs(group, false, window, cx);
                }))
                .test_support(),
            )
            .child(
                item(
                    "diff-menu-close-saved",
                    "Close Saved",
                    false,
                    &binding_label("cmd-k u"),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    close(this, cx);
                    let group = this.groups.owner(&CenterTab::Diff(id));
                    this.close_group_tabs(group, true, window, cx);
                }))
                .test_support(),
            )
            .child(line())
            .child(disabled("diff-menu-preview", "Enable Preview Editors").test_support())
            .child(line())
            .child(disabled("diff-menu-lock", "Lock Group").test_support())
            .child(line())
            .child(
                item("diff-menu-configure", "Configure Editors", false, "")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        close(this, cx);
                        this.open_settings(cx);
                    }))
                    .test_support(),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("diff-menu-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)))
                        .test_support(),
                )
                .child(deferred(
                    anchored().position(menu.at).child(body.test_support()),
                ))
                .into_any_element(),
        )
    }

    /// The repository, its root and the path of the file the current change
    /// is in (the first file without one).
    fn diff_file(&self, id: DiffId, cx: &App) -> Option<(Arc<dyn Repository>, PathBuf, PathBuf)> {
        let tab = self.diffs.read(cx).tab(id)?;
        let file = tab.current.map_or(0, |(file, _)| file);
        let path = match &tab.key {
            DiffKey::File { path, .. }
            | DiffKey::CommitFile { path, .. }
            | DiffKey::Compare { path, .. }
            | DiffKey::Texts { path, .. } => path.clone(),
            _ => tab.data.diffs.get(file)?.path.clone(),
        };
        Some((tab.repo.clone()?, tab.key.root().to_path_buf(), path))
    }

    fn diff_add_to_chat(&mut self, id: DiffId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.agents.read(cx).selected_id().cloned() else {
            return;
        };
        let Some(tab) = self.diffs.read(cx).tab(id) else {
            return;
        };
        let root = tab.key.root().to_path_buf();
        let paths: Vec<PathBuf> = tab.data.diffs.iter().map(|d| root.join(&d.path)).collect();
        self.agents
            .update(cx, |agents, cx| agents.attach_paths(&session, &paths, cx));
        self.select_center(CenterTab::Chat, cx);
        self.focus_center(window, cx);
    }

    fn diff_open_file(&mut self, id: DiffId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, root, path)) = self.diff_file(id, cx) {
            self.open_file(root.join(path), window, cx);
        }
    }

    /// Opens the diff of the file's previous (`step` -1) or next (+1)
    /// revision on HEAD's first-parent line.
    fn diff_revision(
        &mut self,
        id: DiffId,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.diffs.read(cx).tab(id).map(|t| t.key.clone()) else {
            return;
        };
        let Some((repo, root, path)) = self.diff_file(id, cx) else {
            return;
        };
        let name = file_name(&path);
        let read = repo.clone();
        let rel = path.clone();
        let task = cx.background_executor().spawn(async move {
            match (&key, step) {
                (DiffKey::File { .. }, -1) => match read.head_commit()? {
                    Some(head) => read.last_change(&rel, &head),
                    None => Ok(None),
                },
                (DiffKey::CommitFile { id, .. }, -1) => match read.first_parent(id)? {
                    Some(parent) => read.last_change(&rel, &parent),
                    None => Ok(None),
                },
                (DiffKey::CommitFile { id, .. }, _) => read.next_change(&rel, id),
                _ => Ok(None),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = task.await;
            this.update_in(cx, |this, window, cx| match found {
                Ok(Some(commit)) => {
                    let key = DiffKey::CommitFile {
                        root,
                        id: commit,
                        path,
                    };
                    let tab = this.diffs.update(cx, |diffs, cx| diffs.open(key, repo, cx));
                    this.select_center(CenterTab::Diff(tab), cx);
                }
                Ok(None) => {
                    let message = if step < 0 {
                        format!("{name} has no earlier revision")
                    } else {
                        format!("{name} has no later revision")
                    };
                    crate::toast::show(crate::toast::Toast::note(message), window, cx);
                }
                Err(e) => crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// The commit that last changed the first line of the current change
    /// (the first change without one), revealed in the Git Graph: as HEAD
    /// has it for working tree and index diffs, as the commit has it for a
    /// commit's file.
    fn diff_line_commit(&mut self, id: DiffId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.diffs.read(cx).tab(id) else {
            return;
        };
        let (file, hunk) = tab.current.unwrap_or((0, 0));
        let Some(h) = tab.data.diffs.get(file).and_then(|d| d.hunks.get(hunk)) else {
            return;
        };
        let (key, old_line, new_line) = (
            tab.key.clone(),
            h.old_start.saturating_sub(1) as usize,
            h.new_start.saturating_sub(1) as usize,
        );
        let Some((repo, root, path)) = self.diff_file(id, cx) else {
            return;
        };
        let Some(repo_ix) = self.git.read(cx).repos.iter().position(|b| b.root == root) else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            let (at, line): (Option<CommitId>, usize) = match &key {
                DiffKey::CommitFile { id, .. } => (Some(id.clone()), new_line),
                _ => (repo.head_commit()?, old_line),
            };
            match at {
                Some(at) => repo.line_commit(&path, &at, line),
                None => Ok(None),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = task.await;
            this.update_in(cx, |this, window, cx| match found {
                Ok(Some(commit)) => {
                    this.open_graph(repo_ix, cx);
                    let name = crate::diff_view::short(&commit).to_owned();
                    this.graph_reveal(commit, name, window, cx);
                }
                Ok(None) => {}
                Err(e) => crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Stage Changes or Unstage Changes on the tab's file.
    fn diff_stage_file(&mut self, id: DiffId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.diff_can(id, cx).and_then(|c| c.file_side) else {
            return;
        };
        let Some((_, root, path)) = self.diff_file(id, cx) else {
            return;
        };
        self.git.update(cx, |git, cx| {
            let Some(ix) = git.repos.iter().position(|b| b.root == root) else {
                return;
            };
            match side {
                DiffSide::Unstaged => git.run_stage(ix, path, window, cx),
                _ => git.run_unstage(ix, path, window, cx),
            }
        });
    }

    /// Stage, Unstage or Revert Selected Ranges: the current change.
    fn diff_selected(
        &mut self,
        id: DiffId,
        op: HunkOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.diffs.read(cx).tab(id).and_then(|t| t.current);
        if let Some((file, hunk)) = current {
            self.hunk_action(id, file, hunk, op, window, cx);
        }
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}
