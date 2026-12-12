//! The Git Graph tab (`specs/005-git-graph`): a repository's history as rows
//! with lanes, the action bar for the selected commit and its diff.
//!
//! [`Graph`] owns what the tab shows (the rows read so far and the walk that
//! reads more). [`Shell`] draws it, because the diff pane is the diff view of
//! `021` and the actions run through the git panel, which owns the trust
//! check, the busy state and the error dialog.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{
    AuthorKind, CommitId, GitError, GraphRow, GraphWalker, RefLabelKind, Repository, SegmentKind,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Corners, ElementId, EventEmitter, FocusHandle,
    FontWeight, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    PathBuilder, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, UniformListScrollHandle, Window, actions, canvas, div, fill, point, px,
    uniform_list,
};

use crate::diff_view::{DiffId, DiffKey};
use crate::git_panel::{CommitOp, RepoId};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot};
use crate::{CenterTab, Shell};

actions!(graph, [ShowGraph]);

const SHOW_KEY: &str = "ctrl-shift-g";

/// Rows read at once.
pub const PAGE: usize = 200;
/// A row this close to the last loaded one starts the next page.
const NEAR_END: usize = 40;

pub fn init(cx: &mut App) {
    cx.bind_keys([gpui_kit::KeyBinding::new(
        SHOW_KEY,
        ShowGraph,
        Some(crate::editing::CONTEXT),
    )]);
}

/// Which toolbar menu is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphMenu {
    Repo,
    Filter,
}

/// The graph finished loading rows.
pub struct GraphLoaded;

impl EventEmitter<GraphLoaded> for Graph {}

type First = Result<(GraphWalker, Vec<GraphRow>, Vec<String>), GitError>;

/// What the tab shows.
pub struct Graph {
    /// The repository shown: an index of the git panel's blocks.
    pub repo: Option<RepoId>,
    /// The branch the walk is limited to; `None` shows every branch.
    pub filter: Option<String>,
    pub rows: Vec<GraphRow>,
    walker: Option<Arc<Mutex<GraphWalker>>>,
    /// Commits the walk reaches.
    pub total: usize,
    pub loading: bool,
    pub selected: Option<CommitId>,
    /// The hidden diff tab of the selection.
    pub diff: Option<DiffId>,
    pub menu: Option<GraphMenu>,
    pub error: Option<String>,
    /// Local branches, for the filter menu.
    pub branches: Vec<String>,
    source: Option<Arc<dyn Repository>>,
    generation: u64,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl Graph {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            repo: None,
            filter: None,
            rows: Vec::new(),
            walker: None,
            total: 0,
            loading: false,
            selected: None,
            diff: None,
            menu: None,
            error: None,
            branches: Vec::new(),
            source: None,
            generation: 0,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    /// Shows `repo` and reads its first page.
    pub fn open(
        &mut self,
        repo: RepoId,
        source: Arc<dyn Repository>,
        filter: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.repo = Some(repo);
        self.source = Some(source);
        self.filter = filter;
        self.menu = None;
        self.reload(cx);
    }

    /// Reads the first page again, keeping the selection when the commit is
    /// still there.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self.generation += 1;
        self.loading = true;
        self.error = None;
        let generation = self.generation;
        let filter = self.filter.clone();
        let task = cx.background_executor().spawn(async move {
            let mut walker = source.graph(filter.as_deref())?;
            let rows = walker.next_page(PAGE)?;
            let branches = source
                .branch_choices()
                .map(|all| {
                    all.into_iter()
                        .filter(|b| !b.remote)
                        .map(|b| b.name)
                        .collect()
                })
                .unwrap_or_default();
            Ok((walker, rows, branches))
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result: First = task.await;
            this.update(cx, |this, cx| this.first_page(generation, result, cx))
                .ok();
        })
        .detach();
    }

    fn first_page(&mut self, generation: u64, result: First, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        match result {
            Ok((walker, rows, branches)) => {
                self.total = walker.total();
                self.rows = rows;
                self.branches = branches;
                self.walker = Some(Arc::new(Mutex::new(walker)));
                if let Some(id) = &self.selected
                    && !self.rows.iter().any(|r| r.commit.id == *id)
                {
                    self.selected = None;
                }
            }
            Err(error) => {
                self.rows.clear();
                self.walker = None;
                self.total = 0;
                self.selected = None;
                self.error = Some(error.to_string());
            }
        }
        cx.emit(GraphLoaded);
        cx.notify();
    }

    pub fn done(&self) -> bool {
        self.rows.len() >= self.total
    }

    /// Reads the next page, unless one is being read or the walk is done.
    pub fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(walker) = self.walker.clone() else {
            return;
        };
        if self.loading || self.done() {
            return;
        }
        self.loading = true;
        let generation = self.generation;
        let task = cx.background_executor().spawn(async move {
            walker
                .lock()
                .map_err(|_| GitError::Git("the graph walk was interrupted".into()))?
                .next_page(PAGE)
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if generation != this.generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(rows) => this.rows.extend(rows),
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.rows.iter().position(|r| r.commit.id == *id)
    }

    pub fn selected_row(&self) -> Option<&GraphRow> {
        self.selected_index().map(|i| &self.rows[i])
    }
}

/// What the status bar shows on this tab.
pub struct GraphStatus {
    pub branch: String,
    /// `(ahead, behind)` of the current branch's upstream, when it has one.
    pub counts: Option<(usize, usize)>,
    pub staged: usize,
    pub changed: usize,
    pub conflicts: usize,
    pub shown: usize,
    pub total: usize,
}

/// The pieces the center column needs while the Graph tab is active.
pub struct GraphParts {
    pub body: AnyElement,
    pub toolbar: AnyElement,
}

/// The color of a lane: HEAD's chain, then the cycle.
fn lane_color(index: u8) -> u32 {
    match index {
        0 => theme::PRIMARY,
        1 => theme::AGENT,
        2 => theme::SUCCESS,
        _ => theme::PURPLE,
    }
}

/// "2 min", "1 hour", "yesterday", "2 days": the age of a commit made at
/// `time`, seen at `now` (seconds).
pub fn short_age(time: i64, now: i64) -> String {
    let seconds = (now - time).max(0);
    let plural = |n: i64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "now".into(),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..86_400 => plural(seconds / 3_600, "hour"),
        86_400..172_800 => "yesterday".into(),
        172_800..2_592_000 => plural(seconds / 86_400, "day"),
        2_592_000..31_536_000 => plural(seconds / 2_592_000, "month"),
        _ => plural(seconds / 31_536_000, "year"),
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The graph cell of a row: its lanes and its dot.
fn cell(row: &GraphRow) -> impl IntoElement {
    let segments = row.segments.clone();
    let (lane, dot_color) = (row.lane, row.color);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let top = bounds.origin.y;
            let bottom = top + bounds.size.height;
            let mid = top + bounds.size.height / 2.;
            let x = |lane: usize| {
                bounds.origin.x + px(theme::GRAPH_LANE_X + theme::GRAPH_LANE_SPACING * lane as f32)
            };
            for segment in &segments {
                let (start, end) = match segment.kind {
                    SegmentKind::Through => {
                        (point(x(segment.from), top), point(x(segment.from), bottom))
                    }
                    SegmentKind::Join => (point(x(segment.from), top), point(x(segment.to), mid)),
                    SegmentKind::Leave => {
                        (point(x(segment.from), mid), point(x(segment.to), bottom))
                    }
                };
                let mut path = PathBuilder::stroke(px(theme::GRAPH_LINE_WIDTH));
                path.move_to(start);
                if start.x == end.x {
                    path.line_to(end);
                } else {
                    let half = (start.y + end.y) / 2.;
                    path.cubic_bezier_to(end, point(start.x, half), point(end.x, half));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(lane_color(segment.color)));
                }
            }
            let centre = point(x(lane), mid);
            let disc = |radius: f32, paint: Hsla| {
                let r = px(radius);
                let mut quad = fill(
                    gpui_kit::Bounds::new(
                        point(centre.x - r, centre.y - r),
                        gpui_kit::size(r * 2., r * 2.),
                    ),
                    paint,
                );
                quad.corner_radii = Corners::all(r);
                quad
            };
            window.paint_quad(disc(
                theme::GRAPH_DOT_RADIUS + theme::GRAPH_DOT_RING,
                color(theme::BACKGROUND).into(),
            ));
            window.paint_quad(disc(
                theme::GRAPH_DOT_RADIUS,
                color(lane_color(dot_color)).into(),
            ));
        },
    )
    .w(size(theme::GRAPH_CELL_WIDTH))
    .h(size(theme::GRAPH_ROW_HEIGHT))
    .flex_shrink_0()
}

fn ref_chip(name: &str, kind: RefLabelKind, lane: u8) -> impl IntoElement {
    let tint = match kind {
        RefLabelKind::Head => theme::FOREGROUND_BRIGHT,
        RefLabelKind::Tag => theme::WARNING,
        RefLabelKind::Branch | RefLabelKind::Remote => lane_color(lane),
    };
    chip()
        .border_color(color(tint))
        .text_color(color(tint))
        .child(name.to_owned())
}

fn header_cell(text: &'static str) -> gpui_kit::Div {
    div().flex_shrink_0().child(text.to_uppercase())
}

fn render_header() -> impl IntoElement {
    div()
        .id("graph-header")
        .h(size(theme::GRAPH_HEADER_HEIGHT))
        .flex_shrink_0()
        .pl(size(theme::GRAPH_ROW_PADDING))
        .flex()
        .items_center()
        .gap(size(theme::GRAPH_ROW_PADDING))
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_GRAPH_HEADER))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(header_cell("Graph").w(size(theme::GRAPH_CELL_WIDTH)))
        .child(header_cell("Description").flex_1().min_w_0())
        .child(header_cell("Author").w(size(theme::GRAPH_AUTHOR_WIDTH)))
        .child(header_cell("Date").w(size(theme::GRAPH_DATE_WIDTH)))
        .child(header_cell("Commit").w(size(theme::GRAPH_COMMIT_WIDTH)))
        .test_support()
}

fn render_row(
    at: usize,
    row: &GraphRow,
    selected: bool,
    now: i64,
    mono: &SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = row.commit.id.clone();
    let author = match row.commit.author_kind {
        AuthorKind::You => "You".to_owned(),
        AuthorKind::Other => row.commit.author.clone(),
    };
    div()
        .id(ElementId::Name(format!("graph-row-{at}").into()))
        .h(size(theme::GRAPH_ROW_HEIGHT))
        .flex_shrink_0()
        .pl(size(theme::GRAPH_ROW_PADDING))
        .flex()
        .items_center()
        .gap(size(theme::GRAPH_ROW_PADDING))
        .cursor_pointer()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .when(selected, |this| this.bg(color(theme::SELECTED)))
        .hover(|style| style.bg(color(theme::SELECTED)))
        .child(cell(row))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .children(
                    row.refs
                        .iter()
                        .map(|label| ref_chip(&label.name, label.kind, row.color)),
                )
                .child(div().min_w_0().truncate().child(row.commit.summary.clone())),
        )
        .child(
            div()
                .w(size(theme::GRAPH_AUTHOR_WIDTH))
                .flex_shrink_0()
                .truncate()
                .child(author),
        )
        .child(
            div()
                .w(size(theme::GRAPH_DATE_WIDTH))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(short_age(row.commit.time, now)),
        )
        .child(
            div()
                .w(size(theme::GRAPH_COMMIT_WIDTH))
                .flex_shrink_0()
                .font_family(mono.clone())
                .text_color(color(theme::MUTED))
                .child(row.commit.short_id.clone()),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.graph_focus(window, cx);
            this.graph_select(Some(id.clone()), cx);
        }))
        .test_support()
        .into_any_element()
}

/// A button of the action bar; faded and inert when `enabled` is false.
fn action_button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    on_click: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let button = div()
        .id(id)
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(label);
    if enabled {
        button
            .cursor_pointer()
            .hover(|style| style.bg(color(theme::BORDER_STRONG)))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| on_click(this, window, cx)),
            )
            .test_support()
            .into_any_element()
    } else {
        button
            .opacity(theme::DISABLED_OPACITY)
            .test_support()
            .into_any_element()
    }
}

fn menu_item(id: String, label: String, active: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(ElementId::Name(id.into()))
        .h(size(theme::MENU_ITEM_HEIGHT))
        .flex_shrink_0()
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .cursor_pointer()
        .text_color(color(if active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::FOREGROUND
        }))
        .hover(|style| style.bg(color(theme::SELECTED)))
        .child(label)
}

impl Shell {
    /// The Graph tab: on the repository last shown, else the first one.
    pub(crate) fn show_graph(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.select_center(CenterTab::Graph, cx);
        let shown = self.graph.read(cx).repo;
        let count = self.git.read(cx).repos.len();
        match shown {
            Some(repo) if repo < count => {}
            _ if count > 0 => self.open_graph(0, cx),
            _ => {}
        }
    }

    /// Shows the tab on repository `repo`.
    pub(crate) fn open_graph(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        self.select_center(CenterTab::Graph, cx);
        if self.graph.read(cx).repo == Some(repo) {
            return;
        }
        self.graph_open_repo(repo, None, cx);
    }

    /// Reads the graph of `repo`, limited to `filter`.
    fn graph_open_repo(&mut self, repo: RepoId, filter: Option<String>, cx: &mut Context<Self>) {
        let Some(source) = self.git.read(cx).repos.get(repo).map(|b| b.repo.clone()) else {
            return;
        };
        if self.graph.read(cx).repo != Some(repo) {
            self.graph_select(None, cx);
        }
        self.graph
            .update(cx, |graph, cx| graph.open(repo, source, filter, cx));
    }

    /// A status read of `repo` finished: the graph follows.
    pub(crate) fn graph_status_changed(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        if self.graph.read(cx).repo == Some(repo) {
            self.graph.update(cx, |graph, cx| graph.reload(cx));
        }
    }

    fn graph_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.graph.read(cx).focus.clone();
        window.focus(&focus, cx);
    }

    /// Selects a commit and shows its changes below the action bar.
    pub(crate) fn graph_select(&mut self, id: Option<CommitId>, cx: &mut Context<Self>) {
        let (previous, repo) = {
            let graph = self.graph.read(cx);
            (graph.diff, graph.repo)
        };
        if let Some(previous) = previous {
            self.diffs.update(cx, |diffs, cx| diffs.close(previous, cx));
        }
        let block = repo.and_then(|r| {
            self.git
                .read(cx)
                .repos
                .get(r)
                .map(|b| (b.repo.clone(), b.root.clone()))
        });
        let diff = match (&id, block) {
            (Some(id), Some((source, root))) => {
                let key = DiffKey::Commit {
                    root,
                    id: id.clone(),
                };
                Some(
                    self.diffs
                        .update(cx, |diffs, cx| diffs.open(key, source, cx)),
                )
            }
            _ => None,
        };
        self.graph.update(cx, |graph, cx| {
            graph.selected = id;
            graph.diff = diff;
            cx.notify();
        });
    }

    /// The reload of the graph moved or dropped the selection.
    pub(crate) fn graph_loaded(&mut self, cx: &mut Context<Self>) {
        let (selected, has_diff) = {
            let graph = self.graph.read(cx);
            (graph.selected.clone(), graph.diff.is_some())
        };
        if selected.is_none() && has_diff {
            self.graph_select(None, cx);
        }
    }

    /// Up and Down move the selection.
    fn graph_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let down = match event.keystroke.key.as_str() {
            "down" => true,
            "up" => false,
            _ => return,
        };
        let (target, scroll) = {
            let graph = self.graph.read(cx);
            if graph.rows.is_empty() {
                return;
            }
            let at = match graph.selected_index() {
                Some(i) if down => (i + 1).min(graph.rows.len() - 1),
                Some(i) => i.saturating_sub(1),
                None => 0,
            };
            (graph.rows[at].commit.id.clone(), (graph.scroll.clone(), at))
        };
        scroll.0.scroll_to_item(scroll.1, ScrollStrategy::Nearest);
        self.graph_select(Some(target), cx);
        cx.stop_propagation();
    }

    /// Checkout, Cherry-pick or Revert of the selected commit.
    fn graph_commit_op(&mut self, kind: CommitOp, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, id) = {
            let graph = self.graph.read(cx);
            match (graph.repo, graph.selected.clone()) {
                (Some(repo), Some(id)) => (repo, id),
                _ => return,
            }
        };
        self.git
            .update(cx, |git, cx| git.run_commit_op(repo, kind, id, window, cx));
    }

    /// Branch: the picker at its name step, starting at the selected commit.
    fn graph_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, id) = {
            let graph = self.graph.read(cx);
            match (graph.repo, graph.selected.clone()) {
                (Some(repo), Some(id)) => (repo, id),
                _ => return,
            }
        };
        self.open_branch_picker_at(repo, Some(id.0), window, cx);
    }

    fn graph_toggle_menu(&mut self, menu: GraphMenu, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            graph.menu = if graph.menu == Some(menu) {
                None
            } else {
                Some(menu)
            };
            cx.notify();
        });
    }

    /// What the status bar shows while the Graph tab is active.
    pub(crate) fn graph_status(&self, cx: &App) -> Option<GraphStatus> {
        let graph = self.graph.read(cx);
        let block = self.git.read(cx).repos.get(graph.repo?)?;
        let status = block.status.as_ref()?;
        let count = |wanted| {
            status
                .changes
                .iter()
                .filter(|c| coris_git::group(c) == wanted)
                .count()
        };
        Some(GraphStatus {
            branch: status.head.label().to_owned(),
            counts: crate::git_panel::sync_counts(block).map(|(behind, ahead)| (ahead, behind)),
            staged: count(coris_git::Group::Staged),
            changed: count(coris_git::Group::Unstaged),
            conflicts: count(coris_git::Group::Merge),
            shown: graph.rows.len(),
            total: graph.total,
        })
    }

    /// The body and the toolbar of the Graph tab.
    pub(crate) fn graph_parts(&mut self, cx: &mut Context<Self>) -> GraphParts {
        let body = self.graph_body(cx);
        let toolbar = self.graph_toolbar(cx);
        GraphParts { body, toolbar }
    }

    fn graph_toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (repo, filter) = {
            let graph = self.graph.read(cx);
            (graph.repo, graph.filter.clone())
        };
        let repo_name = repo
            .and_then(|r| self.git.read(cx).repos.get(r).map(|b| b.name.clone()))
            .unwrap_or_default();
        let toolbar_chip =
            |id: &'static str, text: String, menu: GraphMenu, cx: &mut Context<Shell>| {
                chip()
                    .id(id)
                    .cursor_pointer()
                    .child(text)
                    .child("\u{25be}")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.graph_toggle_menu(menu, cx)
                    }))
                    .test_support()
            };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_8))
            .px(size(theme::SPACE_14))
            .child(toolbar_chip("graph-repo", repo_name, GraphMenu::Repo, cx))
            .child(toolbar_chip(
                "graph-filter",
                filter.unwrap_or_else(|| "All branches".to_owned()),
                GraphMenu::Filter,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_5))
                    .text_color(color(theme::MUTED))
                    .child(dot(theme::AGENT, theme::DOT_SIZE))
                    .child("Agent"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_5))
                    .text_color(color(theme::MUTED))
                    .child(dot(theme::PRIMARY, theme::DOT_SIZE))
                    .child("You"),
            )
            .into_any_element()
    }

    fn graph_menu(&mut self, menu: GraphMenu, cx: &mut Context<Self>) -> AnyElement {
        let (repo, filter, branches) = {
            let graph = self.graph.read(cx);
            (graph.repo, graph.filter.clone(), graph.branches.clone())
        };
        let mut list = div()
            .id("graph-menu")
            .occlude()
            .absolute()
            .top(size(theme::SPACE_4))
            .right(size(theme::SPACE_14))
            .min_w(size(theme::GRAPH_AUTHOR_WIDTH + theme::GRAPH_DATE_WIDTH))
            .max_h(size(theme::PICKER_LIST_HEIGHT))
            .overflow_y_scroll()
            .p(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .text_size(size(theme::TEXT_BASE));
        match menu {
            GraphMenu::Repo => {
                let names: Vec<(usize, String)> = self
                    .git
                    .read(cx)
                    .repos
                    .iter()
                    .enumerate()
                    .map(|(i, b)| (i, b.name.clone()))
                    .collect();
                for (ix, name) in names {
                    list = list.child(
                        menu_item(format!("graph-repo-{name}"), name, repo == Some(ix))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.graph_open_repo(ix, None, cx)
                            }))
                            .test_support(),
                    );
                }
            }
            GraphMenu::Filter => {
                list = list.child(
                    menu_item(
                        "graph-filter-all".into(),
                        "All branches".into(),
                        filter.is_none(),
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.graph_set_filter(None, cx)),
                    )
                    .test_support(),
                );
                for name in branches {
                    let pick = name.clone();
                    list = list.child(
                        menu_item(
                            format!("graph-filter-{name}"),
                            name.clone(),
                            filter.as_deref() == Some(name.as_str()),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.graph_set_filter(Some(pick.clone()), cx)
                        }))
                        .test_support(),
                    );
                }
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("graph-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.graph.update(cx, |graph, cx| {
                            graph.menu = None;
                            cx.notify();
                        })
                    })),
            )
            .child(list)
            .into_any_element()
    }

    fn graph_set_filter(&mut self, filter: Option<String>, cx: &mut Context<Self>) {
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.graph_open_repo(repo, filter, cx);
    }

    fn graph_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mono = Fonts::mono(cx);
        let (rows, selected, loading, error, menu, diff, repo_ready) = {
            let graph = self.graph.read(cx);
            (
                graph.rows.len(),
                graph.selected_row().cloned(),
                graph.loading,
                graph.error.clone(),
                graph.menu,
                graph.diff,
                graph.repo.is_some(),
            )
        };
        let scroll = self.graph.read(cx).scroll.clone();
        let focus = self.graph.read(cx).focus.clone();
        let selected_id = selected.as_ref().map(|r| r.commit.id.clone());
        let list = uniform_list(
            "graph-list",
            rows,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let now = now();
                let near_end = range.end + NEAR_END >= this.graph.read(cx).rows.len();
                let rendered: Vec<AnyElement> = {
                    let graph = this.graph.read(cx);
                    range
                        .clone()
                        .filter_map(|at| {
                            let row = graph.rows.get(at)?.clone();
                            let is_selected = selected_id.as_ref() == Some(&row.commit.id);
                            Some((at, row, is_selected))
                        })
                        .collect::<Vec<_>>()
                        .into_iter()
                        .map(|(at, row, is_selected)| {
                            render_row(at, &row, is_selected, now, &mono, cx)
                        })
                        .collect()
                };
                if near_end {
                    let graph = this.graph.clone();
                    cx.defer(move |cx| graph.update(cx, |graph, cx| graph.load_more(cx)));
                }
                rendered
            }),
        )
        .track_scroll(&scroll)
        .flex_1()
        .min_h_0();

        let empty = rows == 0 && !loading;
        let list_area = div()
            .id("graph-rows")
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.graph_key(event, cx)))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(empty && error.is_none() && repo_ready, |this| {
                this.child(
                    div()
                        .id("graph-empty")
                        .p(size(theme::SPACE_14))
                        .text_color(color(theme::MUTED))
                        .child("No commits yet")
                        .test_support(),
                )
            })
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .id("graph-error")
                        .p(size(theme::SPACE_14))
                        .text_color(color(theme::DANGER))
                        .child(error)
                        .test_support(),
                )
            })
            .when(rows > 0, |this| this.child(list))
            .when(loading, |this| {
                this.child(
                    div()
                        .id("graph-loading")
                        .px(size(theme::SPACE_14))
                        .py(size(theme::SPACE_6))
                        .text_color(color(theme::MUTED))
                        .child("Loading\u{2026}")
                        .test_support(),
                )
            });

        let has = selected.is_some();
        let actions = div()
            .id("graph-actions")
            .h(size(theme::ACTION_BAR_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .bg(color(theme::PANEL))
            .border_t_1()
            .border_b_1()
            .border_color(color(theme::BORDER))
            .child(div().flex_1().min_w_0().flex().flex_col().when_some(
                selected.clone(),
                |this, row| {
                    let who = match row.commit.author_kind {
                        AuthorKind::You => "You".to_owned(),
                        AuthorKind::Other => row.commit.author.clone(),
                    };
                    this.child(
                        div()
                            .id("graph-selected-message")
                            .aria_label(row.commit.summary.clone())
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(row.commit.summary.clone())
                            .test_support(),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(format!(
                                "{} \u{b7} {} \u{b7} {}",
                                row.commit.short_id,
                                who,
                                short_age(row.commit.time, now())
                            )),
                    )
                },
            ))
            .child(action_button(
                "graph-checkout",
                "Checkout",
                has,
                |this, window, cx| this.graph_commit_op(CommitOp::Checkout, window, cx),
                cx,
            ))
            .child(action_button(
                "graph-cherry-pick",
                "Cherry-pick",
                has,
                |this, window, cx| this.graph_commit_op(CommitOp::CherryPick, window, cx),
                cx,
            ))
            .child(action_button(
                "graph-revert",
                "Revert",
                has,
                |this, window, cx| this.graph_commit_op(CommitOp::Revert, window, cx),
                cx,
            ))
            .child(action_button(
                "graph-branch",
                "Branch",
                has,
                |this, window, cx| this.graph_branch(window, cx),
                cx,
            ))
            .test_support();

        let diff_pane: AnyElement = match diff {
            Some(id) if has => self.diff_body(id, cx),
            _ => div()
                .id("graph-diff-empty")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(theme::MUTED))
                .child("Select a commit to see its changes")
                .test_support()
                .into_any_element(),
        };

        let menu = menu.map(|menu| self.graph_menu(menu, cx));
        div()
            .id("graph-view")
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .child(render_header())
            .child(list_area)
            .child(actions)
            .child(div().flex_1().min_h_0().flex().flex_col().child(diff_pane))
            .children(menu)
            .test_support()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, ScrollStrategy, TestAppContext, px};

    use super::short_age;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::theme;

    #[test]
    fn ages_read_short() {
        let now = 10_000_000;
        assert_eq!(short_age(now - 10, now), "now");
        assert_eq!(short_age(now - 120, now), "2 min");
        assert_eq!(short_age(now - 3_600, now), "1 hour");
        assert_eq!(short_age(now - 5 * 3_600, now), "5 hours");
        assert_eq!(short_age(now - 100_000, now), "yesterday");
        assert_eq!(short_age(now - 2 * 86_400, now), "2 days");
        assert_eq!(short_age(now - 60 * 86_400, now), "2 months");
        assert_eq!(short_age(now + 5, now), "now");
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A repository whose own config names the committer, since the app's
    /// git calls (cherry-pick, revert) do not take `-c`.
    fn init(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(proj, &["config", key, value]);
        }
    }

    /// `main`: base (tagged), "main work", and "merge topic" over "topic work".
    fn forked(proj: &Path) {
        init(proj);
        write(proj, "f.txt", "base\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        git(proj, &["tag", "v1.0.0"]);
        git(proj, &["switch", "-q", "-c", "topic"]);
        write(proj, "t.txt", "topic\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "topic work"]);
        git(proj, &["switch", "-q", "main"]);
        write(proj, "f.txt", "base\nmain\n");
        git(proj, &["commit", "-q", "-am", "main work"]);
        git(
            proj,
            &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"],
        );
    }

    /// `main` and `topic` as the actions tests use them: "topic work" is on
    /// `topic` only.
    fn two_branches(proj: &Path) {
        init(proj);
        write(proj, "f.txt", "base\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        write(proj, "f.txt", "base\nmore\n");
        git(proj, &["commit", "-q", "-am", "second"]);
        git(proj, &["switch", "-q", "-c", "topic", "HEAD~1"]);
        write(proj, "t.txt", "topic\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "topic work"]);
        git(proj, &["switch", "-q", "main"]);
    }

    /// `count` linear commits, made with `git fast-import`.
    fn many(proj: &Path, count: u32) {
        git(proj, &["init", "-q", "-b", "main"]);
        let mut stream = String::new();
        for i in 1..=count {
            stream.push_str(&format!(
                "commit refs/heads/main\nmark :{i}\ncommitter T <test@example.com> {} +0000\ndata 2\nc\n",
                1_700_000_000 + i
            ));
            if i > 1 {
                stream.push_str(&format!("from :{}\n", i - 1));
            }
            stream.push_str("M 100644 inline f\ndata 2\nx\n\n");
        }
        let mut child = std::process::Command::new("git")
            .args(["fast-import", "--quiet"])
            .current_dir(proj)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), stream.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        git(proj, &["reset", "-q", "--hard"]);
    }

    fn open_graph(cx: &mut TestAppContext, setup: impl FnOnce(&Path)) -> Opened {
        let o = open_proj(cx, setup);
        click(cx, o.window, "center-tab-Graph");
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
        o
    }

    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<(String, Vec<String>)> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .graph
                .read(cx)
                .rows
                .iter()
                .map(|r| {
                    (
                        r.commit.summary.clone(),
                        r.refs.iter().map(|l| l.name.clone()).collect(),
                    )
                })
                .collect()
        })
    }

    fn row_of(cx: &mut TestAppContext, o: &Opened, summary: &str) -> usize {
        rows(cx, o)
            .iter()
            .position(|(s, _)| s == summary)
            .unwrap_or_else(|| panic!("no row {summary}"))
    }

    fn height(cx: &mut TestAppContext, o: &Opened, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, o.window, |w, _| w.find(id).bounds().size.height)
    }

    #[gpui_kit::test]
    fn the_tab_shows_rows_with_their_refs_in_the_designed_sizes(cx: &mut TestAppContext) {
        let o = open_graph(cx, forked);
        assert!(present(cx, o.window, "graph-view"));
        assert!(present(cx, o.window, "graph-row-0"));
        assert_eq!(
            height(cx, &o, "graph-header"),
            px(theme::GRAPH_HEADER_HEIGHT)
        );
        assert_eq!(height(cx, &o, "graph-row-0"), px(theme::GRAPH_ROW_HEIGHT));
        let all = rows(cx, &o);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].0, "merge topic");
        assert_eq!(all[0].1, ["HEAD", "main"]);
        assert!(all.iter().any(|(s, r)| s == "base" && r == &["v1.0.0"]));
        assert_eq!(
            label(cx, o.window, "status-graph-count"),
            "4 commits shown of 4"
        );
        assert_eq!(label(cx, o.window, "status-branch"), "main");
    }

    #[gpui_kit::test]
    fn the_shortcut_and_the_status_bar_show_the_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, forked);
        assert!(!present(cx, o.window, "graph-view"));
        let composer = cx.update(|cx| o.shell.read(cx).composer.clone());
        with(cx, o.window, |window, cx| {
            composer.update(cx, |composer, cx| composer.focus(window, cx))
        });
        with(cx, o.window, |window, cx| window.press("ctrl-shift-g", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "graph-view"));
        click(cx, o.window, "center-tab-Chat");
        assert!(!present(cx, o.window, "graph-view"));
        click(cx, o.window, "status-branch");
        assert!(present(cx, o.window, "graph-view"));
        click(cx, o.window, "center-tab-Chat");
        click(cx, o.window, "review-diff");
        assert!(present(cx, o.window, "graph-view"));
    }

    #[gpui_kit::test]
    fn the_git_panel_button_opens_its_repository(cx: &mut TestAppContext) {
        let o = open_proj(cx, forked);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "graph-proj");
        assert!(present(cx, o.window, "graph-row-0"));
    }

    #[gpui_kit::test]
    fn scrolling_to_the_end_loads_the_next_page(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| many(proj, 450));
        assert_eq!(rows(cx, &o).len(), 200);
        assert_eq!(
            label(cx, o.window, "status-graph-count"),
            "200 commits shown of 450"
        );
        let shell = o.shell.clone();
        cx.update(|cx| {
            let scroll = shell.read(cx).graph.read(cx).scroll.clone();
            scroll.scroll_to_item(199, ScrollStrategy::Top);
        });
        with(cx, o.window, |_, _| ());
        with(cx, o.window, |_, _| ());
        cx.run_until_parked();
        assert_eq!(rows(cx, &o).len(), 400);
        assert_eq!(
            label(cx, o.window, "status-graph-count"),
            "400 commits shown of 450"
        );
    }

    #[gpui_kit::test]
    fn a_new_commit_appears_at_the_top_after_the_status_is_read(cx: &mut TestAppContext) {
        let o = open_graph(cx, forked);
        write(&o.proj(), "n.txt", "new\n");
        git(&o.proj(), &["add", "."]);
        git(&o.proj(), &["commit", "-q", "-m", "fresh"]);
        let git_panel = cx.update(|cx| o.shell.read(cx).git.clone());
        with(cx, o.window, |window, cx| {
            git_panel.update(cx, |git, cx| git.reload_all_status(window, cx))
        });
        cx.run_until_parked();
        assert_eq!(rows(cx, &o)[0].0, "fresh");
    }

    #[gpui_kit::test]
    fn an_empty_repository_says_so(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
        });
        assert!(present(cx, o.window, "graph-empty"));
        assert!(!present(cx, o.window, "graph-row-0"));
    }

    // ---- actions ----

    fn type_in_picker(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let shell = o.shell.clone();
        let text = text.to_owned();
        with(cx, o.window, move |window, cx| {
            let query = shell
                .read(cx)
                .picker
                .as_ref()
                .unwrap()
                .read(cx)
                .query
                .clone();
            query.update(cx, |query, cx| query.set_value(text, window, cx));
        });
        cx.run_until_parked();
    }

    fn select(cx: &mut TestAppContext, o: &Opened, summary: &str) {
        let at = row_of(cx, o, summary);
        click(cx, o.window, &format!("graph-row-{at}"));
    }

    #[gpui_kit::test]
    fn selecting_a_commit_fills_the_action_bar_and_shows_its_diff(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        assert!(present(cx, o.window, "graph-diff-empty"));
        assert_eq!(
            height(cx, &o, "graph-actions"),
            px(theme::ACTION_BAR_HEIGHT)
        );
        select(cx, &o, "topic work");
        assert_eq!(label(cx, o.window, "graph-selected-message"), "topic work");
        assert!(present(cx, o.window, "diff-view"));
        assert!(present(cx, o.window, "diff-file-t.txt"));
        assert!(!present(cx, o.window, "hunk-stage-0-0"));
        assert!(!present(cx, o.window, "graph-diff-empty"));
        // The hidden tab is not in the tab bar.
        assert!(!present(cx, o.window, "center-tab-diff-0"));
    }

    #[gpui_kit::test]
    fn up_and_down_move_the_selection(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        click(cx, o.window, "graph-row-0");
        let selected = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).graph.read(cx).selected_index())
        };
        assert_eq!(selected(cx), Some(0));
        with(cx, o.window, |window, cx| window.press("down", cx));
        cx.run_until_parked();
        assert_eq!(selected(cx), Some(1));
        with(cx, o.window, |window, cx| window.press("up", cx));
        cx.run_until_parked();
        assert_eq!(selected(cx), Some(0));
    }

    #[gpui_kit::test]
    fn branch_from_a_commit_creates_and_switches(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        select(cx, &o, "base");
        click(cx, o.window, "graph-branch");
        assert!(present(cx, o.window, "branch-picker"));
        assert!(!present(cx, o.window, "branch-create"), "the name step");
        type_in_picker(cx, &o, "fix/x");
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog"), "the first write asks");
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "branch-picker"));
        let base = git(&o.proj(), &["rev-parse", "main~1"]);
        assert_eq!(git(&o.proj(), &["rev-parse", "fix/x"]), base);
        assert_eq!(git(&o.proj(), &["branch", "--show-current"]), "fix/x");
        let all = rows(cx, &o);
        assert!(
            all.iter()
                .any(|(s, r)| s == "base" && r.contains(&"fix/x".to_owned()))
        );
    }

    #[gpui_kit::test]
    fn checkout_cherry_pick_and_revert_act_on_the_selected_commit(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        let proj = o.proj();

        select(cx, &o, "base");
        click(cx, o.window, "graph-checkout");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(git(&proj, &["branch", "--show-current"]), "");
        assert_eq!(
            git(&proj, &["rev-parse", "HEAD"]),
            git(&proj, &["rev-parse", "main~1"])
        );
        assert!(
            rows(cx, &o)
                .iter()
                .any(|(s, r)| s == "base" && r.first().map(String::as_str) == Some("HEAD"))
        );

        git(&proj, &["switch", "-q", "main"]);
        let git_panel = cx.update(|cx| o.shell.read(cx).git.clone());
        with(cx, o.window, |window, cx| {
            git_panel.update(cx, |git, cx| git.reload_all_status(window, cx))
        });
        cx.run_until_parked();

        select(cx, &o, "topic work");
        click(cx, o.window, "graph-cherry-pick");
        assert_eq!(
            rows(cx, &o).len(),
            4,
            "{}",
            git(&proj, &["log", "--all", "--oneline", "--decorate"])
        );

        select(cx, &o, "second");
        click(cx, o.window, "graph-revert");
        assert!(
            rows(cx, &o)
                .iter()
                .any(|(s, r)| s.starts_with("Revert") && r.contains(&"HEAD".to_owned()))
        );
        assert_eq!(git(&proj, &["status", "--porcelain"]), "");
    }

    #[gpui_kit::test]
    fn a_conflicting_cherry_pick_opens_the_failure_dialog_and_changes_nothing(
        cx: &mut TestAppContext,
    ) {
        let o = open_graph(cx, |proj| {
            init(proj);
            write(proj, "a.txt", "base\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "base"]);
            git(proj, &["switch", "-q", "-c", "topic"]);
            write(proj, "a.txt", "topic\n");
            git(proj, &["commit", "-q", "-am", "topic edit"]);
            git(proj, &["switch", "-q", "main"]);
            write(proj, "a.txt", "main\n");
            git(proj, &["commit", "-q", "-am", "main edit"]);
        });
        let head = git(&o.proj(), &["rev-parse", "HEAD"]);
        select(cx, &o, "topic edit");
        click(cx, o.window, "graph-cherry-pick");
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "dialog"), "the failure dialog");
        assert_eq!(git(&o.proj(), &["status", "--porcelain"]), "");
        assert_eq!(git(&o.proj(), &["rev-parse", "HEAD"]), head);
    }

    // ---- selector and filter ----

    fn open_two(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, two_branches);
        let second = o.dir.path().join("proj2");
        std::fs::create_dir_all(&second).unwrap();
        git(&second, &["init", "-q", "-b", "dev"]);
        write(&second, "x.txt", "x\n");
        git(&second, &["add", "."]);
        git(&second, &["commit", "-q", "-m", "other repo"]);
        let shell = o.shell.clone();
        with(cx, o.window, |window, cx| {
            shell.update(cx, |shell, cx| shell.add_folder(second.clone(), window, cx))
        });
        cx.run_until_parked();
        click(cx, o.window, "center-tab-Graph");
        o
    }

    #[gpui_kit::test]
    fn the_repository_selector_and_the_branch_filter_choose_what_shows(cx: &mut TestAppContext) {
        let o = open_two(cx);
        assert!(rows(cx, &o).iter().any(|(s, _)| s == "second"));

        click(cx, o.window, "graph-repo");
        assert!(present(cx, o.window, "graph-repo-proj"));
        assert!(present(cx, o.window, "graph-repo-proj2"));
        click(cx, o.window, "graph-repo-proj2");
        assert_eq!(rows(cx, &o).len(), 1);
        assert_eq!(label(cx, o.window, "status-branch"), "dev");
        assert!(!present(cx, o.window, "graph-repo-proj"), "the menu closed");

        click(cx, o.window, "graph-repo");
        click(cx, o.window, "graph-repo-proj");
        click(cx, o.window, "graph-filter");
        assert!(present(cx, o.window, "graph-filter-all"));
        click(cx, o.window, "graph-filter-topic");
        let summaries: Vec<String> = rows(cx, &o).into_iter().map(|r| r.0).collect();
        assert_eq!(summaries, ["topic work", "base"]);
        click(cx, o.window, "graph-filter");
        click(cx, o.window, "graph-filter-all");
        assert_eq!(rows(cx, &o).len(), 3);
    }
}
