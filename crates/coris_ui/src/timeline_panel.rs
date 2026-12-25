//! The Timeline view of the right sidebar (`specs/034-timeline`,
//! `Timeline.dc.html` @ `7c0beff`): the history of one file, newest first,
//! from Git commits, agent edits and local saves.
//!
//! What is listed, in which order and how each entry reads are decided in
//! `coris_workspace::timeline`; this file draws them and forwards clicks to
//! the shell (`timelining.rs`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use coris_git::{FileLog, GitRepository};
use coris_workspace::local_history::LocalHistory;
use coris_workspace::timeline::{EntryKind, Timeline, TimelineEntry, relative_time};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, InteractiveElement as _, IntoElement as _,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Role, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, anchored, deferred, div, px,
};

use crate::graph_view::menu_item;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

use crate::{Shell, sidebar};

/// The footer of the view (User Story 2, scenario 5).
pub const FOOTER: &str = "Click an entry to compare that version with the one before it. \
Right-click: Compare with File, Restore Contents, Copy Commit ID, Open Session.";

/// Rows of the list (`Timeline.dc.html`).
const ENTRY_HEIGHT: f32 = 24.;
const FILE_LINE_HEIGHT: f32 = 26.;

/// What the Timeline view holds for one window.
pub struct TimelineView {
    pub(crate) model: Timeline,
    pub(crate) history: Arc<Mutex<LocalHistory>>,
    /// The repository that holds the file, and its root (canonical).
    pub(crate) repo: Option<(Arc<GitRepository>, PathBuf)>,
    /// The commit walk, between pages; taken while a page is read.
    pub(crate) log: Option<FileLog>,
    /// Before and after of each agent edit, by session and turn.
    pub(crate) edit_texts: HashMap<(String, u32), (Option<String>, Option<String>)>,
    /// The sessions' review revisions the edits were read at.
    pub(crate) edits_seen: Vec<(String, u64)>,
    /// The workspace folder holding the file, and its directory in it.
    pub(crate) place: (String, String),
    pub(crate) selected: Option<usize>,
    /// The entry whose menu is open, and where.
    pub(crate) menu: Option<(usize, Point<Pixels>)>,
    /// The Filter popup is open, at this point.
    pub(crate) filter_menu: Option<Point<Pixels>>,
    pub(crate) scroll: ScrollHandle,
    /// Bumped on every read, so a stale result is dropped.
    pub(crate) generation: u64,
    pub(crate) reading: Option<Task<()>>,
    pub(crate) paging: Option<Task<()>>,
    /// A read again after a change, once changes settle.
    pub(crate) reread: Option<Task<()>>,
}

impl TimelineView {
    pub fn new(history: Arc<Mutex<LocalHistory>>) -> Self {
        Self {
            model: Timeline::default(),
            history,
            repo: None,
            log: None,
            edit_texts: HashMap::new(),
            edits_seen: Vec::new(),
            place: (String::new(), String::new()),
            selected: None,
            menu: None,
            filter_menu: None,
            scroll: ScrollHandle::new(),
            generation: 0,
            reading: None,
            paging: None,
            reread: None,
        }
    }
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// A 22 px icon button of the title row.
fn title_button(
    element_id: &'static str,
    label: &'static str,
    tip: &'static str,
    glyph: Codicon,
    glyph_size: f32,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(element_id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .cursor_pointer()
        .when(on, |this| this.bg(color(theme::BORDER_STRONG)))
        .hover(|style| style.bg(color(theme::BORDER_STRONG)))
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(on)
        .child(codicon(
            glyph,
            glyph_size,
            if on {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            },
        ))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

/// The mark at the start of an entry.
fn mark(entry: &TimelineEntry) -> AnyElement {
    match entry.kind {
        EntryKind::Commit(_) => div()
            .flex()
            .child(codicon(Codicon::GitCommit, 14., theme::MUTED))
            .into_any_element(),
        EntryKind::AgentEdit(_) => div()
            .w(px(14.))
            .flex()
            .justify_center()
            .child(div().size(px(8.)).rounded_full().bg(color(theme::AGENT)))
            .into_any_element(),
        EntryKind::Save(_) => div()
            .w(px(14.))
            .flex()
            .justify_center()
            .child(codicon(Codicon::CircleLarge, 10., theme::SUBTLE))
            .into_any_element(),
    }
}

fn entry_row(
    shell: &Shell,
    index: usize,
    entry: &TimelineEntry,
    now: i64,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let selected = shell.timeline.selected == Some(index);
    let title = entry.title();
    div()
        .id(id(format!("timeline-entry-{index}")))
        .relative()
        .w_full()
        .h(px(ENTRY_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_BASE))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(selected, |this| this.bg(color(theme::SELECTED)))
        .when(!selected, |this| {
            this.hover(|style| style.bg(color(theme::ELEVATED)))
        })
        .role(Role::ListItem)
        .aria_label(title.clone())
        .aria_selected(selected)
        .child(mark(entry))
        .child(
            div()
                .min_w_0()
                .flex_shrink(1.)
                .truncate()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(title),
        )
        .child(
            div()
                .min_w_0()
                .flex_shrink(100.)
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(entry.detail(&shell.timeline.place.0)),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(relative_time(entry.at, now)),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.timeline.selected = Some(index);
            this.timeline_compare(index, window, cx);
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.timeline.selected = Some(index);
                this.timeline.menu = Some((index, event.position));
                cx.notify();
            }),
        )
        .test_support()
        .into_any_element()
}

/// The view: title row, file line, entries, Load more and the footer.
pub fn render(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let view = &shell.timeline;
    let actions = vec![
        title_button(
            "timeline-pin",
            "Pin the Current Timeline",
            "Pin the Current Timeline: stop following the active editor",
            Codicon::Pin,
            14.,
            view.model.pinned(),
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.timeline_toggle_pin(cx)))
        .test_support()
        .into_any_element(),
        title_button(
            "timeline-refresh",
            "Refresh",
            "Refresh",
            Codicon::Refresh,
            14.,
            false,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.timeline_read(cx)))
        .test_support()
        .into_any_element(),
        title_button(
            "timeline-filter",
            "Filter Timeline",
            "Filter Timeline: Git History, Agent Edits, Local History",
            Codicon::Filter,
            15.,
            view.filter_menu.is_some(),
        )
        .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
            this.timeline.filter_menu = match this.timeline.filter_menu {
                Some(_) => None,
                None => Some(event.position()),
            };
            cx.notify();
        }))
        .test_support()
        .into_any_element(),
    ];
    let file_line = view.model.file().map(|file| {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (folder, dir) = &view.place;
        let muted = match (folder.is_empty(), dir.is_empty()) {
            (false, false) => format!("{folder} · {dir}"),
            (false, true) => folder.clone(),
            _ => dir.clone(),
        };
        div()
            .id("timeline-file")
            .h(px(FILE_LINE_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .pl(size(theme::SPACE_12))
            .pr(size(theme::SPACE_10))
            .text_size(theme::text(theme::TEXT_BASE))
            .whitespace_nowrap()
            .child(codicon(Codicon::File, 13., theme::MUTED))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(name),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(muted),
            )
            .test_support()
    });
    let now = crate::timelining::now_ms();
    let shown = view.model.shown();
    let mut rows: Vec<AnyElement> = shown
        .iter()
        .enumerate()
        .map(|(i, e)| entry_row(shell, i, e, now, cx))
        .collect();
    let empty = if view.model.file().is_none() {
        Some("Open a file to see its history")
    } else if shown.is_empty() && !view.model.loading() && !view.model.has_more() {
        Some("No history for this file")
    } else {
        None
    };
    if let Some(text) = empty {
        rows.push(
            div()
                .id("timeline-empty")
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_8))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(text)
                .test_support()
                .into_any_element(),
        );
    }
    if view.model.file().is_some() && view.model.has_more() && !shown.is_empty() {
        rows.push(
            div()
                .id("timeline-more")
                .h(px(FILE_LINE_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(size(theme::SPACE_12))
                .text_size(theme::text(theme::TEXT_BASE))
                .text_color(color(theme::PRIMARY))
                .cursor_pointer()
                .hover(|style| style.text_color(color(theme::LINK_HOVER)))
                .role(Role::Button)
                .aria_label("Load more")
                .child("Load more")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.timeline_load_more(cx)))
                .test_support()
                .into_any_element(),
        );
    }
    div()
        .id("timeline-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(sidebar::title_row("Timeline", actions))
        .children(file_line)
        .child(
            div()
                .id("timeline-list")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&view.scroll)
                .role(Role::List)
                .aria_label("Timeline")
                .children(rows)
                .test_support(),
        )
        .child(
            div()
                .id("timeline-footer")
                .flex_shrink_0()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_8))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .text_size(theme::text(theme::TEXT_SM))
                .line_height(theme::text(theme::TEXT_SM) * 1.45)
                .text_color(color(theme::MUTED))
                .aria_label(FOOTER)
                .child(FOOTER)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// An item of an entry's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuItem {
    CompareWithFile,
    Restore,
    CopyCommitId,
    OpenSession,
}

/// A popup over the window at `at`, closed by a click outside it.
pub(crate) fn popup(
    element_id: &'static str,
    at: Point<Pixels>,
    list: Stateful<Div>,
    close: fn(&mut Shell),
    cx: &mut Context<Shell>,
) -> AnyElement {
    let close = move |this: &mut Shell, cx: &mut Context<Shell>| {
        close(this);
        cx.notify();
    };
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id(SharedString::from(format!("{element_id}-backdrop")))
                .absolute()
                .inset_0()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| close(this, cx)),
                )
                .test_support(),
        )
        .child(deferred(anchored().position(at).child(list.test_support())))
        .into_any_element()
}

pub(crate) fn menu_list(element_id: &'static str) -> Stateful<Div> {
    div()
        .id(element_id)
        .w(size(220.))
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_POPOVER))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
}

/// The menu of an entry, and the Filter popup, over the window.
pub(crate) fn render_menu(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    if let Some(at) = shell.timeline.filter_menu {
        let filter = shell.timeline.model.filter();
        let items = [
            ("timeline-filter-git", "Git History", filter.git),
            ("timeline-filter-agent", "Agent Edits", filter.agent),
            ("timeline-filter-local", "Local History", filter.local),
        ];
        let mut list = menu_list("timeline-filter-menu");
        for (n, (element_id, label, on)) in items.into_iter().enumerate() {
            list = list.child(
                menu_item(element_id.into(), label.into(), false)
                    .gap(size(theme::SPACE_6))
                    .role(Role::MenuItem)
                    .aria_selected(on)
                    .child(div().flex_1())
                    .when(on, |this| {
                        this.child(codicon(Codicon::Check, 14., theme::FOREGROUND_BRIGHT))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let mut filter = this.timeline.model.filter();
                        let source = match n {
                            0 => &mut filter.git,
                            1 => &mut filter.agent,
                            _ => &mut filter.local,
                        };
                        *source = !*source;
                        this.timeline_set_filter(filter, cx);
                    }))
                    .test_support(),
            );
        }
        return Some(popup(
            "timeline-filter-menu",
            at,
            list,
            |this| this.timeline.filter_menu = None,
            cx,
        ));
    }
    let (index, at) = shell.timeline.menu?;
    let entry = shell.timeline.model.shown().get(index).copied()?.clone();
    let items: [(&str, &str, MenuItem, bool); 4] = [
        (
            "timeline-menu-compare-file",
            "Compare with File",
            MenuItem::CompareWithFile,
            true,
        ),
        (
            "timeline-menu-restore",
            "Restore Contents",
            MenuItem::Restore,
            true,
        ),
        (
            "timeline-menu-copy",
            "Copy Commit ID",
            MenuItem::CopyCommitId,
            entry.commit_id().is_some(),
        ),
        (
            "timeline-menu-session",
            "Open Session",
            MenuItem::OpenSession,
            entry.session().is_some(),
        ),
    ];
    let mut list = menu_list("timeline-menu");
    for (element_id, label, item, enabled) in items {
        list = list.child(
            menu_item(element_id.into(), label.into(), false)
                .map(|this| {
                    if enabled {
                        this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.timeline.menu = None;
                            this.timeline_menu_item(index, item, window, cx);
                            cx.notify();
                        }))
                    } else {
                        this.opacity(theme::DISABLED_OPACITY).cursor_default()
                    }
                })
                .test_support(),
        );
    }
    Some(popup(
        "timeline-menu",
        at,
        list,
        |this| this.timeline.menu = None,
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use coris_agent::testing::Script;
    use gpui_kit::{Entity, TestAppContext};

    use super::*;
    use crate::CenterTab;
    use crate::agent_sessions::window_tests::{agents, open_with, start, wait_idle};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::tasks_panel::tests::wait_until;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    /// A repository in `proj` where `src/orders.rs` has `commits` commits.
    fn repo_with(proj: &Path, commits: usize) {
        git(proj, &["init", "-q", "-b", "main"]);
        git(proj, &["config", "user.name", "You"]);
        git(proj, &["config", "user.email", "you@example.com"]);
        git(proj, &["config", "commit.gpgsign", "false"]);
        for i in 1..=commits {
            write(proj, "src/orders.rs", &format!("// v{i}\n"));
            git(proj, &["add", "-A"]);
            git(proj, &["commit", "-q", "-m", &format!("orders v{i}")]);
        }
    }

    fn open_file(cx: &mut TestAppContext, o: &Opened, rel: &str) {
        let (path, shell) = (o.proj().join(rel), o.shell.clone());
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
    }

    fn shown(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let view = &o.shell.read(cx).timeline;
            view.model
                .shown()
                .iter()
                .map(|e| format!("{} | {}", e.title(), e.detail(&view.place.0)))
                .collect()
        })
    }

    fn wait_entries(cx: &mut TestAppContext, o: &Opened, count: usize) {
        let shell = o.shell.clone();
        wait_until(cx, "the timeline's entries", move |cx| {
            cx.update(|cx| shell.read(cx).timeline.model.shown().len() == count)
        });
    }

    /// The title and both texts of the diff tab shown in the center.
    fn shown_diff(cx: &mut TestAppContext, o: &Opened) -> (String, Option<String>, Option<String>) {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let CenterTab::Diff(id) = shell.center else {
                panic!("no diff tab shown: {:?}", shell.center)
            };
            let tab = shell.diffs.read(cx).tab(id).unwrap();
            let DiffKey::Texts { old, new, .. } = &tab.key else {
                panic!("not a timeline diff")
            };
            (tab.label(), old.clone(), new.clone())
        })
    }

    fn state_of(
        cx: &mut TestAppContext,
        o: &Opened,
    ) -> Entity<gpui_kit::component::input::EditorState> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.editors.read(cx).docs()[0].state.clone()
        })
    }

    fn buffer(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.text(editors.docs()[0].id, cx).unwrap()
        })
    }

    fn set_buffer(cx: &mut TestAppContext, o: &Opened, text: &'static str) {
        let state = state_of(cx, o);
        with(cx, o.window, |w, cx| {
            state.update(cx, |s, cx| s.replace_all(text, w, cx))
        });
        cx.run_until_parked();
    }

    fn scroll_down(cx: &mut TestAppContext, o: &Opened) {
        with(cx, o.window, |_, cx| {
            o.shell.read(cx).timeline.scroll.scroll_to_bottom()
        });
        cx.run_until_parked();
    }

    fn save(cx: &mut TestAppContext, o: &Opened) {
        cx.update(|cx| o.shell.update(cx, |s, cx| s.save_active(cx)));
        cx.run_until_parked();
    }

    use crate::diff_view::DiffKey;

    #[gpui_kit::test]
    fn commits_are_listed_fifty_at_a_time_and_a_click_compares(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| repo_with(proj, 60));
        click(cx, o.window, "right-tab-Timeline");
        assert!(present(cx, o.window, "timeline-view"));
        assert_eq!(label(cx, o.window, "timeline-footer"), FOOTER);
        assert!(present(cx, o.window, "timeline-empty"));

        open_file(cx, &o, "src/orders.rs");
        wait_entries(cx, &o, 50);
        let rows = shown(cx, &o);
        assert_eq!(rows[0], "orders v60 | proj · You");
        assert_eq!(rows[49], "orders v11 | proj · You");
        assert!(present(cx, o.window, "timeline-entry-49"));
        assert!(present(cx, o.window, "timeline-more"));
        assert!(!present(cx, o.window, "timeline-empty"));

        scroll_down(cx, &o);
        click(cx, o.window, "timeline-more");
        wait_entries(cx, &o, 60);
        assert!(!present(cx, o.window, "timeline-more"));

        with(cx, o.window, |_, cx| {
            o.shell
                .read(cx)
                .timeline
                .scroll
                .set_offset(gpui_kit::point(px(0.), px(0.)))
        });
        click(cx, o.window, "timeline-entry-0");
        wait_until(cx, "the diff", |cx| {
            cx.update(|cx| matches!(o.shell.read(cx).center, CenterTab::Diff(_)))
        });
        let (title, old, new) = shown_diff(cx, &o);
        let tabs = cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs().len());
        click(cx, o.window, "right-tab-Timeline");
        click(cx, o.window, "timeline-entry-0");
        let again = cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs().len());
        assert_eq!(tabs, again, "the same versions reuse their tab");
        assert!(title.starts_with("orders.rs ("), "{title}");
        assert!(title.contains('\u{2194}'), "{title}");
        assert_eq!(
            (old.as_deref(), new.as_deref()),
            (Some("// v59\n"), Some("// v60\n"))
        );

        // The oldest entry has nothing on its left.
        click(cx, o.window, "right-tab-Timeline");
        scroll_down(cx, &o);
        click(cx, o.window, "timeline-entry-59");
        cx.run_until_parked();
        let (title, old, new) = shown_diff(cx, &o);
        assert!(!title.contains('\u{2194}'), "{title}");
        assert_eq!((old, new.as_deref()), (None, Some("// v1\n")));
    }

    #[gpui_kit::test]
    fn a_file_without_history_says_so(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "notes.txt", "hi\n"));
        click(cx, o.window, "right-tab-Timeline");
        open_file(cx, &o, "notes.txt");
        click(cx, o.window, "right-tab-Timeline");
        let shell = o.shell.clone();
        wait_until(cx, "the read", move |cx| {
            cx.update(|cx| shell.read(cx).timeline.reading.is_none())
        });
        assert!(present(cx, o.window, "timeline-empty"));
        assert!(shown(cx, &o).is_empty());
    }

    #[gpui_kit::test]
    fn the_menu_compares_restores_and_copies(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| repo_with(proj, 3));
        open_file(cx, &o, "src/orders.rs");
        click(cx, o.window, "right-tab-Timeline");
        wait_entries(cx, &o, 3);

        right_click(cx, o.window, "timeline-entry-2");
        assert!(present(cx, o.window, "timeline-menu"));
        // Open Session does not apply to a commit: drawn, and does nothing.
        click(cx, o.window, "timeline-menu-session");
        assert!(present(cx, o.window, "timeline-menu"));
        click(cx, o.window, "timeline-menu-copy");
        assert!(!present(cx, o.window, "timeline-menu"));
        let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
        assert_eq!(copied.len(), 40);
        let first = cx.update(|cx| {
            o.shell.read(cx).timeline.model.shown()[2]
                .commit_id()
                .unwrap()
                .to_owned()
        });
        assert_eq!(copied, first);

        // Compare with File: the buffer's unsaved text on the right.
        set_buffer(cx, &o, "// unsaved\n");
        right_click(cx, o.window, "timeline-entry-0");
        click(cx, o.window, "timeline-menu-compare-file");
        cx.run_until_parked();
        let (title, old, new) = shown_diff(cx, &o);
        assert!(title.ends_with("(Current)"), "{title}");
        assert_eq!(
            (old.as_deref(), new.as_deref()),
            (Some("// v3\n"), Some("// unsaved\n"))
        );

        // Restore Contents: the buffer only, as one edit Undo takes back.
        click(cx, o.window, "right-tab-Timeline");
        right_click(cx, o.window, "timeline-entry-2");
        click(cx, o.window, "timeline-menu-restore");
        cx.run_until_parked();
        assert_eq!(buffer(cx, &o), "// v1\n");
        let disk = std::fs::read_to_string(o.proj().join("src/orders.rs")).unwrap();
        assert_eq!(disk, "// v3\n");
        let state = state_of(cx, &o);
        with(cx, o.window, |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(state.read(cx), cx);
            w.focus(&handle, cx);
            w.dispatch_action(Box::new(gpui_kit::component::input::Undo), cx);
        });
        cx.run_until_parked();
        assert_eq!(buffer(cx, &o), "// unsaved\n");
    }

    #[gpui_kit::test]
    fn the_users_saves_are_kept_and_an_agents_write_is_not(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "notes.txt", "zero\n"));
        open_file(cx, &o, "notes.txt");
        click(cx, o.window, "right-tab-Timeline");
        set_buffer(cx, &o, "one\n");
        save(cx, &o);
        wait_entries(cx, &o, 1);
        // The same text again adds nothing.
        save(cx, &o);
        set_buffer(cx, &o, "two\n");
        save(cx, &o);
        wait_entries(cx, &o, 2);
        assert_eq!(
            shown(cx, &o),
            ["File Saved | local history", "File Saved | local history"]
        );

        // An agent writing through the buffer is not local history.
        let (editors, id) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.editors.clone(), shell.active_doc().unwrap())
        });
        with(cx, o.window, |w, cx| {
            editors.update(cx, |e, cx| e.write_through(id, "agent\n".into(), w, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(shown(cx, &o).len(), 2);

        click(cx, o.window, "timeline-entry-0");
        cx.run_until_parked();
        let (title, old, new) = shown_diff(cx, &o);
        assert!(title.contains("Saved"), "{title}");
        assert_eq!(
            (old.as_deref(), new.as_deref()),
            (Some("one\n"), Some("two\n"))
        );
    }

    #[gpui_kit::test]
    fn pin_keeps_the_file_and_the_filter_is_saved(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            repo_with(proj, 2);
            write(proj, "notes.txt", "x\n");
        });
        open_file(cx, &o, "src/orders.rs");
        click(cx, o.window, "right-tab-Timeline");
        wait_entries(cx, &o, 2);
        click(cx, o.window, "timeline-pin");
        open_file(cx, &o, "notes.txt");
        click(cx, o.window, "right-tab-Timeline");
        let file = cx.update(|cx| {
            o.shell
                .read(cx)
                .timeline
                .model
                .file()
                .map(Path::to_path_buf)
        });
        assert_eq!(file, Some(o.proj().join("src/orders.rs")));
        assert_eq!(shown(cx, &o).len(), 2);
        click(cx, o.window, "timeline-pin");
        let file = cx.update(|cx| {
            o.shell
                .read(cx)
                .timeline
                .model
                .file()
                .map(Path::to_path_buf)
        });
        assert_eq!(file, Some(o.proj().join("notes.txt")));

        click(cx, o.window, "timeline-pin");
        click(cx, o.window, "timeline-pin");
        open_file(cx, &o, "src/orders.rs");
        click(cx, o.window, "right-tab-Timeline");
        wait_entries(cx, &o, 2);
        click(cx, o.window, "timeline-filter");
        assert!(present(cx, o.window, "timeline-filter-menu"));
        click(cx, o.window, "timeline-filter-git");
        assert!(shown(cx, &o).is_empty());
        let saved = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let key = shell.workspace.key().unwrap();
            shell
                .state
                .load_layout(&key)
                .unwrap()
                .unwrap()
                .timeline_filter
        });
        assert!(!saved.git && saved.agent && saved.local);
    }

    #[gpui_kit::test]
    fn a_new_commit_shows_without_refresh(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| repo_with(proj, 1));
        open_file(cx, &o, "src/orders.rs");
        click(cx, o.window, "right-tab-Timeline");
        wait_entries(cx, &o, 1);
        write(&o.proj(), "src/orders.rs", "// v2\n");
        git(&o.proj(), &["commit", "-q", "-am", "orders v2"]);
        crate::tests::deliver(
            cx,
            o.window,
            &o.shell,
            coris_project::FsEvent::DirChanged(o.proj().join("src")),
        );
        wait_entries(cx, &o, 2);
        assert_eq!(shown(cx, &o)[0], "orders v2 | proj · You");
        // Refresh reads again too.
        click(cx, o.window, "timeline-refresh");
        wait_entries(cx, &o, 2);
    }

    #[gpui_kit::test]
    fn agent_edits_are_listed_and_open_their_session(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| write(proj, "a.rs", "a\nb\n"));
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let path = o.proj().join("a.rs");
        let agents = agents(cx, &o);
        let (p, sid) = (path.clone(), id.clone());
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                let review = &mut a.session_mut(&sid).unwrap().review;
                review.record(
                    1,
                    &p,
                    Some("a\nb\n"),
                    Some("a\nx\nb\n"),
                    coris_agent::ChangeSource::FsWrite,
                );
                review.record(
                    2,
                    &p,
                    Some("a\nx\nb\n"),
                    Some("a\nx\n"),
                    coris_agent::ChangeSource::FsWrite,
                );
                cx.notify();
            })
        });
        open_file(cx, &o, "a.rs");
        click(cx, o.window, "right-tab-Timeline");
        wait_entries(cx, &o, 2);
        let rows = shown(cx, &o);
        assert!(rows.iter().all(|r| r.starts_with("Edited by ")), "{rows:?}");
        assert!(rows.iter().any(|r| r.ends_with(" · +1")), "{rows:?}");
        assert!(rows.iter().any(|r| r.ends_with(" · −1")), "{rows:?}");

        let turn1 = rows.iter().position(|r| r.ends_with(" · +1")).unwrap();
        click(cx, o.window, &format!("timeline-entry-{turn1}"));
        cx.run_until_parked();
        let (_, old, new) = shown_diff(cx, &o);
        assert_eq!(
            (old.as_deref(), new.as_deref()),
            (Some("a\nb\n"), Some("a\nx\nb\n"))
        );

        click(cx, o.window, "right-tab-Timeline");
        right_click(cx, o.window, &format!("timeline-entry-{turn1}"));
        click(cx, o.window, "timeline-menu-copy");
        assert!(
            present(cx, o.window, "timeline-menu"),
            "Copy Commit ID is disabled"
        );
        click(cx, o.window, "timeline-menu-session");
        let (center, selected) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.center, shell.agents.read(cx).selected_id().cloned())
        });
        assert_eq!(center, CenterTab::Chat);
        assert_eq!(selected, Some(id.clone()));

        // Rejecting the whole edit marks it.
        let (p, sid) = (path.clone(), id.clone());
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                let review = &mut a.session_mut(&sid).unwrap().review;
                review.reject(2, &p, None, Some("a\nx\n")).unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(
            shown(cx, &o)
                .iter()
                .any(|r| r.ends_with(" · −1 · rejected"))
        );

        // A deleted session takes its edits with it (US3.6 as planned).
        cx.update(|cx| agents.update(cx, |a, cx| a.delete(&id, cx)));
        cx.run_until_parked();
        assert!(shown(cx, &o).is_empty());
    }
}
