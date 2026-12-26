//! Editor groups of the center column (`011-split-view` User Story 4,
//! `EditorDetails.dc.html` card 2): dragging a tab to split, the drop zones,
//! the borders between groups. Which tab is in which group is
//! `coris_workspace::groups::Groups`'.
//!
//! Files, diffs, plans and the Git Graph move between groups; Chat, Terminal,
//! Interactive Rebase and Settings stay in the main group.

use std::path::PathBuf;

use coris_workspace::groups::{Axis, MAX_GROUPS, Side};
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, DragMoveEvent, ElementId, ExternalPaths,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, relative,
};

use crate::diff_view::DiffTabInfo;
use crate::editor::TabInfo;
use crate::theme::{self, color, size};
use crate::{CenterTab, Shell, chat};

/// A tab dragged to another group or to a side of one.
#[derive(Debug, Clone)]
pub(crate) struct DraggedTab {
    pub tab: CenterTab,
    pub label: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(size(theme::SPACE_12))
            .py(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_CHIP))
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::PRIMARY))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .text_size(theme::text(theme::TEXT_TAB))
            .shadow_lg()
            .child(self.label.clone())
    }
}

/// What a group border drag carries: the group before the border.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GroupBorder(pub usize);

/// Whether `tab` can move to another group.
pub(crate) fn movable(tab: CenterTab) -> bool {
    matches!(
        tab,
        CenterTab::File(_)
            | CenterTab::Diff(_)
            | CenterTab::Graph
            | CenterTab::Merge(_)
            | CenterTab::Plan(_)
            | CenterTab::Diagram(_)
            | CenterTab::Results(_)
            | CenterTab::TaskOutput(_)
            | CenterTab::Contents(_)
    )
}

/// Lets a tab be dragged to another group.
pub(crate) fn draggable_tab(element: Stateful<Div>, tab: CenterTab, label: &str) -> Stateful<Div> {
    let drag = DraggedTab {
        tab,
        label: label.to_string().into(),
    };
    element.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
}

/// A tab bar takes a dropped tab into its group, and opens there the files
/// dropped from the system's file manager.
pub(crate) fn bar_drop(bar: Div, ix: usize, cx: &mut Context<Shell>) -> Div {
    let mut tint = color(theme::PRIMARY);
    tint.a = theme::DROP_ZONE_ALPHA;
    bar.drag_over::<DraggedTab>(move |style, _, _, _| style.bg(tint))
        .on_drop(cx.listener(move |this, drag: &DraggedTab, window, cx| {
            this.drop_tab(drag.tab, ix, None, window, cx)
        }))
        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(tint))
        .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
            this.drop_files(paths.paths(), ix, window, cx)
        }))
}

/// Over a group while a tab is dragged: its left, right and bottom 30%
/// split that way, the middle moves the tab into the group. The zone under
/// the pointer lights up and says what a drop does.
pub(crate) fn drop_zones(ix: usize, cx: &mut Context<Shell>) -> Option<AnyElement> {
    if !cx.has_active_drag() {
        return None;
    }
    let share = theme::GROUP_DROP_SHARE;
    let zones = [
        (Some(Side::Left), "left", "Drop to split left"),
        (Some(Side::Right), "right", "Drop to split right"),
        (Some(Side::Down), "down", "Drop to split down"),
        (None, "middle", "Drop to move here"),
    ];
    let mut layer = div()
        .absolute()
        .top(theme::height(theme::TAB_BAR_HEIGHT))
        .left_0()
        .right_0()
        .bottom_0();
    for (side, name, label) in zones {
        let mut tint = color(theme::PRIMARY);
        tint.a = theme::DROP_ZONE_ALPHA;
        let mut hidden = color(theme::PRIMARY);
        hidden.a = 0.;
        let zone = div()
            .id(ElementId::Name(format!("group-drop-{ix}-{name}").into()))
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .text_color(hidden)
            .border_color(hidden)
            .map(|zone| match side {
                Some(Side::Left) => zone
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(share))
                    .border_r_2(),
                Some(Side::Right) => zone
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(relative(share))
                    .border_l_2(),
                Some(Side::Down) => zone
                    .bottom_0()
                    .left(relative(share))
                    .right(relative(share))
                    .h(relative(share))
                    .border_t_2(),
                None => zone
                    .top_0()
                    .left(relative(share))
                    .right(relative(share))
                    .bottom(relative(share)),
            })
            .drag_over::<DraggedTab>(move |style, _, _, _| {
                style
                    .bg(tint)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .border_color(color(theme::PRIMARY))
            })
            .on_drop(cx.listener(move |this, drag: &DraggedTab, window, cx| {
                this.drop_tab(drag.tab, ix, side, window, cx)
            }))
            .child(label)
            .test_support();
        layer = layer.child(zone);
    }
    Some(layer.into_any_element())
}

/// The drag draws nothing under the pointer: the border itself moves.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Shell {
    /// The tab group `ix` shows.
    pub(crate) fn group_active(&self, ix: usize) -> CenterTab {
        if ix == self.groups.focused() {
            return self.center;
        }
        self.groups
            .groups()
            .get(ix)
            .and_then(|g| g.active)
            .unwrap_or(CenterTab::Chat)
    }

    /// Records that the center shows `tab`: its group takes the focus.
    pub(crate) fn groups_show(&mut self, tab: CenterTab) {
        if movable(tab) {
            self.groups.show(tab);
        } else {
            self.groups.activate(self.groups.main(), tab);
        }
    }

    /// After tabs closed: closed tabs leave their groups, empty groups go,
    /// and the center shows the focused group's tab.
    pub(crate) fn groups_follow(&mut self, cx: &mut Context<Self>) {
        let alive: Vec<CenterTab> = self
            .groups
            .groups()
            .iter()
            .flat_map(|g| g.tabs.iter().chain(g.active.iter()))
            .copied()
            .filter(|t| self.live_tab(*t, cx) == *t)
            .collect();
        self.groups.retain(|t| alive.contains(t));
        let focused = self.groups.focused();
        let owner = |tab: CenterTab| {
            if movable(tab) {
                self.groups.owner(&tab)
            } else {
                self.groups.main()
            }
        };
        let center = self.live_tab(self.center, cx);
        let center = if owner(center) == focused {
            center
        } else {
            self.groups.groups()[focused]
                .active
                .unwrap_or(CenterTab::Chat)
        };
        if center != self.center {
            self.select_center(center, cx);
        } else {
            self.groups.activate(focused, center);
        }
    }

    /// Shows `tab` where it is, focusing a file's editor.
    fn show_tab(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            CenterTab::File(id) => self.select_doc(id, window, cx),
            CenterTab::Graph => self.show_graph(window, cx),
            tab => self.select_center(tab, cx),
        }
    }

    /// A click in group `ix` focuses it.
    pub(crate) fn focus_group(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix == self.groups.focused() || ix >= self.groups.len() {
            return;
        }
        let tab = self.group_active(ix);
        self.groups.focus(ix);
        self.show_tab(tab, window, cx);
    }

    /// A tab dropped on group `ix`: on `side` a new group opens with it,
    /// else it moves into the group.
    pub(crate) fn drop_tab(
        &mut self,
        tab: CenterTab,
        ix: usize,
        side: Option<Side>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !movable(tab) {
            return;
        }
        // The focused group keeps what it shows until the move.
        self.groups.activate(self.groups.focused(), self.center);
        match side {
            Some(side) => self.groups.split(tab, ix, side),
            None => self.groups.move_to(tab, ix),
        };
        self.show_tab(tab, window, cx);
        self.save_layout(cx);
        cx.notify();
    }

    /// Files dropped on group `ix`'s tab bar open there as from the Explorer,
    /// whether or not a folder of the workspace holds them. Folders are
    /// passed over.
    fn drop_files(
        &mut self,
        paths: &[PathBuf],
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The file manager is in front until now.
        window.activate_window();
        self.focus_group(ix, window, cx);
        for path in paths.iter().filter(|path| !path.is_dir()) {
            self.open_file_preview(path.clone(), window, cx);
        }
    }

    /// Split Right, Left or Down on `tab` from its group, as a drop on that
    /// side would.
    pub(crate) fn split_tab(
        &mut self,
        tab: CenterTab,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.groups.owner(&tab);
        self.drop_tab(tab, at, Some(side), window, cx);
    }

    /// Move to Other Group: the next group, or a new one on the right.
    pub(crate) fn move_tab_to_other_group(
        &mut self,
        tab: CenterTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.groups.owner(&tab);
        match self.groups.other(at) {
            Some(to) => self.drop_tab(tab, to, None, window, cx),
            None => self.drop_tab(tab, at, Some(Side::Right), window, cx),
        }
    }

    /// "Split right" in group `ix`'s tab bar and Ctrl \: a file, diff or
    /// the Git Graph opens in a new group on the right; Chat and the rest
    /// split the Chat tab into two session panes (User Story 1).
    pub(crate) fn split_group_right(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.group_active(ix);
        if movable(tab) {
            self.drop_tab(tab, ix, Some(Side::Right), window, cx);
        } else {
            self.split_right(cx);
        }
    }

    /// The groups side by side (or one above the other), each with its tab
    /// bar, and the borders between them.
    pub(crate) fn render_groups(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let axis = self.groups.axis();
        let count = self.groups.len();
        let mut row = div()
            .id("center-groups")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(axis == Axis::Column, |row| row.flex_col())
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<GroupBorder>, _, cx| {
                    let GroupBorder(ix) = *event.drag(cx);
                    let (bounds, at) = (event.bounds, event.event.position);
                    let at = match this.groups.axis() {
                        Axis::Row => (at.x - bounds.left()) / bounds.size.width,
                        Axis::Column => (at.y - bounds.top()) / bounds.size.height,
                    };
                    this.groups.set_border(ix, at);
                    this.group_drag = true;
                    cx.notify();
                }),
            )
            .when(self.group_drag, |row| {
                row.capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                    this.group_drag = false;
                    this.save_layout(cx);
                }))
            });
        for ix in 0..count {
            let share = self.groups.groups()[ix].share;
            let group = self.render_group(ix, cx);
            let mut cell = div()
                .relative()
                .flex()
                .min_w_0()
                .min_h_0()
                .flex_basis(relative(share))
                .flex_grow(0.)
                .flex_shrink(1.)
                .capture_any_mouse_down(
                    cx.listener(move |this, _, window, cx| this.focus_group(ix, window, cx)),
                )
                .child(group);
            if ix + 1 < count {
                let handle_axis = match axis {
                    Axis::Row => gpui_kit::Axis::Horizontal,
                    Axis::Column => gpui_kit::Axis::Vertical,
                };
                cell = cell
                    .map(|cell| match axis {
                        Axis::Row => cell.border_r_1(),
                        Axis::Column => cell.border_b_1(),
                    })
                    .border_color(color(theme::BORDER))
                    .child(
                        resize_handle::<GroupBorder, NoGhost>(
                            ElementId::Name(format!("group-resize-{ix}").into()),
                            handle_axis,
                        )
                        .inside(HandleEdge::Trailing)
                        .on_drag(GroupBorder(ix), |_, _, _, cx| cx.new(|_| NoGhost)),
                    );
            }
            row = row.child(cell);
        }
        row.test_support().into_any_element()
    }

    /// Whether group `ix` shows `tab` in its tab bar.
    pub(crate) fn group_owns(&self, ix: usize, tab: CenterTab) -> bool {
        if movable(tab) {
            self.groups.owner(&tab) == ix
        } else {
            self.groups.main() == ix
        }
    }

    /// Brings the tab of `tab` into view in its group's tab bar.
    pub(crate) fn scroll_to_tab(&self, tab: CenterTab, cx: &App) {
        let ix = self.groups.owner(&tab);
        // The bar's scrolled row holds the file, then diff, merge, plan,
        // diagram, results, output and contents tabs.
        let position = self
            .file_tabs(cx)
            .iter()
            .map(|t| CenterTab::File(t.id))
            .chain(self.diff_tabs(cx).iter().map(|t| CenterTab::Diff(t.id)))
            .chain(self.merge_tabs(cx).iter().map(|t| CenterTab::Merge(t.id)))
            .chain(self.plan_tab_infos().iter().map(|t| CenterTab::Plan(t.id)))
            .chain(self.diagram_tabs.iter().map(|t| CenterTab::Diagram(t.id)))
            .chain((self.results_tabs.iter()).map(|(id, _)| CenterTab::Results(*id)))
            .chain(
                self.output_tabs(cx)
                    .iter()
                    .map(|t| CenterTab::TaskOutput(t.id)),
            )
            .chain((self.contents_tabs().iter()).map(|t| CenterTab::Contents(t.id)))
            .filter(|t| self.group_owns(ix, *t))
            .position(|t| t == tab);
        if let (Some(scroll), Some(position)) = (self.tab_scrolls.get(ix), position) {
            scroll.scroll_to_item(position);
        }
    }

    fn render_group(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let main = self.groups.groups()[ix].main;
        let active = self.group_active(ix);
        let focused = ix == self.groups.focused();
        let tabs: Vec<TabInfo> = self
            .file_tabs(cx)
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::File(t.id)))
            .collect();
        let diff_tabs: Vec<DiffTabInfo> = self
            .diff_tabs(cx)
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Diff(t.id)))
            .collect();
        let merge_tabs: Vec<crate::merge_view::MergeTabInfo> = self
            .merge_tabs(cx)
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Merge(t.id)))
            .collect();
        let plan_tabs: Vec<crate::plan_tab::PlanTabInfo> = self
            .plan_tab_infos()
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Plan(t.id)))
            .collect();
        let diagram_tabs: Vec<crate::diagram_tab::DiagramTabInfo> = self
            .diagram_tab_infos()
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Diagram(t.id)))
            .collect();
        let results_tabs: Vec<crate::results_tab::ResultsTabInfo> = self
            .results_tab_infos(cx)
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Results(t.id)))
            .collect();
        let output_tabs: Vec<crate::task_output::OutputTabInfo> = self
            .output_tabs(cx)
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::TaskOutput(t.id)))
            .collect();
        let contents_tabs: Vec<crate::folder_contents::page::ContentsTabInfo> = self
            .contents_tabs()
            .into_iter()
            .filter(|t| self.group_owns(ix, CenterTab::Contents(t.id)))
            .collect();
        let title_toolbar = match active {
            CenterTab::Merge(id) => self.merge(id).cloned().map(|m| {
                let file = {
                    let m = m.read(cx);
                    m.root.join(&m.file.path)
                };
                let agent = self.agents.read(cx).resolver_for(&file).map(|_| ());
                m.update(cx, |m, cx| m.toolbar(agent, cx))
            }),
            CenterTab::Diff(id) => self.diff_toolbar(id, cx),
            CenterTab::Diagram(id) => self.diagram_toolbar(id, cx),
            _ => None,
        };
        let content = self.tab_body(active, cx);
        let bar = chat::GroupBar {
            ix,
            main,
            active,
            focused,
            tabs: &tabs,
            diff_tabs: &diff_tabs,
            merge_tabs: &merge_tabs,
            plan_tabs: &plan_tabs,
            diagram_tabs: &diagram_tabs,
            results_tabs: &results_tabs,
            output_tabs: &output_tabs,
            contents_tabs: &contents_tabs,
            title_toolbar,
            draft: main && self.draft_shown(cx),
            graph: self.group_owns(ix, CenterTab::Graph),
            rebase: main && self.rebase.is_some(),
            settings: main && self.settings_tab,
            compare: main
                .then(|| self.compare.as_ref().map(|c| c.title.clone()))
                .flatten(),
            split: self.split.as_ref().map(|s| s.sidebar),
            scroll: &self.tab_scrolls[ix.min(MAX_GROUPS - 1)],
        };
        chat::render(bar, content, &self.terminals, &self.agents, cx)
            .test_support()
            .into_any_element()
    }

    /// What the center shows for `tab`.
    fn tab_body(&mut self, tab: CenterTab, cx: &mut Context<Self>) -> AnyElement {
        let body = self.tab_content(tab, cx);
        let Some(bar) = self.waiting_bar(tab, cx) else {
            return body;
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(body)
            .into_any_element()
    }

    fn tab_content(&mut self, tab: CenterTab, cx: &mut Context<Self>) -> AnyElement {
        let body = match tab {
            CenterTab::Rebase => self.rebase_body(),
            CenterTab::Graph => Some(self.graph_parts(cx).body),
            CenterTab::Settings => Some(self.settings_body(cx)),
            CenterTab::Compare => Some(self.compare_body(cx)),
            CenterTab::Plan(id) => Some(self.plan_body(id, cx)),
            CenterTab::Diagram(id) => Some(self.diagram_body(id, cx)),
            CenterTab::Contents(id) => Some(self.contents_body(id, cx)),
            CenterTab::Results(id) => self.results_tab(id).map(|v| v.clone().into_any_element()),
            CenterTab::Terminal => {
                let reopen = self.session_cli_reopen(cx);
                let tabs = self.settings.resolve(None).terminal.tabs_location;
                Some(crate::terminals::render(&self.terminals, tabs, reopen, cx).into_any_element())
            }
            CenterTab::Diff(id) => Some(self.diff_body(id, cx)),
            CenterTab::Merge(id) => self.merge(id).map(|m| m.clone().into_any_element()),
            CenterTab::TaskOutput(id) => self.task_output(id).map(|v| v.clone().into_any_element()),
            CenterTab::File(id) => self.file_view_of(id, cx).map(|view| {
                let shown = view.preview != Some(true) && view.picture.is_none();
                let peek = shown.then(|| self.peek_over_file(id, cx)).flatten();
                crate::editor::file_view(&view, peek, cx)
            }),
            CenterTab::Chat => self.split_body(cx),
        };
        body.unwrap_or_else(|| {
            if let Some(draft) = self.draft.clone().filter(|_| self.draft_shown(cx)) {
                return draft.into_any_element();
            }
            let selected = self.agents.read(cx).selected_id().cloned();
            chat::chat(
                self.agents.clone(),
                selected.as_ref(),
                chat::ChatKind::Main,
                cx,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use coris_workspace::Workspace;
    use coris_workspace::groups::Axis;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Context, TestAppContext, Window, point, px};

    use crate::editor::DocId;
    use crate::files::tests::{Opened, open_proj};
    use crate::git_panel::tests::{click, present, with};
    use crate::{CenterTab, Shell};

    fn files(proj: &Path) {
        for name in ["a.rs", "b.rs", "c.rs"] {
            std::fs::write(proj.join(name), format!("// {name}\n")).unwrap();
        }
    }

    fn act<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let shell = o.shell.clone();
        let out = cx
            .update_window(o.window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        out
    }

    fn open(cx: &mut TestAppContext, o: &Opened, names: &[&str]) {
        for name in names {
            let path = o.proj().join(name);
            act(cx, o, |s, w, cx| s.open_file(path, w, cx));
        }
    }

    /// The file names each group shows in its tab bar.
    fn groups(cx: &mut TestAppContext, o: &Opened) -> Vec<Vec<String>> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            (0..shell.groups.len())
                .map(|ix| {
                    shell
                        .file_tabs(cx)
                        .into_iter()
                        .filter(|t| shell.group_owns(ix, CenterTab::File(t.id)))
                        .map(|t| t.label)
                        .collect()
                })
                .collect()
        })
    }

    fn center(cx: &mut TestAppContext, o: &Opened) -> CenterTab {
        cx.update(|cx| o.shell.read(cx).center)
    }

    fn tab_menu(cx: &mut TestAppContext, o: &Opened, tab: u64, item: &str) {
        let tab = format!("center-tab-file-{tab}");
        with(cx, o.window, |w, cx| w.right_click(tab, cx));
        cx.run_until_parked();
        click(cx, o.window, item);
    }

    #[gpui_kit::test]
    fn dragging_a_tab_to_the_right_opens_a_group_its_last_tab_closes_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, files);
        open(cx, &o, &["a.rs", "b.rs"]);
        assert!(!present(cx, o.window, "center-group-1"));
        with(cx, o.window, |w, cx| {
            let from = w.find("center-tab-file-2").bounds().center();
            let area = w.find("center").bounds();
            w.drag(from, point(area.right() - px(20.), area.center().y), cx);
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "center-group-1"));
        assert_eq!(groups(cx, &o), vec![vec!["a.rs"], vec!["b.rs"]]);
        assert_eq!(center(cx, &o), CenterTab::File(DocId(2)));
        // Side by side, with equal widths, each with its tab bar.
        let (left, right) = with(cx, o.window, |w, _| {
            (w.find("center").bounds(), w.find("center-group-1").bounds())
        });
        assert!(left.right() <= right.left());
        assert!((left.size.width - right.size.width).abs() <= px(2.));
        assert!(present(cx, o.window, "split-right-1"));
        // Chat and Terminal stay in the main group.
        let chat = with(cx, o.window, |w, _| w.find("center-tab-Chat").bounds());
        assert!(chat.right() <= left.right());

        // A click in the main group focuses it.
        click(cx, o.window, "center-tab-file-1");
        assert_eq!(center(cx, &o), CenterTab::File(DocId(1)));
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.focused()), 0);

        click(cx, o.window, "close-tab-2");
        assert!(!present(cx, o.window, "center-group-1"));
        assert_eq!(groups(cx, &o), vec![vec!["a.rs"]]);
        assert_eq!(center(cx, &o), CenterTab::File(DocId(1)));
    }

    #[gpui_kit::test]
    fn files_dropped_on_a_tab_bar_open_in_its_group(cx: &mut TestAppContext) {
        use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _};
        // Onto the empty part of the bar that holds `button`.
        let drop = |cx: &mut TestAppContext, o: &Opened, button: &'static str, paths: Vec<_>| {
            with(cx, o.window, |w, cx| {
                let position = w.find(button).bounds().center() - point(px(80.), px(0.));
                let paths = ExternalPaths(paths.into());
                let entered = FileDropEvent::Entered { position, paths };
                w.dispatch_event(entered.to_platform_input(), cx);
                w.render_frame(cx);
                let submit = FileDropEvent::Submit { position };
                w.dispatch_event(submit.to_platform_input(), cx);
            });
            cx.run_until_parked();
        };
        let o = open_proj(cx, |proj| {
            files(proj);
            std::fs::write(proj.join("notes.md"), "# Notes\n").unwrap();
            std::fs::write(proj.join("c.bin"), [0u8, 159, 146, 150, 0]).unwrap();
        });
        let outside = o.dir.path().join("elsewhere");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("d.rs"), "d\n").unwrap();

        // Each file opens, one of no folder too; the folder does not.
        let dropped = vec![o.proj().join("a.rs"), outside.clone(), outside.join("d.rs")];
        drop(cx, &o, "split-right", dropped);
        assert_eq!(groups(cx, &o), vec![vec!["a.rs", "d.rs"]]);
        assert_eq!(center(cx, &o), CenterTab::File(DocId(2)));
        let folders = cx.update(|cx| o.shell.read(cx).workspace.projects.len());
        assert_eq!(folders, 1);

        // In the group whose bar it is, though another has the focus.
        act(cx, &o, |s, w, cx| {
            s.split_tab(CenterTab::File(DocId(2)), super::Side::Right, w, cx)
        });
        click(cx, o.window, "center-tab-file-1");
        drop(cx, &o, "split-right-1", vec![o.proj().join("b.rs")]);
        assert_eq!(groups(cx, &o), vec![vec!["a.rs"], vec!["d.rs", "b.rs"]]);
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.focused()), 1);

        // One that is refused leaves the tab in front as it was.
        act(cx, &o, |s, w, cx| {
            s.open_file(o.proj().join("notes.md"), w, cx)
        });
        drop(cx, &o, "split-right-1", vec![o.proj().join("c.bin")]);
        let preview = act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            s.editors.read(cx).doc(id).unwrap().preview
        });
        assert!(!preview, "still the text");
    }

    #[gpui_kit::test]
    fn the_tab_menu_splits_and_moves_and_the_groups_come_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, files);
        open(cx, &o, &["a.rs", "b.rs", "c.rs"]);
        tab_menu(cx, &o, 3, "tab-menu-split-down");
        assert_eq!(groups(cx, &o), vec![vec!["a.rs", "b.rs"], vec!["c.rs"]]);
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.axis()), Axis::Column);
        let (top, bottom) = with(cx, o.window, |w, _| {
            (w.find("center").bounds(), w.find("center-group-1").bounds())
        });
        assert!(top.bottom() <= bottom.top());

        tab_menu(cx, &o, 2, "tab-menu-move-to-other-group");
        assert_eq!(groups(cx, &o), vec![vec!["a.rs"], vec!["b.rs", "c.rs"]]);
        assert_eq!(center(cx, &o), CenterTab::File(DocId(2)));
        // The close items keep to the menu's group.
        tab_menu(cx, &o, 2, "tab-menu-close-others");
        assert_eq!(groups(cx, &o), vec![vec!["a.rs"], vec!["b.rs"]]);

        // "Split right" in the main group's bar, on a file.
        click(cx, o.window, "center-tab-file-1");
        click(cx, o.window, "split-right");
        assert_eq!(groups(cx, &o), vec![vec![], vec!["a.rs"], vec!["b.rs"]]);
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.focused()), 1);

        // Reopening the workspace brings the groups back.
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        assert_eq!(groups(cx, &o), vec![vec![], vec!["a.rs"], vec!["b.rs"]]);
        let shell = cx.update(|cx| o.shell.read(cx).groups.clone());
        assert_eq!(shell.axis(), Axis::Column);
        assert_eq!(shell.focused(), 1);
        assert!(matches!(center(cx, &o), CenterTab::File(_)));
    }

    fn text(cx: &mut TestAppContext, o: &Opened, id: u64) -> String {
        cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.text(DocId(id), cx).unwrap()
        })
    }

    fn modified(cx: &mut TestAppContext, o: &Opened, id: u64) -> bool {
        cx.update(|cx| o.shell.read(cx).editors.read(cx).is_modified(DocId(id)))
    }

    /// Types `typed` at the caret of tab `id`, after moving it to `at`.
    fn type_at(cx: &mut TestAppContext, o: &Opened, id: u64, at: (u32, u32), typed: &str) {
        let state = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.doc(DocId(id)).unwrap().state.clone()
        });
        let typed = typed.to_owned();
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| {
                let at = gpui_kit::component::input::Position::new(at.0, at.1);
                s.set_cursor_position(at, window, cx);
                s.insert(typed, window, cx)
            })
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn cursor(cx: &mut TestAppContext, o: &Opened, id: u64) -> (u32, u32) {
        cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            let p = editors
                .doc(DocId(id))
                .unwrap()
                .state
                .read(cx)
                .cursor_position();
            (p.line, p.character)
        })
    }

    #[gpui_kit::test]
    fn a_file_open_in_another_group_opens_again_in_the_focused_one(cx: &mut TestAppContext) {
        let o = open_proj(cx, files);
        open(cx, &o, &["a.rs", "b.rs", "c.rs"]);
        tab_menu(cx, &o, 3, "tab-menu-split-right");
        assert_eq!(groups(cx, &o), vec![vec!["a.rs", "b.rs"], vec!["c.rs"]]);
        // The right group has the focus; a.rs stays in the left one too.
        let path = o.proj().join("a.rs");
        act(cx, &o, |s, w, cx| s.open_file_preview(path.clone(), w, cx));
        assert_eq!(
            groups(cx, &o),
            vec![vec!["a.rs", "b.rs"], vec!["c.rs", "a.rs"]],
            "both tabs read a.rs, without a folder"
        );
        assert_eq!(center(cx, &o), CenterTab::File(DocId(4)));
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.focused()), 1);
        // Opening it again in that group shows the same tab.
        act(cx, &o, |s, w, cx| s.open_file_preview(path, w, cx));
        assert_eq!(center(cx, &o), CenterTab::File(DocId(4)));
        assert_eq!(groups(cx, &o)[1], vec!["c.rs", "a.rs"]);

        // An edit in one shows in the other, whose caret keeps its place.
        type_at(cx, &o, 1, (0, 0), "// x\n");
        type_at(cx, &o, 4, (1, 3), "!");
        assert_eq!(text(cx, &o, 1), "// x\n// !a.rs\n");
        assert_eq!(text(cx, &o, 4), text(cx, &o, 1));
        type_at(cx, &o, 1, (0, 0), "/");
        assert_eq!(cursor(cx, &o, 4), (1, 4), "the caret stays after the !");
        assert!(modified(cx, &o, 1) && modified(cx, &o, 4));
        // Saving one saves the file: both are clean.
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.save(DocId(4), cx)).unwrap()
        });
        assert!(!modified(cx, &o, 1) && !modified(cx, &o, 4));
        assert_eq!(
            std::fs::read_to_string(o.proj().join("a.rs")).unwrap(),
            "/// x\n// !a.rs\n"
        );

        // A changed tab closes without asking while the file stays open in
        // the other group.
        type_at(cx, &o, 4, (0, 0), "y");
        click(cx, o.window, "close-tab-4");
        assert!(!present(cx, o.window, "dialog-discard"));
        assert_eq!(groups(cx, &o), vec![vec!["a.rs", "b.rs"], vec!["c.rs"]]);
        assert!(modified(cx, &o, 1), "the edit is kept in the other tab");

        // Both tabs of one file come back with the workspace.
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.save(DocId(1), cx)).unwrap()
        });
        let path = o.proj().join("a.rs");
        act(cx, &o, |s, w, cx| s.open_file_preview(path, w, cx));
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        assert_eq!(
            groups(cx, &o),
            vec![vec!["a.rs", "b.rs"], vec!["c.rs", "a.rs"]]
        );
    }
}
