//! The Git Graph tab (`specs/005-git-graph`): a repository's history as rows
//! with lanes, the action bar for the selected commit and its diff.
//!
//! [`Graph`] owns what the tab shows (the rows read so far and the walk that
//! reads more). [`Shell`] draws it, because the diff pane is the diff view of
//! `021` and the actions run through the git panel, which owns the trust
//! check, the busy state and the error dialog.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{
    AuthorKind, ChangeKind, CommitId, FileDiff, GitError, GraphRow, GraphWalker, Head,
    RefLabelKind, Repository, ResetMode, SegmentKind, TreeEntry,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, ClipboardItem, Context, Corners, ElementId, Entity,
    EventEmitter, FocusHandle, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, ListAlignment, ListState, MouseButton, ParentElement as _, PathBuilder, Pixels,
    Point, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, actions, anchored, canvas, deferred, div, fill, list, point, px,
};

use crate::dialog;
use crate::diff_view::{DiffId, DiffKey};
use crate::git_panel::{CommitOp, RepoId};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, icon};
use crate::{CenterTab, Shell};
use crate::{icons, sidebar};
use gpui_kit::ScrollHandle;
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;

actions!(graph, [ShowGraph, FindInGraph]);

const SHOW_KEY: &str = "ctrl-shift-g";
/// Opens Find while the Graph tab has focus.
#[cfg(target_os = "macos")]
pub(crate) const FIND_KEY: &str = "cmd-f";
#[cfg(not(target_os = "macos"))]
pub(crate) const FIND_KEY: &str = "ctrl-f";
/// The key context of the Graph tab.
const CONTEXT: &str = "GitGraph";

/// Rows read at once.
pub const PAGE: usize = 200;
/// A row this close to the last loaded one starts the next page.
const NEAR_END: usize = 40;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new(SHOW_KEY, ShowGraph, Some(crate::editing::CONTEXT)),
        gpui_kit::KeyBinding::new(FIND_KEY, FindInGraph, Some(CONTEXT)),
    ]);
}

/// Find (`023-graph-git-operations`): the field above the table and the
/// loaded rows whose commit matches it.
pub struct Find {
    pub query: Entity<InputState>,
    /// Indices into `Graph::rows`, ascending.
    pub matches: Vec<usize>,
    /// Index into `matches`.
    pub current: Option<usize>,
    /// The commit of the current match, kept across reloads.
    current_id: Option<CommitId>,
    _changes: Subscription,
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
    /// Whether remote branches take part in the walk and show as labels.
    pub remotes: bool,
    /// The files of the details row as a tree of folders, else as a list.
    pub tree: bool,
    /// Folders of the details row that are folded, by path.
    pub folded: HashSet<String>,
    /// Where the file list of the details row is scrolled to.
    files_scroll: ScrollHandle,
    pub rows: Vec<GraphRow>,
    walker: Option<Arc<Mutex<GraphWalker>>>,
    /// Commits the walk reaches.
    pub total: usize,
    pub loading: bool,
    pub selected: Option<CommitId>,
    /// The hidden diff tab of the selection.
    pub diff: Option<DiffId>,
    pub menu: Option<GraphMenu>,
    /// The commit a right-click opened the actions menu on, and where.
    pub commit_menu: Option<(CommitId, Point<Pixels>)>,
    /// The Find bar, when open.
    pub find: Option<Find>,
    pub error: Option<String>,
    /// Local branches, for the filter menu.
    pub branches: Vec<String>,
    source: Option<Arc<dyn Repository>>,
    generation: u64,
    list: ListState,
    focus: FocusHandle,
}

impl Graph {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            repo: None,
            filter: None,
            remotes: true,
            tree: true,
            folded: HashSet::new(),
            files_scroll: ScrollHandle::new(),
            rows: Vec::new(),
            walker: None,
            total: 0,
            loading: false,
            selected: None,
            diff: None,
            menu: None,
            commit_menu: None,
            find: None,
            error: None,
            branches: Vec::new(),
            source: None,
            generation: 0,
            list: ListState::new(0, ListAlignment::Top, px(240.)),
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
        let remotes = self.remotes;
        let task = cx.background_executor().spawn(async move {
            let mut walker = source.graph(filter.as_deref(), remotes)?;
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
                self.list.reset(self.rows.len());
                self.branches = branches;
                self.walker = Some(Arc::new(Mutex::new(walker)));
                if let Some(id) = &self.selected
                    && !self.rows.iter().any(|r| r.commit.id == *id)
                {
                    self.selected = None;
                }
                self.refresh_matches(false, cx);
            }
            Err(error) => {
                self.rows.clear();
                self.walker = None;
                self.list.reset(0);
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
                    Ok(rows) => {
                        let old = this.rows.len();
                        this.rows.extend(rows);
                        this.list.splice(old..old, this.rows.len() - old);
                        this.refresh_matches(false, cx);
                    }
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

    /// Opens the Find bar, or focuses its field when it is open.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            let query = find.query.clone();
            query.update(cx, |query, cx| query.focus(window, cx));
            return;
        }
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find by message, author or hash"));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_matches(true, cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        self.find = Some(Find {
            query,
            matches: Vec::new(),
            current: None,
            current_id: None,
            _changes: changes,
        });
        cx.notify();
    }

    /// Closes the Find bar and clears its marks.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find = None;
        cx.notify();
    }

    /// Matches the loaded rows against the query again. The current match
    /// stays on its commit; else it is the first match at or after the old
    /// row. `reveal` scrolls it into view.
    fn refresh_matches(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let query = find.query.read(cx).value().to_string();
        let old_row = find.current.and_then(|c| find.matches.get(c)).copied();
        let current_id = find.current_id.clone();
        let matches: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.commit.matches(&query))
            .map(|(at, _)| at)
            .collect();
        let current = current_id
            .and_then(|id| matches.iter().position(|&at| self.rows[at].commit.id == id))
            .or_else(|| {
                let from = old_row.unwrap_or(0);
                matches.iter().position(|&at| at >= from)
            })
            .or((!matches.is_empty()).then_some(0));
        let current_row = current.map(|c| matches[c]);
        let find = self.find.as_mut().expect("checked above");
        find.matches = matches;
        find.current = current;
        find.current_id = current_row.map(|at| self.rows[at].commit.id.clone());
        if reveal && let Some(at) = current_row {
            self.list.scroll_to_reveal_item(at);
        }
        cx.notify();
    }

    /// Enter and Shift+Enter: the next or the previous match, wrapping.
    /// The selection does not change.
    pub fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        let count = find.matches.len();
        if count == 0 {
            return;
        }
        let next = match find.current {
            Some(c) if forward => (c + 1) % count,
            Some(c) => (c + count - 1) % count,
            None => 0,
        };
        find.current = Some(next);
        let at = find.matches[next];
        find.current_id = Some(self.rows[at].commit.id.clone());
        self.list.scroll_to_reveal_item(at);
        cx.notify();
    }

    /// "N of M", "N of M+" while more history can load, "No results", or
    /// nothing before a query is typed.
    pub fn find_count(&self, cx: &App) -> String {
        let Some(find) = &self.find else {
            return String::new();
        };
        if find.query.read(cx).value().trim().is_empty() {
            return String::new();
        }
        if find.matches.is_empty() {
            return if self.done() {
                "No results".into()
            } else {
                "No results yet".into()
            };
        }
        format!(
            "{} of {}{}",
            find.current.map_or(0, |c| c + 1),
            find.matches.len(),
            if self.done() { "" } else { "+" }
        )
    }

    /// How row `at` is marked by Find: `None`, a match, or the current one.
    fn find_mark(&self, at: usize) -> Option<bool> {
        let find = self.find.as_ref()?;
        let index = find.matches.binary_search(&at).ok()?;
        Some(find.current == Some(index))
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

/// The piece the center column needs while the Graph tab is active.
pub struct GraphParts {
    pub body: AnyElement,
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
        .pr(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::GRAPH_ROW_PADDING))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_GRAPH_HEADER))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(header_cell("Graph").w(size(theme::GRAPH_CELL_WIDTH)))
        .child(header_cell("Description").flex_1().min_w_0())
        .child(header_cell("Date").w(size(theme::GRAPH_DATE_WIDTH)))
        .child(header_cell("Author").w(size(theme::GRAPH_AUTHOR_WIDTH)))
        .child(header_cell("Commit").w(size(theme::GRAPH_COMMIT_WIDTH)))
        .test_support()
}

/// The author as the table shows it.
fn author_name(row: &GraphRow) -> String {
    match row.commit.author_kind {
        AuthorKind::You => "You".to_owned(),
        AuthorKind::Other => row.commit.author.clone(),
    }
}

/// "Sat Dec 12 2026 16:45:59 GMT+0700": `time` seconds since the Unix epoch,
/// shown at `offset` minutes from UTC.
pub fn full_date(time: i64, offset: i32) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let local = time + i64::from(offset) * 60;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{} {} {day:02} {year} {:02}:{:02}:{:02} GMT{}{:02}{:02}",
        DAYS[(days + 4).rem_euclid(7) as usize],
        MONTHS[(month - 1) as usize],
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60,
        if offset < 0 { '-' } else { '+' },
        offset.abs() / 60,
        offset.abs() % 60
    )
}

fn render_row(
    at: usize,
    row: &GraphRow,
    selected: bool,
    mark: Option<bool>,
    now: i64,
    mono: &SharedString,
    shell: &Entity<Shell>,
) -> AnyElement {
    let id = row.commit.id.clone();
    let menu_id = id.clone();
    let click_shell = shell.clone();
    let menu_shell = shell.clone();
    div()
        .id(ElementId::Name(format!("graph-row-{at}").into()))
        .w_full()
        .h(size(theme::GRAPH_ROW_HEIGHT))
        .flex_shrink_0()
        .overflow_hidden()
        .pl(size(theme::GRAPH_ROW_PADDING))
        .pr(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::GRAPH_ROW_PADDING))
        .cursor_pointer()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .relative()
        .when(selected, |this| this.bg(color(theme::SELECTED)))
        .when(mark.is_some(), |this| {
            this.bg(color(theme::MATCH_HIGHLIGHT))
        })
        .hover(|style| style.bg(color(theme::SELECTED)))
        .when(mark == Some(true), |this| {
            this.child(
                div()
                    .id("graph-find-current")
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(size(theme::GRAPH_FIND_MARK))
                    .bg(color(theme::PRIMARY))
                    .test_support(),
            )
        })
        .child(cell(row))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .children(
                    row.refs
                        .iter()
                        .map(|label| ref_chip(&label.name, label.kind, row.color)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(row.commit.summary.clone()),
                ),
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
                .w(size(theme::GRAPH_AUTHOR_WIDTH))
                .flex_shrink_0()
                .truncate()
                .child(author_name(row)),
        )
        .child(
            div()
                .w(size(theme::GRAPH_COMMIT_WIDTH))
                .flex_shrink_0()
                .font_family(mono.clone())
                .text_color(color(theme::MUTED))
                .child(row.commit.short_id.clone()),
        )
        .on_click(move |_: &ClickEvent, window, cx| {
            click_shell.update(cx, |this, cx| {
                this.graph_focus(window, cx);
                let open = this.graph.read(cx).selected.as_ref() == Some(&id);
                this.graph_select((!open).then(|| id.clone()), cx);
            })
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            let (id, at) = (menu_id.clone(), event.position);
            menu_shell.update(cx, |this, cx| {
                this.graph.update(cx, |graph, cx| {
                    graph.commit_menu = Some((id, at));
                    graph.menu = None;
                    cx.notify();
                })
            })
        })
        .test_support()
        .into_any_element()
}

/// The row that opens under a clicked commit: its lanes going on, the facts of
/// the commit and the files it changed.
fn render_details(
    row: &GraphRow,
    files: &[FileDiff],
    tree_view: bool,
    folded: &HashSet<String>,
    files_scroll: &ScrollHandle,
    mono: &SharedString,
    shell: &Entity<Shell>,
) -> AnyElement {
    let mut lanes: Vec<(usize, u8)> = Vec::new();
    for segment in &row.segments {
        let lane = match segment.kind {
            SegmentKind::Through => segment.from,
            SegmentKind::Leave => segment.to,
            SegmentKind::Join => continue,
        };
        if !lanes.iter().any(|(l, _)| *l == lane) {
            lanes.push((lane, segment.color));
        }
    }
    let label = |text: &'static str| {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(text)
    };
    let parents: Vec<String> = row
        .commit
        .parents
        .iter()
        .map(|p| p.0.chars().take(7).collect())
        .collect();
    let facts = div()
        .id("graph-details-facts")
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .border_l_1()
        .border_color(color(theme::BORDER))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_16))
        .py(size(theme::SPACE_12))
        .line_height(gpui_kit::relative(1.5))
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_5))
                .child(label("Commit:"))
                .child(
                    div()
                        .font_family(mono.clone())
                        .child(row.commit.id.0.clone()),
                ),
        )
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_5))
                .child(label("Parents:"))
                .child(if parents.is_empty() {
                    div()
                        .text_color(color(theme::MUTED))
                        .child("none (root commit)")
                } else {
                    div().font_family(mono.clone()).child(parents.join(", "))
                }),
        )
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_5))
                .child(label("Author:"))
                .child(author_name(row))
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(format!("<{}>", row.commit.author_email)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_5))
                .child(label("Committer:"))
                .child(row.commit.committer.clone())
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(format!("<{}>", row.commit.committer_email)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_5))
                .child(label("Date:"))
                .child(full_date(row.commit.time, row.commit.offset_minutes)),
        )
        .child(
            div()
                .mt(size(theme::SPACE_12))
                .truncate()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(row.commit.summary.clone()),
        )
        .when(!row.commit.body.is_empty(), |this| {
            this.child(
                div()
                    .mt(size(theme::SPACE_4))
                    .truncate()
                    .text_color(color(theme::MUTED))
                    .child(row.commit.body.clone()),
            )
        });

    let mut tree = div()
        .id("graph-details-files")
        .relative()
        .flex_1()
        .min_w_0()
        .track_scroll(files_scroll)
        .overflow_y_scroll()
        .border_l_1()
        .border_color(color(theme::BORDER))
        .py(size(theme::SPACE_10))
        .flex()
        .flex_col();
    let file_row = |file: &FileDiff, inset: f32, show_dir: bool| {
        let (letter, tint) = match file.status {
            ChangeKind::Added | ChangeKind::Untracked => ("A", theme::SUCCESS),
            ChangeKind::Deleted => ("D", theme::DANGER),
            ChangeKind::Conflicted => ("!", theme::WARNING),
            ChangeKind::Modified | ChangeKind::Renamed => ("M", theme::WARNING),
        };
        let name = file
            .path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let dir = file
            .path
            .parent()
            .map(|d| d.display().to_string())
            .filter(|d| !d.is_empty());
        let (open_shell, open_id, open_path) =
            (shell.clone(), row.commit.id.clone(), file.path.clone());
        div()
            .id(ElementId::Name(
                format!("graph-file-{}", file.path.display()).into(),
            ))
            .h(size(theme::TREE_ROW_HEIGHT))
            .flex_shrink_0()
            .pl(size(inset))
            .pr(size(theme::SPACE_8))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|style| style.bg(color(theme::ELEVATED)))
            .child(icons::material(icons::file_icon(&name)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(tint))
                    .child(name),
            )
            .when_some(dir.filter(|_| show_dir), |this, dir| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(dir),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_4))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("(")
                    .child(
                        div()
                            .text_color(color(theme::SUCCESS))
                            .child(format!("+{}", file.added)),
                    )
                    .child("|")
                    .child(
                        div()
                            .text_color(color(theme::DANGER))
                            .child(format!("-{}", file.removed)),
                    )
                    .child(")"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .w(size(theme::CHANGE_STATUS_WIDTH))
                    .flex_shrink_0()
                    .text_color(color(tint))
                    .child(letter),
            )
            .on_click(move |_: &ClickEvent, _, cx| {
                let (id, path) = (open_id.clone(), open_path.clone());
                open_shell.update(cx, |this, cx| this.graph_open_file(id, path, cx))
            })
            .test_support()
    };
    if tree_view {
        let paths: Vec<&std::path::Path> = files.iter().map(|f| f.path.as_path()).collect();
        // The depth of the folded folder whose rows are being skipped.
        let mut skipping: Option<u8> = None;
        for entry in coris_git::tree_layout(&paths) {
            match entry {
                TreeEntry::Dir { label, path, depth } => {
                    if skipping.is_some_and(|d| depth > d) {
                        continue;
                    }
                    skipping = None;
                    let open = !folded.contains(&path);
                    if !open {
                        skipping = Some(depth);
                    }
                    let last = label.rsplit(" / ").next().unwrap_or(&label).to_owned();
                    let (toggle_shell, key) = (shell.clone(), path.clone());
                    tree = tree.child(
                        div()
                            .id(ElementId::Name(format!("graph-dir-{path}").into()))
                            .h(size(theme::TREE_ROW_HEIGHT))
                            .flex_shrink_0()
                            .pl(size(
                                theme::GRAPH_TREE_INSET
                                    + theme::TREE_TWISTY_SIZE * f32::from(depth),
                            ))
                            .pr(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_6))
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .text_color(color(theme::FOREGROUND))
                            .hover(|style| style.bg(color(theme::ELEVATED)))
                            .child(sidebar::twisty(Some(open)))
                            .child(icons::material(icons::folder_icon(&last, open)))
                            .child(div().min_w_0().truncate().child(label))
                            .on_click(move |_: &ClickEvent, _, cx| {
                                let key = key.clone();
                                toggle_shell.update(cx, |this, cx| this.graph_toggle_dir(key, cx))
                            })
                            .test_support(),
                    );
                }
                TreeEntry::File { index, depth } => {
                    if skipping.is_some_and(|d| depth > d) {
                        continue;
                    }
                    skipping = None;
                    let inset =
                        theme::GRAPH_TREE_INSET + theme::TREE_TWISTY_SIZE * (f32::from(depth) + 1.);
                    tree = tree.child(file_row(&files[index], inset, false));
                }
            }
        }
    } else {
        let mut sorted: Vec<&FileDiff> = files.iter().collect();
        sorted.sort_by(|a, b| a.path.cmp(&b.path));
        for file in sorted {
            tree = tree.child(file_row(file, theme::GRAPH_TREE_INSET, true));
        }
    }
    let (close_shell, tree_shell, list_shell) = (shell.clone(), shell.clone(), shell.clone());
    div()
        .id("graph-details")
        .w_full()
        .h(size(theme::GRAPH_DETAILS_HEIGHT))
        .flex_shrink_0()
        .flex()
        .bg(color(theme::PANEL))
        .border_t_1()
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(size(theme::TEXT_TAB))
        .text_color(color(theme::FOREGROUND))
        .child(
            div()
                .relative()
                .w(size(theme::GRAPH_DETAILS_LANES))
                .flex_shrink_0()
                .children(lanes.into_iter().map(|(lane, tint)| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(size(
                            theme::GRAPH_ROW_PADDING
                                + theme::GRAPH_LANE_X
                                + theme::GRAPH_LANE_SPACING * lane as f32
                                - theme::GRAPH_LINE_WIDTH / 2.,
                        ))
                        .w(size(theme::GRAPH_LINE_WIDTH))
                        .bg(color(lane_color(tint)))
                })),
        )
        .child(facts.test_support())
        .child(
            // The wheel over the files moves only the files while they have
            // more to show: a div does not stop the event, and the table
            // under it would scroll at the same time.
            // The scrollbar sits on this wrapper, which does not scroll: on
            // the scrolling list itself it would move away with the files.
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .on_scroll({
                    let files_scroll = files_scroll.clone();
                    move |_, _, cx| {
                        if files_scroll.max_offset().y > px(0.) {
                            cx.stop_propagation();
                        }
                    }
                })
                .child(tree.test_support())
                .vertical_scrollbar(files_scroll),
        )
        .child(
            div()
                .w(size(theme::GRAPH_DETAILS_STRIP))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .pt(size(theme::SPACE_8))
                .gap(size(theme::SPACE_4))
                .border_l_1()
                .border_color(color(theme::BORDER))
                .child(
                    strip_button("graph-details-close", None, false)
                        .child("\u{2715}")
                        .on_click(move |_: &ClickEvent, _, cx| {
                            close_shell.update(cx, |this, cx| this.graph_select(None, cx))
                        })
                        .test_support(),
                )
                .child(
                    strip_button("graph-files-tree", Some(IconName::ListTree), tree_view)
                        .on_click(move |_: &ClickEvent, _, cx| {
                            tree_shell.update(cx, |this, cx| this.graph_files_as(true, cx))
                        })
                        .test_support(),
                )
                .child(
                    strip_button("graph-files-list", Some(IconName::List), !tree_view)
                        .on_click(move |_: &ClickEvent, _, cx| {
                            list_shell.update(cx, |this, cx| this.graph_files_as(false, cx))
                        })
                        .test_support(),
                ),
        )
        .test_support()
        .into_any_element()
}

type MenuAction = Box<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// After the fresh status read of a Hard reset: ask when it throws local
/// changes away, run it when it does not, and reset nothing when the read
/// failed.
fn confirm_hard_reset(
    status: Result<coris_git::RepoStatus, GitError>,
    run: dialog::ResetAction,
    window: &mut Window,
    cx: &mut App,
) {
    match status {
        Ok(status) => {
            let count = status.discarded_by_hard_reset();
            if count == 0 {
                run(ResetMode::Hard, window, cx);
                return;
            }
            let files = if count == 1 { "file" } else { "files" };
            dialog::destructive(
                dialog::Destructive {
                    title: format!("Discard local changes to {count} {files}?").into(),
                    names: Vec::new(),
                    consequence: "This can\u{2019}t be undone. Untracked files are kept.".into(),
                    confirm: "Reset and discard".into(),
                    on_confirm: Rc::new(move |window, cx| run(ResetMode::Hard, window, cx)),
                },
                window,
                cx,
            );
        }
        Err(error) => dialog::failure(
            dialog::Failure {
                title: "Could not read the repository".into(),
                message: "Nothing was reset.".into(),
                details: error.to_string().into(),
                next: None,
            },
            window,
            cx,
        ),
    }
}

/// A button of the strip at the right of the details row.
fn strip_button(
    id: &'static str,
    glyph: Option<IconName>,
    active: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let tint = if active { theme::PRIMARY } else { theme::MUTED };
    div()
        .id(id)
        .size(size(theme::CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .cursor_pointer()
        .text_color(color(tint))
        .hover(|style| style.bg(color(theme::SELECTED)))
        .children(glyph.map(|name| icon(name, theme::ICON_SIZE, tint)))
}

/// An entry of the commit actions menu; faded and inert when `action` is None.
fn commit_menu_item(
    id: &'static str,
    label: &'static str,
    action: Option<MenuAction>,
    shell: &Entity<Shell>,
) -> AnyElement {
    let item = menu_item(id.to_owned(), label.to_owned(), false);
    match action {
        Some(action) => {
            let shell = shell.clone();
            item.on_click(move |_: &ClickEvent, window, cx| {
                shell.update(cx, |this, cx| action(this, window, cx))
            })
            .test_support()
            .into_any_element()
        }
        None => item
            .opacity(theme::DISABLED_OPACITY)
            .cursor_default()
            .test_support()
            .into_any_element(),
    }
}

fn menu_rule() -> impl IntoElement {
    div()
        .h(px(1.))
        .my(size(theme::MENU_PADDING))
        .bg(color(theme::BORDER_STRONG))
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
            let old = graph.selected_index();
            graph.selected = id;
            graph.diff = diff;
            graph.folded.clear();
            graph.files_scroll.set_offset(point(px(0.), px(0.)));
            graph.commit_menu = None;
            for at in [old, graph.selected_index()].into_iter().flatten() {
                graph.list.splice(at..at + 1, 1);
            }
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
        let (target, list, at) = {
            let graph = self.graph.read(cx);
            if graph.rows.is_empty() {
                return;
            }
            let at = match graph.selected_index() {
                Some(i) if down => (i + 1).min(graph.rows.len() - 1),
                Some(i) => i.saturating_sub(1),
                None => 0,
            };
            (graph.rows[at].commit.id.clone(), graph.list.clone(), at)
        };
        list.scroll_to_reveal_item(at);
        self.graph_select(Some(target), cx);
        cx.stop_propagation();
    }

    /// Checkout, Cherry-pick or Revert of commit `id`.
    fn graph_commit_op(
        &mut self,
        kind: CommitOp,
        id: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.git
            .update(cx, |git, cx| git.run_commit_op(repo, kind, id, window, cx));
    }

    /// Create Branch: the picker at its name step, starting at commit `id`.
    fn graph_branch(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.open_branch_picker_at(repo, Some(id.0), window, cx);
    }

    /// Whether the shown repository's block is running a git call.
    fn graph_busy(&self, cx: &App) -> bool {
        self.graph
            .read(cx)
            .repo
            .and_then(|r| self.git.read(cx).repos.get(r).map(|b| b.busy))
            .unwrap_or(false)
    }

    /// The facts a commit dialog names: the repository, the commit's short id
    /// and summary, and the current branch ("HEAD" when detached).
    fn graph_dialog_facts(
        &self,
        id: &CommitId,
        cx: &App,
    ) -> Option<(RepoId, SharedString, SharedString, SharedString)> {
        let graph = self.graph.read(cx);
        let repo = graph.repo?;
        let row = graph.rows.iter().find(|r| r.commit.id == *id)?;
        let branch = match self
            .git
            .read(cx)
            .repos
            .get(repo)
            .and_then(|b| b.status.as_ref())
            .map(|s| &s.head)
        {
            Some(Head::Branch { name, .. }) => name.clone(),
            _ => "HEAD".to_owned(),
        };
        Some((
            repo,
            row.commit.short_id.clone().into(),
            row.commit.summary.clone().into(),
            branch.into(),
        ))
    }

    /// Add Tag: the dialog, then the write through the git panel.
    fn graph_tag(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some((repo, short_id, _, _)) = self.graph_dialog_facts(&id, cx) else {
            return;
        };
        let git = self.git.clone();
        dialog::add_tag(
            dialog::AddTag {
                short_id,
                on_add: Rc::new(move |name, message, window, cx| {
                    git.update(cx, |git, cx| {
                        git.run_commit_op(
                            repo,
                            CommitOp::Tag { name, message },
                            id.clone(),
                            window,
                            cx,
                        )
                    })
                }),
            },
            window,
            cx,
        );
    }

    /// Merge into current branch: confirm, then merge.
    fn graph_merge(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some((repo, short_id, summary, branch)) = self.graph_dialog_facts(&id, cx) else {
            return;
        };
        let git = self.git.clone();
        dialog::merge(
            dialog::Merge {
                short_id,
                branch,
                summary,
                on_merge: Rc::new(move |window, cx| {
                    git.update(cx, |git, cx| {
                        git.run_commit_op(repo, CommitOp::Merge, id.clone(), window, cx)
                    })
                }),
            },
            window,
            cx,
        );
    }

    /// Reset current branch: the mode, and for Hard over local changes a
    /// second confirmation whose count comes from a fresh status read
    /// (FR-003).
    fn graph_reset(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some((repo, short_id, _, branch)) = self.graph_dialog_facts(&id, cx) else {
            return;
        };
        let Some(source) = self.git.read(cx).repos.get(repo).map(|b| b.repo.clone()) else {
            return;
        };
        let git = self.git.clone();
        let run: dialog::ResetAction = Rc::new(move |mode, window, cx| {
            git.update(cx, |git, cx| {
                git.run_commit_op(repo, CommitOp::Reset(mode), id.clone(), window, cx)
            })
        });
        dialog::reset(
            dialog::Reset {
                short_id,
                branch,
                on_reset: Rc::new(move |mode, window, cx| {
                    if mode != ResetMode::Hard {
                        run(mode, window, cx);
                        return;
                    }
                    let source = source.clone();
                    let read = cx
                        .background_executor()
                        .spawn(async move { source.status() });
                    let run = run.clone();
                    window
                        .spawn(cx, async move |cx| {
                            let status = read.await;
                            cx.update(|window, cx| confirm_hard_reset(status, run, window, cx))
                                .ok();
                        })
                        .detach();
                }),
            },
            window,
            cx,
        );
    }

    /// Fetch from the toolbar: every remote of the shown repository.
    fn graph_fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.git
            .update(cx, |git, cx| git.run_fetch(repo, window, cx));
    }

    fn graph_open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.graph
            .update(cx, |graph, cx| graph.open_find(window, cx));
    }

    /// Escape in the Find bar: it closes and the table takes the focus.
    fn graph_close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| graph.close_find(cx));
        self.graph_focus(window, cx);
    }

    /// The Find bar between the toolbar and the header, when open.
    fn graph_find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let graph = self.graph.read(cx);
        let query = graph.find.as_ref()?.query.clone();
        let count = graph.find_count(cx);
        Some(
            div()
                .id("graph-find-bar")
                .h(size(theme::GRAPH_FIND_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .pl(size(theme::SPACE_12))
                .pr(size(theme::SPACE_10))
                .border_b_1()
                .border_color(color(theme::BORDER))
                .text_size(size(theme::TEXT_SM))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "enter" => {
                            let forward = !event.keystroke.modifiers.shift;
                            this.graph
                                .update(cx, |graph, cx| graph.find_step(forward, cx));
                        }
                        "escape" => this.graph_close_find(window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&query)
                            .id("graph-find-input")
                            .h(size(theme::DIFF_CHIP_HEIGHT)),
                    ),
                )
                .child(
                    div()
                        .id("graph-find-count")
                        .aria_label(count.clone())
                        .flex_shrink_0()
                        .text_color(color(theme::MUTED))
                        .child(count)
                        .test_support(),
                )
                .child(
                    strip_button("graph-find-prev", Some(IconName::ChevronUp), false)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.graph
                                .update(cx, |graph, cx| graph.find_step(false, cx))
                        }))
                        .test_support(),
                )
                .child(
                    strip_button("graph-find-next", Some(IconName::ChevronDown), false)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.graph.update(cx, |graph, cx| graph.find_step(true, cx))
                        }))
                        .test_support(),
                )
                .child(
                    strip_button("graph-find-close", None, false)
                        .child("\u{2715}")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.graph_close_find(window, cx)
                        }))
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        )
    }

    /// Folds or unfolds a folder of the details row.
    fn graph_toggle_dir(&mut self, path: String, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            if !graph.folded.remove(&path) {
                graph.folded.insert(path);
            }
            cx.notify();
        });
    }

    fn graph_files_as(&mut self, tree: bool, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            graph.tree = tree;
            cx.notify();
        });
    }

    /// Show Remote Branches on or off: the walk starts again.
    fn graph_toggle_remotes(&mut self, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            graph.remotes = !graph.remotes;
            graph.reload(cx);
        });
    }

    fn graph_close_menu(&mut self, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            graph.commit_menu = None;
            cx.notify();
        });
    }

    /// A click on a file of the details row: its comparison in a tab.
    fn graph_open_file(&mut self, id: CommitId, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        let Some((source, root)) = self
            .git
            .read(cx)
            .repos
            .get(repo)
            .map(|b| (b.repo.clone(), b.root.clone()))
        else {
            return;
        };
        let key = DiffKey::CommitFile { root, id, path };
        let tab = self
            .diffs
            .update(cx, |diffs, cx| diffs.open(key, source, cx));
        self.select_center(CenterTab::Diff(tab), cx);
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
        GraphParts {
            body: self.graph_body(cx),
        }
    }

    fn graph_toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (repo, filter, remotes, find_open) = {
            let graph = self.graph.read(cx);
            (
                graph.repo,
                graph.filter.clone(),
                graph.remotes,
                graph.find.is_some(),
            )
        };
        let fetching = repo
            .and_then(|r| self.git.read(cx).repos.get(r).map(|b| b.fetching))
            .unwrap_or(false);
        let repo_name = repo
            .and_then(|r| self.git.read(cx).repos.get(r).map(|b| b.name.clone()))
            .unwrap_or_default();
        let open = self.graph.read(cx).menu;
        let mut list = open.map(|menu| (menu, self.graph_menu_list(menu, cx)));
        let mut toolbar_chip =
            |id: &'static str, text: String, menu: GraphMenu, cx: &mut Context<Shell>| {
                let below = list.take_if(|(open, _)| *open == menu).map(|(_, list)| {
                    div()
                        .absolute()
                        .top(size(theme::DIFF_CHIP_HEIGHT + theme::SPACE_4))
                        .left_0()
                        .child(deferred(list))
                });
                let chip = chip()
                    .id(id)
                    .h(size(theme::DIFF_CHIP_HEIGHT))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .cursor_pointer()
                    .child(text)
                    .child(div().text_color(color(theme::MUTED)).child("\u{25be}"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.graph_toggle_menu(menu, cx)
                    }))
                    .test_support();
                div().relative().flex_shrink_0().child(chip).children(below)
            };
        let legend = |tint: u32, text: &'static str| {
            chip()
                .text_size(size(theme::TEXT_SM))
                .child(dot(tint, theme::DOT_SIZE))
                .child(text)
        };
        div()
            .id("graph-toolbar")
            .h(size(theme::GRAPH_TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .pl(size(theme::SPACE_12))
            .pr(size(theme::SPACE_10))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .text_size(size(theme::TEXT_SM))
            .child(div().text_color(color(theme::MUTED)).child("Repo:"))
            .child(toolbar_chip("graph-repo", repo_name, GraphMenu::Repo, cx))
            .child(div().w(size(theme::SPACE_6)))
            .child(div().text_color(color(theme::MUTED)).child("Branches:"))
            .child(toolbar_chip(
                "graph-filter",
                filter.unwrap_or_else(|| "Show All".to_owned()),
                GraphMenu::Filter,
                cx,
            ))
            .child(
                div()
                    .id("graph-remotes")
                    .ml(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(size(theme::GRAPH_CHECKBOX))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_CHECKBOX))
                            .border_1()
                            .border_color(color(if remotes {
                                theme::PRIMARY
                            } else {
                                theme::BORDER_STRONG
                            }))
                            .when(remotes, |this| {
                                this.bg(color(theme::PRIMARY)).child(icon(
                                    IconName::Check,
                                    theme::SPACE_10,
                                    theme::PANEL,
                                ))
                            }),
                    )
                    .child("Show Remote Branches")
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.graph_toggle_remotes(cx)),
                    )
                    .test_support(),
            )
            .child(div().flex_1())
            .child(legend(theme::AGENT, "Agent"))
            .child(legend(theme::PRIMARY, "You"))
            .child(div().w(size(theme::SPACE_4)))
            .child(
                strip_button("graph-find", Some(IconName::Search), find_open)
                    .tooltip(|window, cx| Tooltip::new("Find").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.graph_open_find(window, cx)
                    }))
                    .test_support(),
            )
            .child(
                strip_button(
                    "graph-fetch",
                    Some(if fetching {
                        IconName::LoaderCircle
                    } else {
                        IconName::Cloud
                    }),
                    fetching,
                )
                .tooltip(move |window, cx| {
                    Tooltip::new(if fetching {
                        "Fetching\u{2026}"
                    } else {
                        "Fetch from remotes"
                    })
                    .build(window, cx)
                })
                .when(!fetching, |this| {
                    this.on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.graph_fetch(window, cx)
                        }),
                    )
                })
                .test_support(),
            )
            .child(
                strip_button("graph-refresh", Some(IconName::RefreshCw), false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.graph.update(cx, |graph, cx| graph.reload(cx))
                    }))
                    .test_support(),
            )
            .into_any_element()
    }

    /// The list a toolbar chip opens, drawn under that chip.
    fn graph_menu_list(&mut self, menu: GraphMenu, cx: &mut Context<Self>) -> AnyElement {
        let (repo, filter, branches) = {
            let graph = self.graph.read(cx);
            (graph.repo, graph.filter.clone(), graph.branches.clone())
        };
        let mut list = div()
            .id("graph-menu")
            .occlude()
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
                        "Show All".into(),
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
        list.test_support().into_any_element()
    }

    /// Closes the open toolbar list on a click anywhere else in the tab.
    fn graph_menu_backdrop(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("graph-menu-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.graph.update(cx, |graph, cx| {
                    graph.menu = None;
                    cx.notify();
                })
            }))
            .test_support()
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
        let shell = cx.entity();
        let (rows, loading, error, menu, commit_menu, repo_ready, list_state) = {
            let graph = self.graph.read(cx);
            (
                graph.rows.len(),
                graph.loading,
                graph.error.clone(),
                graph.menu,
                graph.commit_menu.clone(),
                graph.repo.is_some(),
                graph.list.clone(),
            )
        };
        let focus = self.graph.read(cx).focus.clone();
        let graph = self.graph.clone();
        let diffs = self.diffs.clone();
        let table_scroll = list_state.clone();
        let rows_list = list(list_state, {
            let mono = mono.clone();
            let shell = shell.clone();
            move |at, _, cx| {
                let now = now();
                let (row, selected, mark, diff, near_end, tree_view, folded, files_scroll) = {
                    let graph = graph.read(cx);
                    let Some(row) = graph.rows.get(at).cloned() else {
                        return div().into_any_element();
                    };
                    (
                        row.clone(),
                        graph.selected.as_ref() == Some(&row.commit.id),
                        graph.find_mark(at),
                        graph.diff,
                        at + NEAR_END >= graph.rows.len(),
                        graph.tree,
                        graph.folded.clone(),
                        graph.files_scroll.clone(),
                    )
                };
                if near_end {
                    let graph = graph.clone();
                    cx.defer(move |cx| graph.update(cx, |graph, cx| graph.load_more(cx)));
                }
                let line = render_row(at, &row, selected, mark, now, &mono, &shell);
                if !selected {
                    return line;
                }
                let files: Vec<FileDiff> = diff
                    .and_then(|id| diffs.read(cx).tab(id).map(|t| t.data.diffs.clone()))
                    .unwrap_or_default();
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(line)
                    .child(render_details(
                        &row,
                        &files,
                        tree_view,
                        &folded,
                        &files_scroll,
                        &mono,
                        &shell,
                    ))
                    .into_any_element()
            }
        })
        .flex_1()
        .min_h_0();

        let empty = rows == 0 && !loading;
        let list_area = div()
            .id("graph-rows")
            .relative()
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
            .when(rows > 0, |this| this.child(rows_list))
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
            })
            .when(rows > 0, |this| this.vertical_scrollbar(&table_scroll));

        let menu = menu.map(|_| self.graph_menu_backdrop(cx));
        let commit_menu = commit_menu.map(|(id, at)| self.graph_commit_menu(id, at, &shell, cx));
        let toolbar = self.graph_toolbar(cx);
        let find_bar = self.graph_find_bar(cx);
        div()
            .id("graph-view")
            .key_context(CONTEXT)
            .on_action(
                cx.listener(|this, _: &FindInGraph, window, cx| this.graph_open_find(window, cx)),
            )
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(find_bar)
            .child(render_header())
            .child(list_area)
            .children(menu)
            .children(commit_menu)
            .test_support()
            .into_any_element()
    }

    /// The menu of a right-click on a commit. Entries the app cannot run yet
    /// are drawn faded, as the design lists them; so are the writes while the
    /// repository's block is busy.
    fn graph_commit_menu(
        &mut self,
        id: CommitId,
        at: Point<Pixels>,
        shell: &Entity<Shell>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mono = Fonts::mono(cx);
        let summary = self
            .graph
            .read(cx)
            .rows
            .iter()
            .find(|r| r.commit.id == id)
            .map(|r| r.commit.summary.clone())
            .unwrap_or_default();
        let busy = self.graph_busy(cx);
        let write = |action: MenuAction| (!busy).then_some(action);
        let op = |kind: CommitOp, id: &CommitId| {
            if busy {
                return None;
            }
            let id = id.clone();
            Some(Box::new(
                move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                    this.graph_commit_op(kind.clone(), id.clone(), window, cx)
                },
            ) as MenuAction)
        };
        let branch_id = id.clone();
        let (tag_id, merge_id, reset_id) = (id.clone(), id.clone(), id.clone());
        let hash = id.clone();
        let text = summary;
        let menu = div()
            .id("graph-commit-menu")
            .occlude()
            .w(size(theme::GRAPH_COMMIT_MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .text_size(size(theme::TEXT_BASE))
            .child(
                div()
                    .px(size(theme::SPACE_14))
                    .pt(size(theme::SPACE_4))
                    .pb(size(theme::SPACE_6))
                    .font_family(mono)
                    .text_size(size(theme::TEXT_XS))
                    .text_color(color(theme::MUTED))
                    .child(id.0.clone()),
            )
            .child(commit_menu_item(
                "graph-menu-tag",
                "Add Tag\u{2026}",
                write(Box::new(move |this, window, cx| {
                    this.graph_tag(tag_id.clone(), window, cx)
                })),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-branch",
                "Create Branch\u{2026}",
                Some(Box::new(move |this, window, cx| {
                    this.graph_branch(branch_id.clone(), window, cx)
                })),
                shell,
            ))
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-menu-checkout",
                "Checkout\u{2026}",
                op(CommitOp::Checkout, &id),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-cherry-pick",
                "Cherry Pick\u{2026}",
                op(CommitOp::CherryPick, &id),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-revert",
                "Revert\u{2026}",
                op(CommitOp::Revert, &id),
                shell,
            ))
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-menu-merge",
                "Merge into current branch\u{2026}",
                write(Box::new(move |this, window, cx| {
                    this.graph_merge(merge_id.clone(), window, cx)
                })),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-rebase",
                "Rebase current branch on this Commit\u{2026}",
                None,
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-reset",
                "Reset current branch to this Commit\u{2026}",
                write(Box::new(move |this, window, cx| {
                    this.graph_reset(reset_id.clone(), window, cx)
                })),
                shell,
            ))
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-menu-copy-hash",
                "Copy Commit Hash to Clipboard",
                Some(Box::new(move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(hash.0.clone()));
                    this.graph_close_menu(cx);
                })),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-copy-subject",
                "Copy Commit Subject to Clipboard",
                Some(Box::new(move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    this.graph_close_menu(cx);
                })),
                shell,
            ));
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("graph-commit-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.graph_close_menu(cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| this.graph_close_menu(cx)),
                    ),
            )
            .child(deferred(
                anchored().position(at).anchor(Anchor::TopLeft).child(menu),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, px};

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
            let list = shell.read(cx).graph.read(cx).list.clone();
            list.scroll_to(gpui_kit::ListOffset {
                item_ix: 199,
                offset_in_item: px(0.),
            });
        });
        for _ in 0..4 {
            with(cx, o.window, |_, _| ());
            cx.run_until_parked();
        }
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

    /// A right-click on the row of `summary` and a click on `item` of its menu.
    fn menu(cx: &mut TestAppContext, o: &Opened, summary: &str, item: &str) {
        let id = format!("graph-row-{}", row_of(cx, o, summary));
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        click(cx, o.window, item);
    }

    #[gpui_kit::test]
    fn clicking_a_commit_opens_its_details_and_its_files_open_in_a_tab(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        assert!(!present(cx, o.window, "graph-details"));
        select(cx, &o, "topic work");
        assert!(present(cx, o.window, "graph-details"));
        assert_eq!(
            height(cx, &o, "graph-details"),
            px(theme::GRAPH_DETAILS_HEIGHT)
        );
        assert!(present(cx, o.window, "graph-file-t.txt"));
        // The commit's own diff has no tab.
        assert!(!present(cx, o.window, "center-tab-diff-0"));
        click(cx, o.window, "graph-file-t.txt");
        assert!(present(cx, o.window, "diff-view"));
        assert!(!present(cx, o.window, "hunk-stage-0-0"));
        assert!(present(cx, o.window, "center-tab-diff-1"));

        click(cx, o.window, "center-tab-Graph");
        click(cx, o.window, "graph-details-close");
        assert!(!present(cx, o.window, "graph-details"));
        select(cx, &o, "topic work");
        select(cx, &o, "topic work");
        assert!(
            !present(cx, o.window, "graph-details"),
            "a second click closes"
        );
    }

    #[gpui_kit::test]
    fn the_toolbar_toggles_remote_branches_and_reads_again(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        let remotes =
            |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).graph.read(cx).remotes);
        assert!(remotes(cx));
        let before = rows(cx, &o);
        click(cx, o.window, "graph-remotes");
        assert!(!remotes(cx));
        assert_eq!(rows(cx, &o), before, "no remote here, the same rows");
        click(cx, o.window, "graph-remotes");
        assert!(remotes(cx));
        git(&o.proj(), &["commit", "-q", "--allow-empty", "-m", "late"]);
        click(cx, o.window, "graph-refresh");
        // The read runs on a background thread.
        for _ in 0..100 {
            if rows(cx, &o).iter().any(|(s, _)| s == "late") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
        }
        assert!(rows(cx, &o).iter().any(|(s, _)| s == "late"));
    }

    #[gpui_kit::test]
    fn folders_of_the_details_row_nest_join_and_fold(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            init(proj);
            write(proj, "crates/a/src/lib.rs", "1\n");
            write(proj, "crates/b/x/y/mod.rs", "2\n");
            write(proj, "crates/a/tests/t.rs", "3\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "nested"]);
        });
        select(cx, &o, "nested");
        assert!(present(cx, o.window, "graph-dir-crates"));
        assert!(present(cx, o.window, "graph-dir-crates/a"));
        assert!(present(cx, o.window, "graph-dir-crates/a/src"));
        // A chain of folders with one folder each is one row.
        assert!(present(cx, o.window, "graph-dir-crates/b/x/y"));
        assert!(!present(cx, o.window, "graph-dir-crates/b"));
        assert!(present(cx, o.window, "graph-file-crates/a/src/lib.rs"));
        click(cx, o.window, "graph-dir-crates/a");
        assert!(present(cx, o.window, "graph-dir-crates/a"));
        assert!(!present(cx, o.window, "graph-dir-crates/a/src"));
        assert!(!present(cx, o.window, "graph-file-crates/a/src/lib.rs"));
        assert!(present(cx, o.window, "graph-file-crates/b/x/y/mod.rs"));
        click(cx, o.window, "graph-dir-crates/a");
        assert!(present(cx, o.window, "graph-file-crates/a/src/lib.rs"));
    }

    #[gpui_kit::test]
    fn the_files_of_the_details_row_scroll_and_the_table_stays(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            init(proj);
            // Enough history that the table can scroll too.
            for i in 0..60 {
                write(proj, "base.txt", &format!("{i}\n"));
                git(proj, &["add", "."]);
                git(proj, &["commit", "-q", "-m", &format!("base {i}")]);
            }
            for i in 0..20 {
                write(proj, &format!("f{i:02}.txt"), "1\n");
            }
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "many"]);
        });
        select(cx, &o, "many");
        let top = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, |window, _| window.find(id).bounds().origin.y)
        };
        let (file, row) = (top(cx, "graph-file-f10.txt"), top(cx, "graph-row-1"));
        with(cx, o.window, |window, cx| {
            window.scroll(
                "graph-details-files",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-100.))),
                cx,
            )
        });
        cx.run_until_parked();
        assert!(top(cx, "graph-file-f10.txt") < file, "the files scrolled");
        assert_eq!(top(cx, "graph-row-1"), row, "the table did not");
        // Over the facts, which do not scroll, the wheel moves the table.
        with(cx, o.window, |window, cx| {
            window.scroll(
                "graph-details-facts",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-100.))),
                cx,
            )
        });
        cx.run_until_parked();
        assert!(top(cx, "graph-row-1") < row, "the table scrolled");
    }

    #[gpui_kit::test]
    fn a_toolbar_list_opens_under_its_chip(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        let bounds = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, |window, _| window.find(id).bounds())
        };
        for chip in ["graph-repo", "graph-filter"] {
            click(cx, o.window, chip);
            let (under, list) = (bounds(cx, chip), bounds(cx, "graph-menu"));
            assert_eq!(list.origin.x, under.origin.x, "{chip}");
            assert!(
                list.origin.y >= under.origin.y + under.size.height,
                "{chip}"
            );
            click(cx, o.window, "graph-menu-backdrop");
            assert!(!present(cx, o.window, "graph-menu"));
        }
    }

    #[gpui_kit::test]
    fn the_details_row_lists_its_files_as_a_tree_or_a_list(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        select(cx, &o, "topic work");
        let tree = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).graph.read(cx).tree);
        assert!(tree(cx));
        click(cx, o.window, "graph-files-list");
        assert!(!tree(cx));
        assert!(present(cx, o.window, "graph-file-t.txt"));
        click(cx, o.window, "graph-files-tree");
        assert!(tree(cx));
    }

    #[test]
    fn dates_read_in_full() {
        assert_eq!(super::full_date(0, 0), "Thu Jan 01 1970 00:00:00 GMT+0000");
        assert_eq!(
            super::full_date(1_000_000_000, 420),
            "Sun Sep 09 2001 08:46:40 GMT+0700"
        );
        assert_eq!(
            super::full_date(0, -90),
            "Wed Dec 31 1969 22:30:00 GMT-0130"
        );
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
        menu(cx, &o, "base", "graph-menu-branch");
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
    fn the_commit_menu_checks_out_cherry_picks_and_reverts(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        let proj = o.proj();

        menu(cx, &o, "base", "graph-menu-checkout");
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

        menu(cx, &o, "topic work", "graph-menu-cherry-pick");
        assert_eq!(
            rows(cx, &o).len(),
            4,
            "{}",
            git(&proj, &["log", "--all", "--oneline", "--decorate"])
        );

        menu(cx, &o, "second", "graph-menu-revert");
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
        menu(cx, &o, "topic edit", "graph-menu-cherry-pick");
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "dialog"), "the failure dialog");
        assert_eq!(git(&o.proj(), &["status", "--porcelain"]), "");
        assert_eq!(git(&o.proj(), &["rev-parse", "HEAD"]), head);
    }

    // ---- tag, merge, reset, fetch, find (023) ----

    /// `main`: base, "main changes a" (a.txt = y). From base: `topic` ("topic
    /// work", adds t.txt) and `clash` ("clash on a", a.txt = x).
    fn operations(proj: &Path) {
        init(proj);
        write(proj, "a.txt", "a\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        git(proj, &["switch", "-q", "-c", "topic"]);
        write(proj, "t.txt", "t\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "topic work"]);
        git(proj, &["switch", "-q", "-c", "clash", "main"]);
        write(proj, "a.txt", "x\n");
        git(proj, &["commit", "-q", "-am", "clash on a"]);
        git(proj, &["switch", "-q", "main"]);
        write(proj, "a.txt", "y\n");
        git(proj, &["commit", "-q", "-am", "main changes a"]);
    }

    fn type_text(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let text = text.to_owned();
        with(cx, o.window, move |window, cx| window.input(&text, cx));
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |window, cx| window.press(&key, cx));
        cx.run_until_parked();
    }

    /// Answers the trust dialog that the first write in the test folder opens.
    fn trust(cx: &mut TestAppContext, o: &Opened) {
        assert!(present(cx, o.window, "dialog"), "the first write asks");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
    }

    fn block<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut crate::git_panel::RepoBlock) -> R,
    ) -> R {
        let git = cx.update(|cx| o.shell.read(cx).git.clone());
        cx.update(|cx| git.update(cx, |git, _| f(&mut git.repos[0])))
    }

    #[gpui_kit::test]
    fn add_tag_checks_the_name_and_tags_the_commit(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        menu(cx, &o, "topic work", "graph-menu-tag");
        assert!(present(cx, o.window, "dialog-tag-name"));
        assert!(present(cx, o.window, "dialog-tag-message"));
        type_text(cx, &o, "a b");
        assert!(label(cx, o.window, "dialog-tag-error").contains("valid tag name"));
        for _ in 0.."a b".len() {
            press(cx, &o, "backspace");
        }
        type_text(cx, &o, "v0.1");
        assert_eq!(label(cx, o.window, "dialog-tag-error"), "");
        press(cx, &o, "enter");
        trust(cx, &o);
        let proj = o.proj();
        assert_eq!(
            git(&proj, &["rev-parse", "v0.1^{commit}"]),
            git(&proj, &["rev-parse", "topic"])
        );
        assert!(
            rows(cx, &o)
                .iter()
                .any(|(s, r)| s == "topic work" && r.contains(&"v0.1".to_owned()))
        );
    }

    #[gpui_kit::test]
    fn merge_creates_a_merge_commit_and_a_conflict_changes_nothing(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        let proj = o.proj();
        menu(cx, &o, "topic work", "graph-menu-merge");
        assert!(present(cx, o.window, "dialog"));
        // Enter runs the default, Merge, once.
        press(cx, &o, "enter");
        trust(cx, &o);
        assert!(!present(cx, o.window, "dialog"));
        let all = rows(cx, &o);
        assert!(all[0].0.starts_with("Merge commit"), "{all:?}");
        assert_eq!(
            git(&proj, &["rev-list", "--parents", "-n", "1", "HEAD"])
                .split(' ')
                .count(),
            3
        );

        let head = git(&proj, &["rev-parse", "HEAD"]);
        menu(cx, &o, "clash on a", "graph-menu-merge");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(
            present(cx, o.window, "dialog-details"),
            "the failure dialog"
        );
        assert_eq!(git(&proj, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&proj, &["status", "--porcelain"]), "");
    }

    #[gpui_kit::test]
    fn hard_reset_asks_again_with_a_fresh_count(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        let proj = o.proj();
        write(&proj, "a.txt", "y\nlocal\n");
        let head = git(&proj, &["rev-parse", "HEAD"]);
        // The count is read again, not taken from the panel's status.
        block(cx, &o, |b| b.status = None);
        menu(cx, &o, "base", "graph-menu-reset");
        assert!(present(cx, o.window, "dialog-reset-mixed"));
        click(cx, o.window, "dialog-reset-hard");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog"), "the second confirmation");
        assert!(!present(cx, o.window, "dialog-reset-hard"));
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Reset and discard");
        click(cx, o.window, "dialog-cancel");
        assert_eq!(git(&proj, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(proj.join("a.txt")).unwrap(),
            "y\nlocal\n"
        );

        // Mixed asks nothing more and keeps the file.
        menu(cx, &o, "base", "graph-menu-reset");
        click(cx, o.window, "dialog-confirm");
        trust(cx, &o);
        assert_eq!(
            git(&proj, &["rev-parse", "main"]),
            git(&proj, &["rev-parse", "topic~1"])
        );
        assert_eq!(
            std::fs::read_to_string(proj.join("a.txt")).unwrap(),
            "y\nlocal\n"
        );
    }

    #[gpui_kit::test]
    fn write_entries_fade_while_the_block_is_busy(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        block(cx, &o, |b| b.busy = true);
        for item in ["graph-menu-tag", "graph-menu-merge", "graph-menu-reset"] {
            menu(cx, &o, "base", item);
            assert!(!present(cx, o.window, "dialog"), "{item} does nothing");
            if present(cx, o.window, "graph-commit-menu-backdrop") {
                click(cx, o.window, "graph-commit-menu-backdrop");
            }
        }
        block(cx, &o, |b| b.busy = false);
        menu(cx, &o, "base", "graph-menu-merge");
        assert!(present(cx, o.window, "dialog"));
    }

    #[gpui_kit::test]
    fn fetch_brings_remote_commits_and_a_failure_opens_the_dialog(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        let proj = o.proj();
        let origin = o.dir.path().join("origin.git");
        git(
            o.dir.path(),
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        git(
            &proj,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&proj, &["push", "-q", "-u", "origin", "main"]);
        git(
            o.dir.path(),
            &["clone", "-q", origin.to_str().unwrap(), "other"],
        );
        let other = o.dir.path().join("other");
        write(&other, "o.txt", "o\n");
        git(&other, &["add", "."]);
        git(&other, &["commit", "-q", "-m", "from the other clone"]);
        git(&other, &["push", "-q", "origin", "main"]);

        // While a fetch runs, the button does nothing.
        block(cx, &o, |b| b.fetching = true);
        click(cx, o.window, "graph-fetch");
        assert!(!present(cx, o.window, "dialog"));
        block(cx, &o, |b| b.fetching = false);

        click(cx, o.window, "graph-fetch");
        trust(cx, &o);
        assert!(!block(cx, &o, |b| b.fetching));
        assert!(
            rows(cx, &o)
                .iter()
                .any(|(s, r)| s == "from the other clone" && r.contains(&"origin/main".to_owned())),
            "{:?}",
            rows(cx, &o)
        );

        git(
            &proj,
            &["remote", "set-url", "origin", "/nonexistent/origin.git"],
        );
        click(cx, o.window, "graph-fetch");
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-details"), "Fetch failed");
    }

    #[gpui_kit::test]
    fn find_marks_matches_and_steps_through_them(cx: &mut TestAppContext) {
        let o = open_graph(cx, two_branches);
        click(cx, o.window, "graph-row-0");
        let selected = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).graph.read(cx).selected_index())
        };
        assert_eq!(selected(cx), Some(0));
        press(cx, &o, super::FIND_KEY);
        assert!(present(cx, o.window, "graph-find-bar"));
        assert_eq!(
            height(cx, &o, "graph-find-bar"),
            px(theme::GRAPH_FIND_HEIGHT)
        );
        type_text(cx, &o, "se");
        // "second" and "base"; not "topic work".
        assert_eq!(label(cx, o.window, "graph-find-count"), "1 of 2");
        assert!(present(cx, o.window, "graph-find-current"));
        let current = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let graph = o.shell.read(cx).graph.read(cx);
                let find = graph.find.as_ref().unwrap();
                graph.rows[find.matches[find.current.unwrap()]]
                    .commit
                    .summary
                    .clone()
            })
        };
        let first = current(cx);
        press(cx, &o, "enter");
        assert_eq!(label(cx, o.window, "graph-find-count"), "2 of 2");
        assert_ne!(current(cx), first);
        press(cx, &o, "shift-enter");
        assert_eq!(current(cx), first);
        assert_eq!(selected(cx), Some(0), "Find leaves the selection");
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "graph-find-bar"));
        assert!(!present(cx, o.window, "graph-find-current"));
        assert_eq!(selected(cx), Some(0));
        click(cx, o.window, "graph-find");
        assert!(present(cx, o.window, "graph-find-bar"));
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
