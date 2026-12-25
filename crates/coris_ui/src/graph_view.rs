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
    AuthorKind, BranchChoice, ChangeKind, CommitId, FileDiff, GitError, GraphOptions, GraphRow,
    GraphWalker, Head, RefEntry, RefKind, RefLabel, RefLabelKind, Repository, ResetMode,
    STASH_COLOR, SegmentKind, StashMark, StashRef, TreeEntry,
};
use coris_settings::{GraphBranches, GraphSettings};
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

use crate::branch_picker::BranchStart;
use crate::dialog;
use crate::diff_view::{DiffId, DiffKey};
use crate::git_panel::{BranchOp, CommitOp, RefOp, RepoId, StashOp};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};
use crate::{icons, sidebar};
use gpui_kit::ScrollHandle;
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
    Stashes,
    Tags,
}

/// A jump to a commit asked for from the Stashes or Tags list
/// (`024-graph-stashes-tags`, research R5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reveal {
    pub id: CommitId,
    /// What the user picked, for the notice when it is not in the graph.
    pub name: String,
    /// The branch filter was already set back to Show All for it.
    pub retried: bool,
}

/// One row of a toolbar list (data-model.md `ListRow`).
#[derive(Clone)]
struct ListRow {
    id: String,
    check: bool,
    icon: Codicon,
    tint: u32,
    name: String,
    text: String,
    when: String,
    /// The list stays open after the click (branch ticks).
    keep_open: bool,
    pick: ListPick,
}

/// What a click on a toolbar list row runs.
type ListPick = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// The branches "Initial branches" names (`026` R3): none for every branch,
/// the current branch (`HEAD` when detached), and the default branch when it
/// is another one.
fn initial_filter(
    branches: GraphBranches,
    head: Option<&Head>,
    default: Option<String>,
) -> Vec<String> {
    let current = match head {
        _ if branches == GraphBranches::All => return Vec::new(),
        Some(Head::Branch { name, .. }) => name.clone(),
        Some(Head::Detached { .. }) => "HEAD".to_owned(),
        None => return Vec::new(),
    };
    let mut filter = vec![current];
    if branches == GraphBranches::CurrentAndMain
        && let Some(default) = default
        && !filter.contains(&default)
    {
        filter.push(default);
    }
    filter
}

/// The Branches chip: "Show All", or the branches drawn.
fn filter_label(filter: &[String]) -> String {
    if filter.is_empty() {
        "Show All".to_owned()
    } else {
        filter.join(", ")
    }
}

/// Whether a row of a toolbar list passes its filter: a blank query, or
/// the query found in `name + " " + text`, case aside (research R4).
pub fn list_matches(name: &str, text: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || format!("{name} {text}").to_lowercase().contains(&query)
}

/// The fixed parts of a toolbar list (contracts/ui.md List frame).
struct ListSpec {
    title: &'static str,
    placeholder: &'static str,
    hint: &'static str,
    width: f32,
}

fn list_spec(menu: GraphMenu) -> ListSpec {
    match menu {
        GraphMenu::Repo => ListSpec {
            title: "REPOSITORIES",
            placeholder: "Filter repositories",
            hint: "The folders of this workspace that are Git repositories.",
            width: theme::GRAPH_LIST_REPO_WIDTH,
        },
        GraphMenu::Filter => ListSpec {
            title: "BRANCHES",
            placeholder: "Filter branches",
            hint: "Tick the branches to draw. \u{201c}Show All\u{201d} draws every local \
                   branch, and remote ones while \u{201c}Show Remote Branches\u{201d} is on.",
            width: theme::GRAPH_LIST_WIDTH,
        },
        GraphMenu::Stashes => ListSpec {
            title: "STASHES",
            placeholder: "Filter stashes",
            hint: "Click a stash to show it in the graph. Right-click it there to apply, pop \
                   or drop it.",
            width: theme::GRAPH_LIST_STASH_WIDTH,
        },
        GraphMenu::Tags => ListSpec {
            title: "TAGS",
            placeholder: "Filter tags",
            hint: "Click a tag to jump to its commit. Right-click a commit to add a tag.",
            width: theme::GRAPH_LIST_WIDTH,
        },
    }
}

/// The graph finished loading rows.
pub struct GraphLoaded;

impl EventEmitter<GraphLoaded> for Graph {}

/// What a reload reads on the background executor.
struct FirstPage {
    walker: GraphWalker,
    rows: Vec<GraphRow>,
    branches: Vec<BranchChoice>,
    merged: HashSet<String>,
    stashes: Vec<RefEntry>,
    tags: Vec<RefEntry>,
    /// The filter the walk used.
    filter: Vec<String>,
}

type First = Result<FirstPage, GitError>;

/// What the tab shows.
pub struct Graph {
    /// The repository shown: an index of the git panel's blocks.
    pub repo: Option<RepoId>,
    /// The branches the walk is limited to; empty shows every branch.
    pub filter: Vec<String>,
    /// "Initial branches" (`026`), turned into the filter by the next read
    /// once HEAD is known.
    initial: Option<GraphBranches>,
    /// Whether remote branches take part in the walk and show as labels.
    pub remotes: bool,
    /// The files of the details row as a tree of folders, else as a list.
    pub tree: bool,
    /// Folders of the details row that are folded, by path.
    pub folded: HashSet<String>,
    /// Where the file list of the details row is scrolled to.
    files_scroll: ScrollHandle,
    pub rows: Vec<GraphRow>,
    /// The width of the Graph column: wide enough for every lane of `rows`.
    pub lanes_width: f32,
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
    /// The branch chip a right-click opened the branch menu on, its commit,
    /// and where (`038`).
    pub branch_menu: Option<(RefLabel, CommitId, Point<Pixels>)>,
    /// The Find bar, when open.
    pub find: Option<Find>,
    pub error: Option<String>,
    /// Branches for the filter menu: local ones, and remote ones while
    /// `remotes` is on.
    pub branches: Vec<BranchChoice>,
    /// Local branches already in the default branch.
    pub merged: HashSet<String>,
    /// The Stashes and Tags lists of the toolbar, read with the walk.
    pub stashes: Vec<RefEntry>,
    pub tags: Vec<RefEntry>,
    /// The switches of Settings → Git (`026`): stash rows, tag labels,
    /// reflog-only commits, first parent only.
    pub show_stashes: bool,
    pub show_tags: bool,
    pub reflog: bool,
    pub first_parent: bool,
    /// The filter field of the open toolbar list.
    pub menu_filter: Option<Entity<InputState>>,
    _menu_filter_changes: Option<Subscription>,
    /// A jump waiting for pages or for the reload to Show All.
    pub pending_reveal: Option<Reveal>,
    source: Option<Arc<dyn Repository>>,
    generation: u64,
    pub(crate) list: ListState,
    focus: FocusHandle,
}

impl Graph {
    /// Takes the switches of Settings → Git; true when one changed.
    fn take_switches(&mut self, settings: &GraphSettings) -> bool {
        let next = (
            settings.show_stashes,
            settings.show_tags,
            settings.include_reflog_commits,
            settings.first_parent_only,
        );
        let changed = next
            != (
                self.show_stashes,
                self.show_tags,
                self.reflog,
                self.first_parent,
            );
        (
            self.show_stashes,
            self.show_tags,
            self.reflog,
            self.first_parent,
        ) = next;
        changed
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            repo: None,
            filter: Vec::new(),
            initial: None,
            remotes: true,
            tree: true,
            folded: HashSet::new(),
            files_scroll: ScrollHandle::new(),
            rows: Vec::new(),
            lanes_width: theme::GRAPH_CELL_WIDTH,
            walker: None,
            total: 0,
            loading: false,
            selected: None,
            diff: None,
            menu: None,
            commit_menu: None,
            branch_menu: None,
            find: None,
            error: None,
            branches: Vec::new(),
            merged: HashSet::new(),
            stashes: Vec::new(),
            tags: Vec::new(),
            show_stashes: true,
            show_tags: true,
            reflog: false,
            first_parent: false,
            menu_filter: None,
            _menu_filter_changes: None,
            pending_reveal: None,
            source: None,
            generation: 0,
            list: ListState::new(0, ListAlignment::Top, px(240.)),
            focus: cx.focus_handle(),
        }
    }

    /// Shows `repo` and reads its first page, limited to `filter`, or, when
    /// `initial` is given, to the branches it names.
    pub fn open(
        &mut self,
        repo: RepoId,
        source: Arc<dyn Repository>,
        filter: Vec<String>,
        initial: Option<GraphBranches>,
        cx: &mut Context<Self>,
    ) {
        self.repo = Some(repo);
        self.source = Some(source);
        self.filter = filter;
        self.initial = initial;
        self.close_menu(cx);
        self.reload(cx);
    }

    /// Draws `filter`'s branches, or every branch when empty, and keeps
    /// the open list: a tick in the Branches list (`057` FR-001).
    pub fn set_filter(&mut self, filter: Vec<String>, cx: &mut Context<Self>) {
        self.filter = filter;
        self.initial = None;
        self.reload(cx);
    }

    /// Adds branch `name` to the filter, or takes it out: a tick in the
    /// Branches list, or the branch menu's Select / Unselect.
    fn toggle_filter(&mut self, name: &str, cx: &mut Context<Self>) {
        let mut next = self.filter.clone();
        match next.iter().position(|n| n == name) {
            Some(ix) => drop(next.remove(ix)),
            None => next.push(name.to_owned()),
        }
        self.set_filter(next, cx)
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
        let mut options = GraphOptions {
            filter: self.filter.clone(),
            remotes: self.remotes,
            stashes: self.show_stashes,
            tags: self.show_tags,
            reflog: self.reflog,
            first_parent: self.first_parent,
        };
        let initial = self.initial.take();
        let task = cx.background_executor().spawn(async move {
            if let Some(branches) = initial {
                let head = source.status().ok().map(|s| s.head);
                let default = match branches {
                    GraphBranches::CurrentAndMain => source.default_branch().ok().flatten(),
                    _ => None,
                };
                options.filter = initial_filter(branches, head.as_ref(), default);
            }
            let choices = source.branch_choices();
            // A selected branch that was deleted or renamed leaves the
            // filter; the walk would fail on it.
            if let Ok(all) = &choices {
                options
                    .filter
                    .retain(|name| name == "HEAD" || all.iter().any(|b| b.name == *name));
            }
            let mut walker = source.graph(&options)?;
            let rows = walker.next_page(PAGE)?;
            let branches = choices
                .map(|all| {
                    all.into_iter()
                        .filter(|b| options.remotes || !b.remote)
                        .collect()
                })
                .unwrap_or_default();
            let merged = source
                .refs(RefKind::Branch)
                .map(|all| {
                    all.into_iter()
                        .filter(|b| b.detail.merged)
                        .map(|b| b.name)
                        .collect()
                })
                .unwrap_or_default();
            Ok(FirstPage {
                walker,
                rows,
                branches,
                merged,
                stashes: source.refs(RefKind::Stash).unwrap_or_default(),
                tags: source.refs(RefKind::Tag).unwrap_or_default(),
                filter: options.filter,
            })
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
            Ok(FirstPage {
                walker,
                rows,
                branches,
                merged,
                stashes,
                tags,
                filter,
            }) => {
                self.filter = filter;
                self.total = walker.total();
                self.lanes_width = lanes_width(&rows);
                self.rows = rows;
                self.list.reset(self.rows.len());
                self.branches = branches;
                self.merged = merged;
                self.stashes = stashes;
                self.tags = tags;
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
                self.lanes_width = theme::GRAPH_CELL_WIDTH;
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
        self.load_rows(PAGE, cx);
    }

    /// Reads pages until row `at` is loaded (a jump from a toolbar list).
    pub fn load_until(&mut self, at: usize, cx: &mut Context<Self>) {
        let missing = (at + 1).saturating_sub(self.rows.len());
        self.load_rows(missing.max(PAGE), cx);
    }

    /// The row `id` has, or will have, in the current walk.
    pub fn position(&self, id: &CommitId) -> Option<usize> {
        if let Some(at) = self.rows.iter().position(|r| r.commit.id == *id) {
            return Some(at);
        }
        self.walker.as_ref()?.lock().ok()?.position(id)
    }

    fn load_rows(&mut self, count: usize, cx: &mut Context<Self>) {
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
                .next_page(count)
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
                        this.lanes_width = this.lanes_width.max(lanes_width(&rows));
                        this.rows.extend(rows);
                        this.list.splice(old..old, this.rows.len() - old);
                        this.refresh_matches(false, cx);
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.emit(GraphLoaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens toolbar list `menu` with an empty filter field, focused.
    pub fn open_menu(&mut self, menu: GraphMenu, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = list_spec(menu).placeholder;
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let changes = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        self.menu = Some(menu);
        self.menu_filter = Some(query);
        self._menu_filter_changes = Some(changes);
        cx.notify();
    }

    /// Closes the open toolbar list, if any, and drops its filter.
    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.menu_filter = None;
        self._menu_filter_changes = None;
        cx.notify();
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
        STASH_COLOR => theme::STASH_LANE,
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

/// The width of a Graph column that holds every lane of `rows`, never
/// narrower than the design's column.
pub fn lanes_width(rows: &[GraphRow]) -> f32 {
    let last = rows
        .iter()
        .flat_map(|row| {
            std::iter::once(row.lane).chain(row.segments.iter().flat_map(|s| [s.from, s.to]))
        })
        .max()
        .unwrap_or(0);
    (2. * theme::GRAPH_LANE_X + theme::GRAPH_LANE_SPACING * last as f32)
        .max(theme::GRAPH_CELL_WIDTH)
}

/// The graph cell of a row: its lanes and its dot.
fn cell(row: &GraphRow, width: f32) -> impl IntoElement {
    let segments = row.segments.clone();
    let (lane, dot_color) = (row.lane, row.color);
    let hollow = row.stash.is_some();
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
            if hollow {
                // A stash: a ring with a small centre (contracts/ui.md Stash row).
                window.paint_quad(disc(
                    theme::GRAPH_DOT_RADIUS - theme::GRAPH_LINE_WIDTH / 2.,
                    color(theme::BACKGROUND).into(),
                ));
                window.paint_quad(disc(
                    theme::GRAPH_STASH_DOT_CORE,
                    color(lane_color(dot_color)).into(),
                ));
            }
        },
    )
    .w(size(width))
    .h(theme::height(theme::GRAPH_ROW_HEIGHT))
    .flex_shrink_0()
}

/// A name on a row. A right-click on a branch chip opens the branch menu
/// instead of the commit menu (`038`).
fn ref_chip(label: &RefLabel, lane: u8, id: &CommitId, shell: &Entity<Shell>) -> AnyElement {
    let kind = label.kind;
    let tint = match kind {
        RefLabelKind::Head => theme::FOREGROUND_BRIGHT,
        RefLabelKind::Tag => theme::WARNING,
        RefLabelKind::Branch | RefLabelKind::Remote => lane_color(lane),
    };
    let chip = chip()
        .border_color(color(tint))
        .text_color(color(tint))
        .when(kind == RefLabelKind::Tag, |this| {
            this.child(codicon(Codicon::Tag, 11., tint))
        })
        .child(label.name.clone());
    if !matches!(kind, RefLabelKind::Branch | RefLabelKind::Remote) {
        return chip.into_any_element();
    }
    let (label, id, shell) = (label.clone(), id.clone(), shell.clone());
    chip.id(ElementId::Name(
        format!("graph-branch-chip-{}", label.name).into(),
    ))
    .on_mouse_down(MouseButton::Right, move |event, _, cx| {
        cx.stop_propagation();
        let menu = (label.clone(), id.clone(), event.position);
        shell.update(cx, |this, cx| {
            this.graph.update(cx, |graph, cx| {
                graph.commit_menu = None;
                graph.branch_menu = Some(menu);
                graph.close_menu(cx);
            })
        })
    })
    .test_support()
    .into_any_element()
}

/// The `stash@{n}` chip of a stash row.
fn stash_chip(name: &str, mono: &SharedString) -> impl IntoElement {
    chip()
        .id(ElementId::Name(format!("graph-stash-chip-{name}").into()))
        .border_color(color(theme::STASH_LANE))
        .text_color(color(theme::STASH_LANE))
        .font_family(mono.clone())
        .text_size(theme::code(theme::TEXT_XS))
        .child(codicon(Codicon::Archive, 11., theme::STASH_LANE))
        .child(name.to_owned())
        .test_support()
}

fn header_cell(text: &'static str) -> gpui_kit::Div {
    div().flex_shrink_0().child(text.to_uppercase())
}

fn render_header(lanes_width: f32) -> impl IntoElement {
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
        .text_size(theme::text(theme::TEXT_GRAPH_HEADER))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(header_cell("Graph").w(size(lanes_width)))
        .child(header_cell("Description").flex_1().min_w_0())
        .child(header_cell("Date").w(theme::column(theme::GRAPH_DATE_WIDTH)))
        .child(header_cell("Author").w(theme::column(theme::GRAPH_AUTHOR_WIDTH)))
        .child(header_cell("Commit").w(theme::column(theme::GRAPH_COMMIT_WIDTH)))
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

#[allow(clippy::too_many_arguments)]
fn render_row(
    at: usize,
    row: &GraphRow,
    lanes_width: f32,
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
        .h(theme::height(theme::GRAPH_ROW_HEIGHT))
        .flex_shrink_0()
        .overflow_hidden()
        .pl(size(theme::GRAPH_ROW_PADDING))
        .pr(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::GRAPH_ROW_PADDING))
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_SM))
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
        .child(cell(row, lanes_width))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .children(
                    row.stash
                        .as_ref()
                        .map(|stash| stash_chip(&stash.name, mono)),
                )
                .children(
                    row.refs
                        .iter()
                        .map(|label| ref_chip(label, row.color, &row.commit.id, shell)),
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
                .w(theme::column(theme::GRAPH_DATE_WIDTH))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(short_age(row.commit.time, now)),
        )
        .child(
            div()
                .w(theme::column(theme::GRAPH_AUTHOR_WIDTH))
                .flex_shrink_0()
                .truncate()
                .child(author_name(row)),
        )
        .child(
            div()
                .w(theme::column(theme::GRAPH_COMMIT_WIDTH))
                .flex_shrink_0()
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_SM))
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
                    graph.branch_menu = None;
                    graph.close_menu(cx);
                })
            })
        })
        .test_support()
        .into_any_element()
}

/// The row that opens under a clicked commit: its lanes going on, the facts of
/// the commit and the files it changed.
#[allow(clippy::too_many_arguments)]
fn render_details(
    row: &GraphRow,
    lanes_width: f32,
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
                        .text_size(theme::code(theme::TEXT_BASE))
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
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_BASE))
                        .child(parents.join(", "))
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
        })
        .when_some(row.stash.as_ref(), |this, stash| {
            this.child(
                div()
                    .id("graph-details-stash")
                    .mt(size(theme::SPACE_4))
                    .text_color(color(theme::MUTED))
                    .child(if stash.untracked {
                        "Stash \u{b7} untracked files included."
                    } else {
                        "Stash \u{b7} untracked files not included."
                    })
                    .test_support(),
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
            .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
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
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(dir),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_4))
                    .text_size(theme::text(theme::TEXT_SM))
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
                            .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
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
        .text_size(theme::text(theme::TEXT_TAB))
        .text_color(color(theme::FOREGROUND))
        .child(
            div()
                .relative()
                .w(size(theme::GRAPH_ROW_PADDING + lanes_width))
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
                    strip_button("graph-files-tree", Some(Codicon::ListTree), tree_view)
                        .on_click(move |_: &ClickEvent, _, cx| {
                            tree_shell.update(cx, |this, cx| this.graph_files_as(true, cx))
                        })
                        .test_support(),
                )
                .child(
                    strip_button("graph-files-list", Some(Codicon::ListFlat), !tree_view)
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
                    typed: None,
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
pub(crate) fn strip_button(
    id: &'static str,
    glyph: Option<Codicon>,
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
        .children(glyph.map(|name| codicon(name, theme::ICON_SIZE, tint)))
}

/// An entry of the commit actions menu; faded and inert when `action` is None.
fn commit_menu_item(
    id: &'static str,
    label: &'static str,
    action: Option<MenuAction>,
    shell: &Entity<Shell>,
) -> AnyElement {
    let item = menu_item(id.to_owned(), label.to_owned(), false).aria_label(label);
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

/// The box of a right-click menu on the graph.
fn menu_frame(id: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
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
        .text_size(theme::text(theme::TEXT_BASE))
}

fn menu_rule() -> impl IntoElement {
    div()
        .h(px(1.))
        .my(size(theme::MENU_PADDING))
        .bg(color(theme::BORDER_STRONG))
}

pub(crate) fn menu_item(
    id: String,
    label: String,
    active: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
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

    /// Reads the graph of `repo`, limited to `filter`; `None` takes the
    /// "Initial branches" setting of its folder (`026`).
    pub(crate) fn graph_open_repo(
        &mut self,
        repo: RepoId,
        filter: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.git.read(cx).repos.get(repo).map(|b| b.repo.clone()) else {
            return;
        };
        let Some(settings) = self.graph_settings(repo, cx) else {
            return;
        };
        if self.graph.read(cx).repo != Some(repo) {
            self.graph_select(None, cx);
        }
        let initial = filter.is_none().then_some(settings.branches);
        self.graph.update(cx, |graph, cx| {
            graph.take_switches(&settings);
            graph.open(repo, source, filter.unwrap_or_default(), initial, cx)
        });
    }

    /// The gear: Settings › Git at the folder of the repository shown.
    fn graph_open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self
            .graph
            .read(cx)
            .repo
            .and_then(|repo| self.git.read(cx).repos.get(repo))
            .map(|block| block.folder.clone());
        self.open_git_settings(folder, window, cx);
    }

    /// The Git settings of the folder that holds repository `repo`.
    fn graph_settings(&self, repo: RepoId, cx: &App) -> Option<GraphSettings> {
        let folder = self.git.read(cx).repos.get(repo)?.folder.clone();
        Some(self.settings.resolve(Some(&folder)).git.graph)
    }

    /// The settings changed: the graph follows its folder's switches,
    /// reading again when one changed (`026` R5). The filter stays.
    pub(crate) fn graph_apply_settings(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        let Some(settings) = self.graph_settings(repo, cx) else {
            return;
        };
        self.graph.update(cx, |graph, cx| {
            if graph.take_switches(&settings) {
                graph.reload(cx);
            }
        });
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
            graph.branch_menu = None;
            for at in [old, graph.selected_index()].into_iter().flatten() {
                graph.list.splice(at..at + 1, 1);
            }
            cx.notify();
        });
    }

    /// Rows were loaded: the reload may have dropped the selection, and a
    /// jump may be waiting for them.
    pub(crate) fn graph_loaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (selected, has_diff) = {
            let graph = self.graph.read(cx);
            (graph.selected.clone(), graph.diff.is_some())
        };
        if selected.is_none() && has_diff {
            self.graph_select(None, cx);
        }
        self.graph_try_reveal(window, cx);
    }

    /// Jumps to commit `id`, picked as `name` in the Stashes or Tags list
    /// (research R5).
    pub(crate) fn graph_reveal(
        &mut self,
        id: CommitId,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph.update(cx, |graph, _| {
            graph.pending_reveal = Some(Reveal {
                id,
                name,
                retried: false,
            })
        });
        self.graph_try_reveal(window, cx);
    }

    /// Moves the waiting jump on: select a loaded row, read pages up to it,
    /// go back to Show All once, or say it is not in the graph.
    fn graph_try_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (reveal, loading, filtered) = {
            let graph = self.graph.read(cx);
            let Some(reveal) = graph.pending_reveal.clone() else {
                return;
            };
            (reveal, graph.loading, !graph.filter.is_empty())
        };
        if loading {
            return;
        }
        let position = self.graph.read(cx).position(&reveal.id);
        let loaded = self.graph.read(cx).rows.len();
        match position {
            Some(at) if at < loaded => {
                let list = self.graph.update(cx, |graph, _| {
                    graph.pending_reveal = None;
                    graph.list.clone()
                });
                if self.graph.read(cx).selected.as_ref() != Some(&reveal.id) {
                    self.graph_select(Some(reveal.id), cx);
                }
                list.scroll_to_reveal_item(at);
                self.graph_focus(window, cx);
            }
            Some(at) => self.graph.update(cx, |graph, cx| graph.load_until(at, cx)),
            None if filtered && !reveal.retried => {
                self.graph.update(cx, |graph, _| {
                    if let Some(pending) = &mut graph.pending_reveal {
                        pending.retried = true;
                    }
                });
                self.graph_set_filter(Vec::new(), cx);
            }
            None => {
                self.graph
                    .update(cx, |graph, _| graph.pending_reveal = None);
                crate::toast::show(
                    crate::toast::Toast::note(format!("{} is not in the graph", reveal.name)),
                    window,
                    cx,
                );
            }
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
        self.open_branch_picker_at(repo, Some(BranchStart::Ref(id.0)), window, cx);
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

    /// "Rebase current branch on this Commit…": the Interactive Rebase tab.
    fn graph_rebase(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.open_rebase(repo, id, window, cx);
    }

    /// Drop Commit…: asks first, then replays the later commits without it.
    fn graph_drop_commit(&mut self, id: CommitId, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some((repo, short_id, summary, branch)) = self.graph_dialog_facts(&id, cx) else {
            return;
        };
        let git = self.git.clone();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("Drop {short_id} from {branch}?").into(),
                names: vec![summary],
                consequence: "The commits after it are rewritten without it.".into(),
                confirm: "Drop".into(),
                on_confirm: Rc::new(move |window, cx| {
                    git.update(cx, |git, cx| {
                        git.run_commit_op(repo, CommitOp::Drop, id.clone(), window, cx)
                    })
                }),
            },
            window,
            cx,
        );
    }

    /// A write of the branch menu, through the git panel.
    fn graph_ref_op(&mut self, op: RefOp, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.git
            .update(cx, |git, cx| git.run_ref_op(repo, op, window, cx));
    }

    /// Checkout Branch: a switch, which for a remote branch makes or uses
    /// the local one (`012`).
    fn graph_checkout_branch(
        &mut self,
        label: RefLabel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        let choice = BranchChoice {
            name: label.name,
            remote: label.kind == RefLabelKind::Remote,
            current: false,
            upstream: None,
            time: None,
        };
        self.git.update(cx, |git, cx| {
            git.run_branch(repo, BranchOp::Switch(choice), window, cx)
        });
    }

    /// Rename Branch…: the dialog, then `git branch -m`.
    fn graph_rename_branch(&mut self, old: String, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let shell = cx.entity();
        let name = old.clone();
        dialog::rename_branch(
            dialog::RenameBranch {
                old: old.into(),
                on_rename: Rc::new(move |new, window, cx| {
                    let op = RefOp::Rename {
                        old: name.clone(),
                        new,
                    };
                    shell.update(cx, |this, cx| this.graph_ref_op(op, window, cx));
                }),
            },
            window,
            cx,
        );
    }

    /// Delete Branch…: asks first; an unmerged branch asks again.
    fn graph_delete_branch(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let shell = cx.entity();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("Delete branch {name}?").into(),
                names: Vec::new(),
                consequence: "The branch on the remote is kept.".into(),
                confirm: "Delete".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let op = RefOp::Delete(name.clone());
                    shell.update(cx, |this, cx| this.graph_ref_op(op, window, cx));
                }),
            },
            window,
            cx,
        );
    }

    /// Delete Remote Branch…: asks first, since it changes the remote.
    fn graph_delete_remote_branch(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let shell = cx.entity();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("Delete remote branch {name}?").into(),
                names: Vec::new(),
                consequence: "It is deleted on the remote, for everyone who uses it. \
                              A local branch is kept."
                    .into(),
                confirm: "Delete".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let op = RefOp::DeleteRemote(name.clone());
                    shell.update(cx, |this, cx| this.graph_ref_op(op, window, cx));
                }),
            },
            window,
            cx,
        );
    }

    /// Pull into current branch…: confirm, then fetch the remote branch and
    /// join it as the user's `pull.rebase` says.
    fn graph_pull_branch(
        &mut self,
        name: String,
        current: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let shell = cx.entity();
        dialog::confirm(
            dialog::Confirm {
                title: format!("Pull {name} into {current}?").into(),
                body: "Its latest commits are fetched and joined to the current branch.".into(),
                confirm: "Pull".into(),
                dont_ask: false,
                on_confirm: Rc::new(move |_, window, cx| {
                    let op = RefOp::Pull(name.clone());
                    shell.update(cx, |this, cx| this.graph_ref_op(op, window, cx));
                }),
            },
            window,
            cx,
        );
    }

    /// Create Archive: a save dialog beside the repository, then
    /// `git archive` of the branch's commit.
    fn graph_archive(
        &mut self,
        name: String,
        id: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some(root) = self
            .graph
            .read(cx)
            .repo
            .and_then(|ix| self.git.read(cx).repos.get(ix))
            .map(|b| b.root.clone())
        else {
            return;
        };
        let start = root.parent().unwrap_or(&root).to_path_buf();
        let file = format!("{}.zip", name.replace('/', "-"));
        let rx = cx.prompt_for_new_path(&start, Some(&file));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            loop {
                let (id, path) = (id.clone(), path.clone());
                let started = this.update_in(cx, |this, window, cx| {
                    this.git
                        .update(cx, |git, cx| git.run_archive(&root, id, path, window, cx))
                });
                if !matches!(started, Ok(false)) {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
            }
        })
        .detach();
    }

    /// Merge into current branch… from the branch menu: confirm, then
    /// merge the branch by its name.
    fn graph_merge_branch(
        &mut self,
        name: String,
        id: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some((_, _, summary, branch)) = self.graph_dialog_facts(&id, cx) else {
            return;
        };
        let shell = cx.entity();
        dialog::merge(
            dialog::Merge {
                short_id: name.clone().into(),
                branch,
                summary,
                on_merge: Rc::new(move |window, cx| {
                    let op = RefOp::Merge(name.clone());
                    shell.update(cx, |this, cx| this.graph_ref_op(op, window, cx));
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

    /// Apply, Pop or Drop of a stash row, through the git panel.
    fn graph_stash_op(
        &mut self,
        kind: StashOp,
        stash: StashRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.git.update(cx, |git, cx| {
            git.run_stash_op(repo, kind, stash, window, cx)
        });
    }

    /// Drop Stash…: asks first (contracts/ui.md Stash menu).
    fn graph_drop_stash(
        &mut self,
        stash: StashRef,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        let git = self.git.clone();
        let title = format!("Drop {}?", stash.name());
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: title.into(),
                names: vec![message.into()],
                consequence: "The stash is deleted. This can\u{2019}t be undone from Coris.".into(),
                confirm: "Drop".into(),
                on_confirm: Rc::new(move |window, cx| {
                    git.update(cx, |git, cx| {
                        git.run_stash_op(repo, StashOp::Drop, stash.clone(), window, cx)
                    })
                }),
            },
            window,
            cx,
        );
    }

    /// Create Branch from Stash…: the picker at its name step.
    fn graph_stash_branch(&mut self, stash: StashRef, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_close_menu(cx);
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.open_branch_picker_at(repo, Some(BranchStart::Stash(stash)), window, cx);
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
                .text_size(theme::text(theme::TEXT_SM))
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
                            .h(theme::room(theme::DIFF_CHIP_HEIGHT, theme::TEXT_BASE)),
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
                    strip_button("graph-find-prev", Some(Codicon::ChevronUp), false)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.graph
                                .update(cx, |graph, cx| graph.find_step(false, cx))
                        }))
                        .test_support(),
                )
                .child(
                    strip_button("graph-find-next", Some(Codicon::ChevronDown), false)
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
            graph.branch_menu = None;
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

    fn graph_toggle_menu(&mut self, menu: GraphMenu, window: &mut Window, cx: &mut Context<Self>) {
        self.graph.update(cx, |graph, cx| {
            if graph.menu == Some(menu) {
                graph.close_menu(cx);
            } else {
                graph.open_menu(menu, window, cx);
            }
        });
    }

    /// What the status bar shows while the Graph tab is active.
    pub(crate) fn graph_status(&self, cx: &App) -> Option<GraphStatus> {
        let graph = self.graph.read(cx);
        let block = self.git.read(cx).repos.get(graph.repo?)?;
        let status = block.status.as_ref()?;
        let conflicts = (status.changes.iter())
            .filter(|c| coris_git::group(c) == coris_git::Group::Merge)
            .count();
        Some(GraphStatus {
            conflicts,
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
            .and_then(|r| {
                self.git
                    .read(cx)
                    .repos
                    .get(r)
                    .map(|b| b.running == Some(crate::git_panel::Running::Fetch))
            })
            .unwrap_or(false);
        let repo_name = repo
            .and_then(|r| self.git.read(cx).repos.get(r).map(|b| b.name.clone()))
            .unwrap_or_default();
        let (stash_count, tag_count) = {
            let graph = self.graph.read(cx);
            (graph.stashes.len(), graph.tags.len())
        };
        let open = self.graph.read(cx).menu;
        let mut list = open.map(|menu| (menu, self.graph_menu_list(menu, cx)));
        let mut toolbar_chip = |id: &'static str,
                                lead: Option<Codicon>,
                                text: String,
                                count: Option<usize>,
                                menu: GraphMenu,
                                cx: &mut Context<Shell>| {
            let below = list.take_if(|(open, _)| *open == menu).map(|(_, list)| {
                let anchor = div()
                    .absolute()
                    .top(size(theme::DIFF_CHIP_HEIGHT + theme::SPACE_6));
                // The Tags list opens toward the left, as the design draws it.
                let anchor = if menu == GraphMenu::Tags {
                    anchor.right_0()
                } else {
                    anchor.left_0()
                };
                anchor.child(deferred(list))
            });
            let aria = match count {
                Some(count) => format!("{text} {count}"),
                None => text.clone(),
            };
            let chip = chip()
                .id(id)
                .aria_label(aria)
                .h(theme::room(theme::DIFF_CHIP_HEIGHT, theme::TEXT_SM))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .when(open == Some(menu), |this| {
                    this.border_color(color(theme::PRIMARY))
                })
                .cursor_pointer()
                .when_some(lead, |this, lead| {
                    this.child(codicon(lead, 13., theme::FOREGROUND_BRIGHT))
                })
                .child(text)
                .when_some(count, |this, count| {
                    this.child(
                        div()
                            .text_color(color(theme::MUTED))
                            .child(count.to_string()),
                    )
                })
                .child(div().text_color(color(theme::MUTED)).child("\u{25be}"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.graph_toggle_menu(menu, window, cx)
                }))
                .test_support();
            div().relative().flex_shrink_0().child(chip).children(below)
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
            .text_size(theme::text(theme::TEXT_SM))
            .child(div().text_color(color(theme::MUTED)).child("Repo:"))
            .child(toolbar_chip(
                "graph-repo",
                None,
                repo_name,
                None,
                GraphMenu::Repo,
                cx,
            ))
            .child(div().w(size(theme::SPACE_6)))
            .child(div().text_color(color(theme::MUTED)).child("Branches:"))
            .child(toolbar_chip(
                "graph-filter",
                None,
                filter_label(&filter),
                None,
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
                                theme::fill(theme::PRIMARY)
                            } else {
                                theme::BORDER_STRONG
                            }))
                            .when(remotes, |this| {
                                this.bg(color(theme::fill(theme::PRIMARY))).child(codicon(
                                    Codicon::Check,
                                    theme::SPACE_10,
                                    theme::ON_FILL,
                                ))
                            }),
                    )
                    .child("Show Remote Branches")
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.graph_toggle_remotes(cx)),
                    )
                    .test_support(),
            )
            .child(div().w(size(theme::SPACE_6)))
            .child(toolbar_chip(
                "graph-stashes",
                Some(Codicon::Archive),
                "Stashes".into(),
                Some(stash_count),
                GraphMenu::Stashes,
                cx,
            ))
            .child(toolbar_chip(
                "graph-tags",
                Some(Codicon::Tag),
                "Tags".into(),
                Some(tag_count),
                GraphMenu::Tags,
                cx,
            ))
            .child(div().flex_1())
            .child(
                strip_button("graph-find", Some(Codicon::Search), find_open)
                    .tooltip(|window, cx| Tooltip::new("Find").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.graph_open_find(window, cx)
                    }))
                    .test_support(),
            )
            .child(
                strip_button("graph-fetch", Some(Codicon::Cloud), fetching)
                    .relative()
                    // Fetching: a small loader turns at the corner (`042`).
                    .when(fetching, |this| {
                        this.child(
                            div()
                                .absolute()
                                .right(px(1.))
                                .bottom(px(1.))
                                .rounded_full()
                                .bg(color(theme::BACKGROUND))
                                .child(crate::widgets::spinning(
                                    codicon(
                                        Codicon::Loading,
                                        theme::ICON_SIZE_SMALL - 4.,
                                        theme::PRIMARY,
                                    ),
                                    "graph-fetch-spinner",
                                )),
                        )
                    })
                    .tooltip(move |window, cx| {
                        Tooltip::new(if fetching {
                            "Fetching\u{2026}"
                        } else {
                            "Fetch from remotes"
                        })
                        .build(window, cx)
                    })
                    .when(!fetching, |this| {
                        this.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.graph_fetch(window, cx)
                        }))
                    })
                    .test_support(),
            )
            .child(
                strip_button("graph-refresh", Some(Codicon::Refresh), false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.graph.update(cx, |graph, cx| graph.reload(cx))
                    }))
                    .test_support(),
            )
            .child(
                strip_button("graph-settings", Some(Codicon::SettingsGear), false)
                    .tooltip(|window, cx| Tooltip::new("Repository settings").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.graph_open_settings(window, cx)
                    }))
                    .test_support(),
            )
            .into_any_element()
    }

    /// The rows of a toolbar list, before its filter (data-model.md
    /// `ListRow`).
    fn graph_list_rows(&mut self, menu: GraphMenu, cx: &mut Context<Self>) -> Vec<ListRow> {
        let now = now();
        let age = |time: Option<i64>| time.map(|t| short_age(t, now)).unwrap_or_default();
        let graph = self.graph.read(cx);
        let (repo, filter) = (graph.repo, graph.filter.clone());
        let mut rows = Vec::new();
        match menu {
            GraphMenu::Repo => {
                for (ix, block) in self.git.read(cx).repos.iter().enumerate() {
                    let head = block
                        .status
                        .as_ref()
                        .map(|s| s.head.label().to_owned())
                        .unwrap_or_default();
                    rows.push(ListRow {
                        id: format!("graph-repo-{}", block.name),
                        check: repo == Some(ix),
                        icon: Codicon::Repo,
                        tint: theme::FOREGROUND_BRIGHT,
                        name: block.name.clone(),
                        text: head,
                        when: String::new(),
                        keep_open: false,
                        pick: Rc::new(move |this, _, cx| this.graph_open_repo(ix, None, cx)),
                    });
                }
            }
            GraphMenu::Filter => {
                rows.push(ListRow {
                    id: "graph-filter-all".into(),
                    check: filter.is_empty(),
                    icon: Codicon::GitBranch,
                    tint: theme::FOREGROUND_BRIGHT,
                    name: "Show All".into(),
                    text: String::new(),
                    when: String::new(),
                    keep_open: false,
                    pick: Rc::new(|this, _, cx| this.graph_set_filter(Vec::new(), cx)),
                });
                for branch in &graph.branches {
                    let text = if branch.current {
                        "current"
                    } else if branch.remote {
                        "remote"
                    } else if graph.merged.contains(&branch.name) {
                        "merged"
                    } else {
                        ""
                    };
                    let pick = branch.name.clone();
                    rows.push(ListRow {
                        id: format!("graph-filter-{}", branch.name),
                        check: filter.contains(&branch.name),
                        icon: Codicon::GitBranch,
                        tint: theme::FOREGROUND_BRIGHT,
                        name: branch.name.clone(),
                        text: text.into(),
                        when: age(branch.time),
                        keep_open: true,
                        pick: Rc::new(move |this, _, cx| {
                            this.graph
                                .update(cx, |graph, cx| graph.toggle_filter(&pick, cx))
                        }),
                    });
                }
            }
            GraphMenu::Stashes => {
                for entry in &graph.stashes {
                    // With stash rows off, the jump goes to the base.
                    let target = if graph.show_stashes {
                        entry.detail.commit.clone()
                    } else {
                        entry.detail.base.clone()
                    };
                    let index = entry
                        .name
                        .trim_start_matches("stash@{")
                        .trim_end_matches('}')
                        .to_owned();
                    let name = entry.name.clone();
                    rows.push(ListRow {
                        id: format!("graph-stash-{index}"),
                        check: false,
                        icon: Codicon::Archive,
                        tint: theme::STASH_LANE,
                        name: entry.name.clone(),
                        text: entry.detail.message.clone().unwrap_or_default(),
                        when: age(entry.detail.time),
                        keep_open: false,
                        pick: Rc::new(move |this, window, cx| {
                            if let Some(id) = target.clone() {
                                this.graph_reveal(id, name.clone(), window, cx)
                            }
                        }),
                    });
                }
            }
            GraphMenu::Tags => {
                for entry in &graph.tags {
                    let target = entry.detail.commit.clone();
                    let name = entry.name.clone();
                    rows.push(ListRow {
                        id: format!("graph-tag-{}", entry.name),
                        check: false,
                        icon: Codicon::Tag,
                        tint: theme::WARNING,
                        name: entry.name.clone(),
                        text: entry.detail.message.clone().unwrap_or_default(),
                        when: age(entry.detail.time),
                        keep_open: false,
                        pick: Rc::new(move |this, window, cx| {
                            if let Some(id) = target.clone() {
                                this.graph_reveal(id, name.clone(), window, cx)
                            }
                        }),
                    });
                }
            }
        }
        rows
    }

    /// The rows of the open list that pass its filter.
    fn graph_visible_rows(
        &mut self,
        menu: GraphMenu,
        cx: &mut Context<Self>,
    ) -> (Vec<ListRow>, usize) {
        let query = self
            .graph
            .read(cx)
            .menu_filter
            .as_ref()
            .map(|q| q.read(cx).value().to_string())
            .unwrap_or_default();
        let all = self.graph_list_rows(menu, cx);
        let total = all.len();
        let shown = all
            .into_iter()
            .filter(|row| list_matches(&row.name, &row.text, &query))
            .collect();
        (shown, total)
    }

    /// Closes the open list unless the row keeps it open, then runs what
    /// its row picks.
    fn graph_pick(&mut self, row: &ListRow, window: &mut Window, cx: &mut Context<Self>) {
        if !row.keep_open {
            self.graph.update(cx, |graph, cx| graph.close_menu(cx));
        }
        (row.pick)(self, window, cx);
    }

    /// The list a toolbar chip opens, drawn under that chip
    /// (contracts/ui.md List frame).
    fn graph_menu_list(&mut self, menu: GraphMenu, cx: &mut Context<Self>) -> AnyElement {
        let spec = list_spec(menu);
        let mono = Fonts::mono(cx);
        let (rows, total) = self.graph_visible_rows(menu, cx);
        let filtering = self
            .graph
            .read(cx)
            .menu_filter
            .as_ref()
            .is_some_and(|q| !q.read(cx).value().trim().is_empty());
        let count = if filtering {
            format!("{} \u{b7} {} of {total}", spec.title, rows.len())
        } else {
            format!("{} \u{b7} {total}", spec.title)
        };
        let query = self.graph.read(cx).menu_filter.clone();
        let mut list = div()
            .id("graph-menu")
            .occlude()
            .w(size(spec.width))
            .pt(size(theme::SPACE_8))
            .pb(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .text_size(theme::text(theme::TEXT_TAB))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        this.graph.update(cx, |graph, cx| graph.close_menu(cx));
                        this.graph_focus(window, cx);
                    }
                    "enter" => {
                        let (rows, _) = this.graph_visible_rows(menu, cx);
                        if let Some(first) = rows.first() {
                            this.graph_pick(first, window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }));
        if let Some(query) = query {
            list = list.child(
                div()
                    .id("graph-menu-filter-box")
                    .mx(size(theme::SPACE_8))
                    .h(size(theme::GRAPH_FILTER_HEIGHT))
                    .px(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_7))
                    .bg(color(theme::SUNKEN))
                    .border_1()
                    .border_color(color(theme::PRIMARY))
                    .rounded(size(theme::RADIUS_FILTER))
                    .text_color(color(theme::MUTED))
                    .child(codicon(Codicon::Search, 13., theme::MUTED))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&query)
                                .id("graph-menu-filter")
                                .appearance(false)
                                .px_0()
                                .h(size(theme::GRAPH_FILTER_HEIGHT - 4.))
                                .text_size(theme::text(theme::TEXT_TAB)),
                        ),
                    )
                    .test_support(),
            );
        }
        list = list.child(
            div()
                .id("graph-menu-count")
                .aria_label(count.clone())
                .pt(size(theme::SPACE_8))
                .pb(size(theme::SPACE_4))
                .px(size(theme::SPACE_12))
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::MUTED))
                .child(count)
                .test_support(),
        );
        let mut body = div()
            .id("graph-menu-rows")
            .max_h(size(theme::PICKER_LIST_HEIGHT))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        if rows.is_empty() {
            body = body.child(
                div()
                    .id("graph-menu-none")
                    .pt(size(theme::SPACE_5))
                    .pb(size(theme::SPACE_6))
                    .pl(size(32.))
                    .pr(size(theme::SPACE_12))
                    .text_color(color(theme::MUTED))
                    .child("No matches")
                    .test_support(),
            );
        }
        for row in rows {
            let ListRow {
                id,
                check,
                icon,
                tint,
                name,
                text,
                when,
                ..
            } = row.clone();
            body = body.child(
                div()
                    .id(ElementId::Name(id.into()))
                    .h(size(theme::MENU_ITEM_HEIGHT))
                    .flex_shrink_0()
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::SELECTED)))
                    .child(
                        div()
                            .w(size(theme::SPACE_12))
                            .flex_shrink_0()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::SUCCESS))
                            .child(if check { "\u{2713}" } else { "" }),
                    )
                    .child(codicon(icon, 13., tint))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(tint))
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(theme::FOREGROUND))
                            .child(text),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(theme::text(theme::TEXT_GRAPH_HINT))
                            .text_color(color(theme::MUTED))
                            .child(when),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.graph_pick(&row, window, cx)
                    }))
                    .test_support(),
            );
        }
        list.child(body)
            .child(
                div()
                    .h(px(1.))
                    .my(size(theme::MENU_PADDING))
                    .bg(color(theme::BORDER_STRONG)),
            )
            .child(
                div()
                    .px(size(theme::SPACE_12))
                    .pt(size(3.))
                    .pb(size(theme::SPACE_4))
                    .text_size(theme::text(theme::TEXT_GRAPH_HINT))
                    .line_height(gpui_kit::relative(1.45))
                    .text_color(color(theme::MUTED))
                    .child(spec.hint),
            )
            .test_support()
            .into_any_element()
    }

    /// Closes the open toolbar list on a click anywhere else in the tab.
    fn graph_menu_backdrop(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("graph-menu-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.graph.update(cx, |graph, cx| graph.close_menu(cx))
            }))
            .test_support()
            .into_any_element()
    }

    fn graph_set_filter(&mut self, filter: Vec<String>, cx: &mut Context<Self>) {
        let Some(repo) = self.graph.read(cx).repo else {
            return;
        };
        self.graph_open_repo(repo, Some(filter), cx);
    }

    fn graph_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mono = Fonts::mono(cx);
        let shell = cx.entity();
        let (
            rows,
            lanes_width,
            loading,
            error,
            menu,
            commit_menu,
            branch_menu,
            repo_ready,
            list_state,
        ) = {
            let graph = self.graph.read(cx);
            (
                graph.rows.len(),
                graph.lanes_width,
                graph.loading,
                graph.error.clone(),
                graph.menu,
                graph.commit_menu.clone(),
                graph.branch_menu.clone(),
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
                let (
                    row,
                    lanes_width,
                    selected,
                    mark,
                    diff,
                    near_end,
                    tree_view,
                    folded,
                    files_scroll,
                ) = {
                    let graph = graph.read(cx);
                    let Some(row) = graph.rows.get(at).cloned() else {
                        return div().into_any_element();
                    };
                    (
                        row.clone(),
                        graph.lanes_width,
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
                let line = render_row(at, &row, lanes_width, selected, mark, now, &mono, &shell);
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
                        lanes_width,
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
        let branch_menu =
            branch_menu.map(|(label, id, at)| self.graph_branch_menu(label, id, at, &shell, cx));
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
            .child(render_header(lanes_width))
            .child(list_area)
            .children(menu)
            .children(commit_menu)
            .children(branch_menu)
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
        let (summary, stash, is_head, parents) = self
            .graph
            .read(cx)
            .rows
            .iter()
            .find(|r| r.commit.id == id)
            .map(|r| {
                (
                    r.commit.summary.clone(),
                    r.stash.clone(),
                    r.refs.iter().any(|l| l.kind == RefLabelKind::Head),
                    r.commit.parents.len(),
                )
            })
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
        let (rebase_id, drop_id) = (id.clone(), id.clone());
        let hash = id.clone();
        let text = summary;
        let frame = menu_frame("graph-commit-menu");
        if let Some(mark) = stash {
            let menu = self.graph_stash_menu(frame, id, mark, text, busy, shell);
            return self.graph_menu_overlay(menu, at, cx);
        }
        let menu = frame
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
            .child(commit_menu_item(
                "graph-menu-drop",
                "Drop Commit\u{2026}",
                if parents == 1 {
                    write(Box::new(move |this, window, cx| {
                        this.graph_drop_commit(drop_id.clone(), window, cx)
                    }))
                } else {
                    None
                },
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
                if is_head || stash.is_some() {
                    None
                } else {
                    write(Box::new(move |this, window, cx| {
                        this.graph_rebase(rebase_id.clone(), window, cx)
                    }))
                },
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
        self.graph_menu_overlay(menu, at, cx)
    }

    /// The menu of a right-click on a branch chip (`038`). A remote branch
    /// has Delete Remote Branch and Pull in place of Rename, Delete, Push and
    /// Create Pull Request.
    fn graph_branch_menu(
        &mut self,
        label: RefLabel,
        id: CommitId,
        at: Point<Pixels>,
        shell: &Entity<Shell>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.graph_busy(cx);
        let current = self
            .graph_dialog_facts(&id, cx)
            .map(|(_, _, _, branch)| branch);
        let local = label.kind == RefLabelKind::Branch;
        let is_current = local && current.as_deref() == Some(label.name.as_str());
        let is_head = self
            .graph
            .read(cx)
            .rows
            .iter()
            .find(|r| r.commit.id == id)
            .is_some_and(|r| r.refs.iter().any(|l| l.kind == RefLabelKind::Head));
        let write = |enabled: bool, action: MenuAction| (enabled && !busy).then_some(action);
        let selected = self.graph.read(cx).filter.contains(&label.name);
        let on_branch = current.as_deref().is_some_and(|name| name != "HEAD");
        let current = current.unwrap_or_default();
        let (delete_remote, pull) = (label.name.clone(), label.name.clone());
        let (archive, archive_id) = (label.name.clone(), id.clone());
        let select = label.name.clone();
        let name = label.name.clone();
        let (rename, delete, push, merge) = (name.clone(), name.clone(), name.clone(), name);
        let (checkout, merge_id, rebase_id) = (label.clone(), id.clone(), id);
        let copy = label.name.clone();
        let pull_request = label.name.clone();
        let mut menu = menu_frame("graph-branch-menu").child(commit_menu_item(
            "graph-branch-menu-checkout",
            "Checkout Branch",
            write(
                !is_current,
                Box::new(move |this, window, cx| {
                    this.graph_checkout_branch(checkout.clone(), window, cx)
                }),
            ),
            shell,
        ));
        if local {
            menu = menu
                .child(commit_menu_item(
                    "graph-branch-menu-rename",
                    "Rename Branch\u{2026}",
                    write(
                        true,
                        Box::new(move |this, window, cx| {
                            this.graph_rename_branch(rename.clone(), window, cx)
                        }),
                    ),
                    shell,
                ))
                .child(commit_menu_item(
                    "graph-branch-menu-delete",
                    "Delete Branch\u{2026}",
                    write(
                        !is_current,
                        Box::new(move |this, window, cx| {
                            this.graph_delete_branch(delete.clone(), window, cx)
                        }),
                    ),
                    shell,
                ));
        } else {
            menu = menu.child(commit_menu_item(
                "graph-branch-menu-delete-remote",
                "Delete Remote Branch\u{2026}",
                write(
                    true,
                    Box::new(move |this, window, cx| {
                        this.graph_delete_remote_branch(delete_remote.clone(), window, cx)
                    }),
                ),
                shell,
            ));
        }
        menu = menu
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-branch-menu-merge",
                "Merge into current branch\u{2026}",
                write(
                    !is_current,
                    Box::new(move |this, window, cx| {
                        this.graph_merge_branch(merge.clone(), merge_id.clone(), window, cx)
                    }),
                ),
                shell,
            ))
            .child(commit_menu_item(
                "graph-branch-menu-rebase",
                "Rebase current branch on Branch\u{2026}",
                write(
                    !is_current && !is_head,
                    Box::new(move |this, window, cx| {
                        this.graph_rebase(rebase_id.clone(), window, cx)
                    }),
                ),
                shell,
            ));
        if local {
            menu = menu.child(commit_menu_item(
                "graph-branch-menu-push",
                "Push Branch",
                write(
                    true,
                    Box::new(move |this, window, cx| {
                        this.graph_ref_op(RefOp::Push(push.clone()), window, cx)
                    }),
                ),
                shell,
            ));
            // `031` US2.1: a local chip only; without a remote it says why.
            let repo = self.graph.read(cx).repo.and_then(|ix| {
                let block = self.git.read(cx).repos.get(ix)?;
                Some((block.root.clone(), block.repo.clone()))
            });
            if let Some((root, repo)) = repo {
                let has_remote = repo.remotes().is_ok_and(|r| !r.is_empty());
                menu = menu.child(if has_remote {
                    commit_menu_item(
                        "graph-branch-menu-pull-request",
                        "Create Pull Request\u{2026}",
                        Some(Box::new(move |this, window, cx| {
                            this.graph_close_menu(cx);
                            this.open_pull_request(
                                root.clone(),
                                pull_request.clone(),
                                None,
                                window,
                                cx,
                            )
                        })),
                        shell,
                    )
                } else {
                    menu_item(
                        "graph-branch-menu-pull-request".to_owned(),
                        "Create Pull Request\u{2026}".to_owned(),
                        false,
                    )
                    .opacity(theme::DISABLED_OPACITY)
                    .cursor_default()
                    .tooltip(|window, cx| Tooltip::new("No remote to push to").build(window, cx))
                    .test_support()
                    .into_any_element()
                });
            }
        } else {
            menu = menu.child(commit_menu_item(
                "graph-branch-menu-pull",
                "Pull into current branch\u{2026}",
                write(
                    on_branch,
                    Box::new(move |this, window, cx| {
                        this.graph_pull_branch(pull.clone(), current.clone(), window, cx)
                    }),
                ),
                shell,
            ));
        }
        menu = menu
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-branch-menu-archive",
                "Create Archive",
                write(
                    true,
                    Box::new(move |this, window, cx| {
                        this.graph_archive(archive.clone(), archive_id.clone(), window, cx)
                    }),
                ),
                shell,
            ))
            .child(commit_menu_item(
                "graph-branch-menu-select",
                if selected {
                    "Unselect in Branches Dropdown"
                } else {
                    "Select in Branches Dropdown"
                },
                Some(Box::new(move |this, _, cx| {
                    this.graph_close_menu(cx);
                    this.graph
                        .update(cx, |graph, cx| graph.toggle_filter(&select, cx));
                })),
                shell,
            ));
        let menu = menu.child(menu_rule()).child(commit_menu_item(
            "graph-branch-menu-copy-name",
            "Copy Branch Name to Clipboard",
            Some(Box::new(move |this, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                this.graph_close_menu(cx);
            })),
            shell,
        ));
        self.graph_menu_overlay(menu, at, cx)
    }

    /// The stash entries of the menu (contracts/ui.md Stash menu).
    fn graph_stash_menu(
        &self,
        frame: gpui_kit::Stateful<gpui_kit::Div>,
        id: CommitId,
        mark: StashMark,
        message: String,
        busy: bool,
        shell: &Entity<Shell>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let Some(index) = mark.index() else {
            return frame;
        };
        let stash = StashRef { index, id };
        let op = |kind: StashOp| -> Option<MenuAction> {
            if busy {
                return None;
            }
            let stash = stash.clone();
            Some(Box::new(
                move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                    this.graph_stash_op(kind, stash.clone(), window, cx)
                },
            ))
        };
        let (drop_stash, branch_stash) = (stash.clone(), stash.clone());
        let (name, hash) = (mark.name.clone(), stash.id.0.clone());
        frame
            .child(commit_menu_item(
                "graph-menu-stash-apply",
                "Apply Stash\u{2026}",
                op(StashOp::Apply),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-stash-pop",
                "Pop Stash\u{2026}",
                op(StashOp::Pop),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-stash-drop",
                "Drop Stash\u{2026}",
                (!busy).then(|| {
                    Box::new(
                        move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                            this.graph_drop_stash(drop_stash.clone(), message.clone(), window, cx)
                        },
                    ) as MenuAction
                }),
                shell,
            ))
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-menu-stash-branch",
                "Create Branch from Stash\u{2026}",
                (!busy).then(|| {
                    Box::new(
                        move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                            this.graph_stash_branch(branch_stash.clone(), window, cx)
                        },
                    ) as MenuAction
                }),
                shell,
            ))
            .child(menu_rule())
            .child(commit_menu_item(
                "graph-menu-stash-copy-name",
                "Copy Stash Name to Clipboard",
                Some(Box::new(move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                    this.graph_close_menu(cx);
                })),
                shell,
            ))
            .child(commit_menu_item(
                "graph-menu-stash-copy-hash",
                "Copy Stash Hash to Clipboard",
                Some(Box::new(move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()));
                    this.graph_close_menu(cx);
                })),
                shell,
            ))
    }

    /// The menu over the tab, at the pointer, with a backdrop that closes it.
    fn graph_menu_overlay(
        &mut self,
        menu: gpui_kit::Stateful<gpui_kit::Div>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
                    )
                    .test_support(),
            )
            .child(deferred(
                anchored()
                    .position(at)
                    .anchor(Anchor::TopLeft)
                    .child(menu.test_support()),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, px};

    use coris_git::Head;
    use coris_settings::GraphBranches;

    use super::{filter_label, initial_filter, lanes_width, short_age};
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

    fn row_on(lane: usize, through: &[usize]) -> coris_git::GraphRow {
        coris_git::GraphRow {
            commit: coris_git::CommitInfo {
                id: coris_git::CommitId(format!("{lane}")),
                short_id: String::new(),
                parents: Vec::new(),
                summary: String::new(),
                author: String::new(),
                author_email: String::new(),
                author_kind: coris_git::AuthorKind::Other,
                committer: String::new(),
                committer_email: String::new(),
                time: 0,
                offset_minutes: 0,
                body: String::new(),
            },
            refs: Vec::new(),
            lane,
            color: 0,
            segments: through
                .iter()
                .map(|&lane| coris_git::LaneSegment {
                    from: lane,
                    to: lane,
                    kind: coris_git::SegmentKind::Through,
                    color: 0,
                })
                .collect(),
            stash: None,
        }
    }

    /// Lanes past the design's column widen it instead of running into the
    /// Description column.
    #[test]
    fn graph_column_holds_every_lane() {
        assert_eq!(lanes_width(&[]), theme::GRAPH_CELL_WIDTH);
        assert_eq!(lanes_width(&[row_on(0, &[1])]), theme::GRAPH_CELL_WIDTH);
        let wide = [row_on(0, &[1, 2]), row_on(1, &[0, 6])];
        let last = theme::GRAPH_LANE_X + theme::GRAPH_LANE_SPACING * 6.;
        assert!(lanes_width(&wide) >= last + theme::GRAPH_LANE_X);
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
        assert_eq!(
            height(cx, &o, "graph-row-0"),
            theme::height(theme::GRAPH_ROW_HEIGHT)
        );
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
        // A focused input inside the window, as the composer was.
        click(cx, o.window, "right-tab-Search");
        let input = cx.update(|cx| o.shell.read(cx).search.read(cx).input.clone());
        with(cx, o.window, |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx))
        });
        with(cx, o.window, |window, cx| window.press("ctrl-shift-g", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "graph-view"));
        click(cx, o.window, "center-tab-Chat");
        assert!(!present(cx, o.window, "graph-view"));
        click(cx, o.window, "status-branch");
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

        // While a fetch runs, the button does nothing, and the status bar
        // says it runs (`042`).
        block(cx, &o, |b| {
            b.running = Some(crate::git_panel::Running::Fetch)
        });
        click(cx, o.window, "graph-fetch");
        assert!(!present(cx, o.window, "dialog"));
        assert!(present(cx, o.window, "graph-fetch-spinner"));
        assert_eq!(label(cx, o.window, "status-git-remote"), "Fetching\u{2026}");
        block(cx, &o, |b| {
            b.running = Some(crate::git_panel::Running::Push("main".into()))
        });
        assert_eq!(
            label(cx, o.window, "status-git-remote"),
            "Pushing main\u{2026}"
        );
        block(cx, &o, |b| {
            b.running = Some(crate::git_panel::Running::Local)
        });
        assert!(!present(cx, o.window, "status-git-remote"), "a local call");
        block(cx, &o, |b| b.running = None);

        click(cx, o.window, "graph-fetch");
        trust(cx, &o);
        assert!(block(cx, &o, |b| b.running.is_none()));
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
        // A tick keeps the list open; a second branch adds its history.
        assert!(
            present(cx, o.window, "graph-filter-main"),
            "the list stays open"
        );
        click(cx, o.window, "graph-filter-main");
        assert_eq!(rows(cx, &o).len(), 3);
        assert_eq!(
            o.shell
                .read_with(cx, |s, cx| s.graph.read(cx).filter.clone()),
            ["topic", "main"]
        );
        // Unticking both leaves every branch drawn.
        click(cx, o.window, "graph-filter-topic");
        let summaries: Vec<String> = rows(cx, &o).into_iter().map(|r| r.0).collect();
        assert_eq!(summaries, ["second", "base"]);
        click(cx, o.window, "graph-filter-main");
        assert!(
            o.shell
                .read_with(cx, |s, cx| s.graph.read(cx).filter.is_empty())
        );
        click(cx, o.window, "graph-filter-topic");
        click(cx, o.window, "graph-filter-all");
        assert!(
            !present(cx, o.window, "graph-filter-all"),
            "Show All closes the list"
        );
        assert_eq!(rows(cx, &o).len(), 3);
    }

    // ---- 024: stashes and tags ----

    #[test]
    fn list_rows_match_their_name_and_description() {
        use super::list_matches;
        assert!(list_matches("v1.0", "Release one", ""));
        assert!(list_matches("v1.0", "Release one", "   "));
        assert!(list_matches("v1.0", "Release one", "REL"));
        assert!(list_matches("v1.0", "Release one", "v1."));
        assert!(list_matches("v1.0", "Release one", "v1.0 release"));
        assert!(!list_matches("v1.0", "Release one", "zzz"));
    }

    /// 250 commits on `main` (the first tagged `old`, the last `v1`,
    /// annotated "Release one"), `side` off `main~3`, a remote-tracking
    /// `origin/main`, and two stashes on HEAD: `stash@{1}` "tracked" and
    /// `stash@{0}` "with untracked" (`-u`).
    fn stashes_and_tags(proj: &Path) {
        many(proj, 250);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(proj, &["config", key, value]);
        }
        git(proj, &["tag", "old", "HEAD~249"]);
        git(proj, &["tag", "-a", "v1", "-m", "Release one"]);
        git(proj, &["branch", "side", "HEAD~3"]);
        git(proj, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        write(proj, "f", "y\n");
        git(proj, &["stash", "push", "-q", "-m", "tracked"]);
        write(proj, "n.txt", "n\n");
        git(proj, &["stash", "push", "-q", "-u", "-m", "with untracked"]);
    }

    fn graph_state<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&super::Graph) -> R,
    ) -> R {
        cx.update(|cx| f(o.shell.read(cx).graph.read(cx)))
    }

    fn rev(dir: &Path, name: &str) -> String {
        git(dir, &["rev-parse", &format!("{name}^{{commit}}")])
    }

    #[gpui_kit::test]
    fn the_toolbar_counts_stashes_and_tags_and_its_lists_filter(cx: &mut TestAppContext) {
        let o = open_graph(cx, stashes_and_tags);
        assert_eq!(label(cx, o.window, "graph-stashes"), "Stashes 2");
        assert_eq!(label(cx, o.window, "graph-tags"), "Tags 2");

        click(cx, o.window, "graph-tags");
        let focused = {
            use gpui_kit::Focusable as _;
            let shell = o.shell.clone();
            with(cx, o.window, move |window, cx| {
                let graph = shell.read(cx).graph.read(cx);
                graph
                    .menu_filter
                    .as_ref()
                    .unwrap()
                    .focus_handle(cx)
                    .is_focused(window)
            })
        };
        assert!(focused, "the filter field has focus");
        assert_eq!(label(cx, o.window, "graph-menu-count"), "TAGS \u{b7} 2");
        type_text(cx, &o, "rel");
        assert_eq!(
            label(cx, o.window, "graph-menu-count"),
            "TAGS \u{b7} 1 of 2"
        );
        assert!(present(cx, o.window, "graph-tag-v1"));
        assert!(!present(cx, o.window, "graph-tag-old"));
        type_text(cx, &o, "zzz");
        assert!(present(cx, o.window, "graph-menu-none"));
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "graph-menu"));
        click(cx, o.window, "graph-tags");
        assert_eq!(label(cx, o.window, "graph-menu-count"), "TAGS \u{b7} 2");
        click(cx, o.window, "graph-menu-backdrop");

        click(cx, o.window, "graph-stashes");
        type_text(cx, &o, "untracked");
        assert_eq!(
            label(cx, o.window, "graph-menu-count"),
            "STASHES \u{b7} 1 of 2"
        );
        click(cx, o.window, "graph-menu-backdrop");

        click(cx, o.window, "graph-filter");
        assert!(present(cx, o.window, "graph-filter-origin/main"), "remote");
        type_text(cx, &o, "side");
        let count = label(cx, o.window, "graph-menu-count");
        assert!(count.starts_with("BRANCHES \u{b7} 1 of "), "{count}");
        click(cx, o.window, "graph-menu-backdrop");

        click(cx, o.window, "graph-repo");
        type_text(cx, &o, "zzz");
        assert!(present(cx, o.window, "graph-menu-none"));
        click(cx, o.window, "graph-menu-backdrop");
    }

    #[gpui_kit::test]
    fn a_list_entry_selects_its_commit_loading_or_widening_the_graph(cx: &mut TestAppContext) {
        let o = open_graph(cx, stashes_and_tags);
        let dir = o.dir.path().join("proj");
        let selected = |cx: &mut TestAppContext| graph_state(cx, &o, |g| g.selected.clone());

        // A stash row, loaded.
        click(cx, o.window, "graph-stashes");
        click(cx, o.window, "graph-stash-0");
        assert!(!present(cx, o.window, "graph-menu"));
        assert_eq!(selected(cx).unwrap().0, rev(&dir, "stash@{0}"));

        // A tag beyond the first page.
        assert!(graph_state(cx, &o, |g| g.rows.len()) < 250);
        click(cx, o.window, "graph-tags");
        click(cx, o.window, "graph-tag-old");
        assert_eq!(selected(cx).unwrap().0, rev(&dir, "old"));

        // A tag the branch filter hides: back to Show All.
        click(cx, o.window, "graph-filter");
        click(cx, o.window, "graph-filter-side");
        assert_eq!(graph_state(cx, &o, |g| g.filter.clone()), ["side"]);
        click(cx, o.window, "graph-tags");
        click(cx, o.window, "graph-tag-v1");
        assert!(graph_state(cx, &o, |g| g.filter.is_empty()));
        assert_eq!(selected(cx).unwrap().0, rev(&dir, "v1"));
    }

    /// `main` with `a.txt`; one stash that appends a line to it.
    fn one_stash(proj: &Path) {
        init(proj);
        write(proj, "a.txt", "a\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        write(proj, "a.txt", "a\nwip\n");
        git(proj, &["stash", "push", "-q", "-m", "wip on a"]);
    }

    const STASH: &str = "On main: wip on a";

    fn stash_count(dir: &Path) -> usize {
        git(dir, &["stash", "list"]).lines().count()
    }

    #[gpui_kit::test]
    fn a_stash_row_sits_on_its_base_and_its_menu_has_the_stash_entries(cx: &mut TestAppContext) {
        let o = open_graph(cx, one_stash);
        assert_eq!(row_of(cx, &o, STASH) + 1, row_of(cx, &o, "base"));
        assert!(present(cx, o.window, "graph-stash-chip-stash@{0}"));
        select(cx, &o, STASH);
        assert!(present(cx, o.window, "graph-details-stash"));

        let id = format!("graph-row-{}", row_of(cx, &o, STASH));
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        for item in [
            "graph-menu-stash-apply",
            "graph-menu-stash-pop",
            "graph-menu-stash-drop",
            "graph-menu-stash-branch",
            "graph-menu-stash-copy-name",
            "graph-menu-stash-copy-hash",
        ] {
            assert!(present(cx, o.window, item), "{item}");
        }
        assert!(!present(cx, o.window, "graph-menu-tag"));
        click(cx, o.window, "graph-commit-menu-backdrop");

        // The commit menu starts with its first entry: no id line above it.
        let id = format!("graph-row-{}", row_of(cx, &o, "base"));
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        let top = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, |window, _| window.find(id).bounds().origin.y)
        };
        let gap = top(cx, "graph-menu-tag") - top(cx, "graph-commit-menu");
        assert!(gap <= px(theme::MENU_PADDING + 1.), "{gap:?}");
    }

    #[gpui_kit::test]
    fn apply_keeps_the_stash_and_a_conflicting_pop_keeps_it_too(cx: &mut TestAppContext) {
        let o = open_graph(cx, one_stash);
        let dir = o.dir.path().join("proj");
        // The trust dialog comes first; Cancel runs nothing.
        menu(cx, &o, STASH, "graph-menu-stash-apply");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "a\n");

        menu(cx, &o, STASH, "graph-menu-stash-apply");
        trust(cx, &o);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "a\nwip\n"
        );
        assert_eq!(stash_count(&dir), 1);
        assert!(rows(cx, &o).iter().any(|(s, _)| s == STASH));

        git(&dir, &["checkout", "--", "a.txt"]);
        write(&dir, "a.txt", "a\nother\n");
        git(&dir, &["commit", "-q", "-am", "other"]);
        click(cx, o.window, "graph-refresh");
        menu(cx, &o, STASH, "graph-menu-stash-pop");
        assert_eq!(stash_count(&dir), 1, "a conflict keeps the stash");
        assert!(!git(&dir, &["diff", "--name-only", "--diff-filter=U"]).is_empty());
        assert!(rows(cx, &o).iter().any(|(s, _)| s == STASH));
    }

    #[gpui_kit::test]
    fn pop_and_drop_remove_the_stash_row(cx: &mut TestAppContext) {
        let o = open_graph(cx, one_stash);
        let dir = o.dir.path().join("proj");
        menu(cx, &o, STASH, "graph-menu-stash-drop");
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Drop");
        click(cx, o.window, "dialog-cancel");
        assert_eq!(stash_count(&dir), 1);

        menu(cx, &o, STASH, "graph-menu-stash-pop");
        trust(cx, &o);
        assert_eq!(stash_count(&dir), 0);
        assert!(!rows(cx, &o).iter().any(|(s, _)| s == STASH));

        git(&dir, &["stash", "push", "-q", "-m", "wip on a"]);
        click(cx, o.window, "graph-refresh");
        menu(cx, &o, STASH, "graph-menu-stash-drop");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(stash_count(&dir), 0);
        assert!(!rows(cx, &o).iter().any(|(s, _)| s == STASH));
    }

    #[gpui_kit::test]
    fn create_branch_from_stash_switches_and_drops_it(cx: &mut TestAppContext) {
        let o = open_graph(cx, one_stash);
        let dir = o.dir.path().join("proj");
        menu(cx, &o, STASH, "graph-menu-stash-branch");
        type_in_picker(cx, &o, "from-stash");
        press(cx, &o, "enter");
        trust(cx, &o);
        assert_eq!(git(&dir, &["branch", "--show-current"]), "from-stash");
        assert_eq!(stash_count(&dir), 0);
        assert!(!rows(cx, &o).iter().any(|(s, _)| s == STASH));
    }

    // ---- 026: Git settings ----

    #[gpui_kit::test]
    fn initial_branches_pick_the_filter_when_the_graph_opens(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            two_branches(proj);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "git": { "graph": { "branches": "current" } } }"#,
            );
        });
        assert_eq!(graph_state(cx, &o, |g| g.filter.clone()), ["main"]);
        assert_eq!(label(cx, o.window, "graph-filter"), "main");
        let names: Vec<String> = rows(cx, &o).into_iter().map(|(s, _)| s).collect();
        assert!(!names.contains(&"topic work".to_owned()));

        let o = open_graph(cx, |proj| {
            two_branches(proj);
            git(proj, &["switch", "-q", "topic"]);
            write(
                proj,
                ".coris/settings.json",
                r#"{ "git": { "graph": { "branches": "current_and_main" } } }"#,
            );
        });
        assert_eq!(label(cx, o.window, "graph-filter"), "topic, main");
        // A pick in the toolbar replaces it, and is not written back.
        click(cx, o.window, "graph-filter");
        click(cx, o.window, "graph-filter-all");
        cx.run_until_parked();
        assert!(graph_state(cx, &o, |g| g.filter.is_empty()));
        assert!(
            std::fs::read_to_string(o.proj().join(".coris/settings.json"))
                .unwrap()
                .contains("current_and_main")
        );
    }

    #[test]
    fn initial_filter_names_the_current_and_default_branches() {
        let branch = Head::Branch {
            name: "topic".into(),
            upstream: None,
        };
        let detached = Head::Detached {
            short_id: "abc1234".into(),
        };
        let main = || Some("main".to_owned());
        assert!(initial_filter(GraphBranches::All, Some(&branch), main()).is_empty());
        assert_eq!(
            initial_filter(GraphBranches::Current, Some(&branch), main()),
            ["topic"]
        );
        assert_eq!(
            initial_filter(GraphBranches::Current, Some(&detached), main()),
            ["HEAD"]
        );
        assert_eq!(
            initial_filter(GraphBranches::CurrentAndMain, Some(&branch), main()),
            ["topic", "main"]
        );
        let on_main = Head::Branch {
            name: "main".into(),
            upstream: None,
        };
        assert_eq!(
            initial_filter(GraphBranches::CurrentAndMain, Some(&on_main), main()),
            ["main"]
        );
        assert_eq!(
            initial_filter(GraphBranches::CurrentAndMain, Some(&branch), None),
            ["topic"]
        );
        assert_eq!(filter_label(&[]), "Show All");
        assert_eq!(filter_label(&["a".into(), "b".into()]), "a, b");
    }

    #[gpui_kit::test]
    fn the_gear_opens_git_settings_at_the_folder(cx: &mut TestAppContext) {
        let o = open_graph(cx, forked);
        click(cx, o.window, "graph-settings");
        cx.run_until_parked();
        assert!(present(cx, o.window, "git-page"));
        let (section, scope) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.settings_section, shell.general.scope.clone())
        });
        assert_eq!(section, crate::settings_view::SettingsSection::Git);
        assert_eq!(scope, crate::general_view::GeneralScope::Folder(o.proj()));
        assert!(present(cx, o.window, "git-open-graph"));
        click(cx, o.window, "git-open-graph");
        cx.run_until_parked();
        let center = cx.update(|cx| o.shell.read(cx).center);
        assert_eq!(center, crate::CenterTab::Graph);
        assert!(present(cx, o.window, "graph-settings"));
    }

    // ---- branch menu and Drop Commit (038) ----

    /// A right-click on the chip of branch `name` and a click on `item`.
    fn branch_menu(cx: &mut TestAppContext, o: &Opened, name: &str, item: &str) {
        let id = format!("graph-branch-chip-{name}");
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        click(cx, o.window, item);
        cx.run_until_parked();
    }

    fn branches(proj: &Path) -> String {
        git(proj, &["branch", "--format=%(refname:short)"])
    }

    #[gpui_kit::test]
    fn a_branch_chip_opens_the_branch_menu(cx: &mut TestAppContext) {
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
        git(&proj, &["push", "-q", "origin", "topic"]);
        git(&proj, &["fetch", "-q", "origin"]);
        click(cx, o.window, "graph-refresh");
        for _ in 0..100 {
            if present(cx, o.window, "graph-branch-chip-origin/topic") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
        }

        let id = "graph-branch-chip-topic".to_owned();
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "graph-branch-menu"));
        assert!(!present(cx, o.window, "graph-commit-menu"));
        for item in [
            "checkout",
            "rename",
            "delete",
            "merge",
            "rebase",
            "push",
            "pull-request",
            "archive",
            "select",
            "copy-name",
        ] {
            assert!(
                present(cx, o.window, &format!("graph-branch-menu-{item}")),
                "{item}"
            );
        }
        for item in ["delete-remote", "pull"] {
            assert!(
                !present(cx, o.window, &format!("graph-branch-menu-{item}")),
                "{item}"
            );
        }
        click(cx, o.window, "graph-branch-menu-copy-name");
        assert!(!present(cx, o.window, "graph-branch-menu"));
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("topic"));

        // A remote branch has only the entries that apply to it.
        let id = "graph-branch-chip-origin/topic".to_owned();
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        for item in [
            "checkout",
            "delete-remote",
            "merge",
            "rebase",
            "pull",
            "archive",
            "select",
            "copy-name",
        ] {
            assert!(
                present(cx, o.window, &format!("graph-branch-menu-{item}")),
                "{item}"
            );
        }
        for item in ["rename", "delete", "push", "pull-request"] {
            assert!(
                !present(cx, o.window, &format!("graph-branch-menu-{item}")),
                "{item}"
            );
        }
        // Not by the backdrop: the menu may lie over its center, where a click
        // lands, depending on the order of the rows.
        click(cx, o.window, "graph-branch-menu-copy-name");

        // A right-click beside the chips still opens the commit menu.
        menu(cx, &o, "topic work", "graph-menu-copy-hash");
        assert!(!present(cx, o.window, "graph-branch-menu"));
    }

    #[gpui_kit::test]
    fn the_branch_menu_renames_and_deletes(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        let proj = o.proj();
        branch_menu(cx, &o, "topic", "graph-branch-menu-rename");
        assert_eq!(label(cx, o.window, "dialog-branch-error"), "");
        type_text(cx, &o, "a b");
        assert!(label(cx, o.window, "dialog-branch-error").contains("valid branch name"));
        for _ in 0.."a b".len() {
            press(cx, &o, "backspace");
        }
        type_text(cx, &o, "feature");
        press(cx, &o, "enter");
        trust(cx, &o);
        assert_eq!(branches(&proj), "clash\nfeature\nmain");
        assert!(present(cx, o.window, "graph-branch-chip-feature"));

        // Not merged: a second dialog offers Force Delete.
        branch_menu(cx, &o, "feature", "graph-branch-menu-delete");
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Delete");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Force Delete");
        assert_eq!(branches(&proj), "clash\nfeature\nmain");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(branches(&proj), "clash\nmain");
        assert!(!present(cx, o.window, "graph-branch-chip-feature"));
    }

    #[gpui_kit::test]
    fn the_branch_menu_checks_out_merges_and_pushes(cx: &mut TestAppContext) {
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

        branch_menu(cx, &o, "topic", "graph-branch-menu-merge");
        press(cx, &o, "enter");
        trust(cx, &o);
        assert_eq!(rows(cx, &o)[0].0, "Merge branch 'topic'");

        branch_menu(cx, &o, "topic", "graph-branch-menu-push");
        assert!(
            !present(cx, o.window, "dialog"),
            "{:?}",
            label(cx, o.window, "dialog")
        );
        assert_eq!(
            git(&origin, &["rev-parse", "topic"]),
            git(&proj, &["rev-parse", "topic"])
        );
        assert_eq!(
            git(&proj, &["rev-parse", "--abbrev-ref", "topic@{upstream}"]),
            "origin/topic"
        );

        branch_menu(cx, &o, "clash", "graph-branch-menu-checkout");
        assert_eq!(git(&proj, &["branch", "--show-current"]), "clash");
    }

    #[gpui_kit::test]
    fn the_remote_branch_menu_pulls_and_deletes(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            operations(proj);
            git(proj, &["config", "pull.rebase", "false"]);
            let origin = proj.parent().unwrap().join("origin.git");
            let origin = origin.to_str().unwrap();
            git(proj, &["init", "-q", "--bare", "-b", "main", origin]);
            git(proj, &["remote", "add", "origin", origin]);
            git(proj, &["push", "-q", "origin", "topic"]);
        });
        let proj = o.proj();
        let topic = git(&proj, &["rev-parse", "topic"]);

        branch_menu(cx, &o, "origin/topic", "graph-branch-menu-pull");
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Pull");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        trust(cx, &o);
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(git(&proj, &["rev-parse", "main^2"]), topic);

        // Drawn alone, then deleted: the graph goes back to every branch.
        branch_menu(cx, &o, "origin/topic", "graph-branch-menu-select");
        assert_eq!(graph_state(cx, &o, |g| g.filter.clone()), ["origin/topic"]);
        branch_menu(cx, &o, "origin/topic", "graph-branch-menu-delete-remote");
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Delete");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(git(&proj, &["ls-remote", "origin"]), "");
        assert_eq!(git(&proj, &["rev-parse", "topic"]), topic);
        assert!(!present(cx, o.window, "graph-branch-chip-origin/topic"));
        assert!(graph_state(cx, &o, |g| g.filter.is_empty() && g.error.is_none()));
    }

    #[gpui_kit::test]
    fn the_branch_menu_archives_and_selects(cx: &mut TestAppContext) {
        let o = open_graph(cx, operations);
        let file = o.dir.path().join("picked.zip");

        branch_menu(cx, &o, "topic", "graph-branch-menu-archive");
        let picked = file.clone();
        cx.simulate_new_path_selection(move |_| Some(picked));
        cx.run_until_parked();
        trust(cx, &o);
        assert!(!present(cx, o.window, "dialog"));
        assert!(std::fs::read(&file).unwrap().starts_with(b"PK"));

        // A block that is busy when the save dialog closes is waited for.
        std::fs::remove_file(&file).unwrap();
        branch_menu(cx, &o, "topic", "graph-branch-menu-archive");
        block(cx, &o, |b| b.busy = true);
        let picked = file.clone();
        cx.simulate_new_path_selection(move |_| Some(picked));
        cx.run_until_parked();
        assert!(!file.exists());
        block(cx, &o, |b| b.busy = false);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(60));
        cx.run_until_parked();
        assert!(file.exists());

        let select = "graph-branch-menu-select";
        branch_menu(cx, &o, "topic", select);
        assert_eq!(graph_state(cx, &o, |g| g.filter.clone()), ["topic"]);
        let id = "graph-branch-chip-topic".to_owned();
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, select), "Unselect in Branches Dropdown");
        click(cx, o.window, select);
        cx.run_until_parked();
        assert!(graph_state(cx, &o, |g| g.filter.is_empty()));
    }

    #[gpui_kit::test]
    fn drop_commit_removes_the_commit_from_the_branch(cx: &mut TestAppContext) {
        let o = open_graph(cx, |proj| {
            operations(proj);
            write(proj, "b.txt", "b\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "later"]);
        });
        let proj = o.proj();
        menu(cx, &o, "main changes a", "graph-menu-drop");
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Drop");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        trust(cx, &o);
        assert_eq!(git(&proj, &["log", "--format=%s", "main"]), "later\nbase");
        assert!(!rows(cx, &o).iter().any(|(s, _)| s == "main changes a"));

        // A commit the branch does not hold is refused; nothing changes.
        let head = git(&proj, &["rev-parse", "HEAD"]);
        menu(cx, &o, "topic work", "graph-menu-drop");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(
            present(cx, o.window, "dialog-details"),
            "the failure dialog"
        );
        assert_eq!(git(&proj, &["rev-parse", "HEAD"]), head);
    }
}
