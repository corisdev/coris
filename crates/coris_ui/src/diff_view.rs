//! The diff tab (`specs/021-source-control-review`): one file's change, or
//! every file of a group, in Unified or Split mode, with syntax colors and a
//! hover action bar on each hunk. The unchanged lines between hunks fold
//! into a "N hidden lines" row that opens and closes them. Split shows when the view is wide enough
//! for it, long lines wrap as `editor.word_wrap` says, and the code can be
//! selected and copied.
//!
//! [`Diffs`] owns the open tabs, like `Editors` does for files. A tab reads
//! its diff on the background executor ([`coris_git::Repository::diff`]),
//! shows the rows at once and fills in the colors when the highlighter is
//! done. [`Shell`] draws the tab and routes the hunk actions through the git
//! panel, so they share its trust check, busy state and error dialog.

use std::cell::Cell;
use std::collections::HashSet;
use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak};

use coris_git::{CommitId, DiffSide, FileDiff, Gap, GitError, Group, LineKind, Repository};
use coris_project::doc::language_for;
use gpui_kit::base::SelectableText;
use gpui_kit::base::input::Rope;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    canvas, div, list, px,
};

use crate::dialog::{self, Destructive};
use crate::git_panel::{HunkOp, OpenDiff, RepoId, icon_button, path_id};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

/// Identifies an open diff tab while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DiffId(pub usize);

/// Unified or Split, one choice for every tab for the session. Split is
/// the default; a tab narrower than [`theme::DIFF_SPLIT_MIN_WIDTH`] shows
/// Unified whatever the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffMode {
    Unified,
    #[default]
    Split,
}

/// What a tab shows; one tab per key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffKey {
    File {
        root: PathBuf,
        path: PathBuf,
        side: DiffSide,
    },
    Group {
        root: PathBuf,
        side: DiffSide,
    },
    /// A commit against its first parent, read for the details row of the
    /// Git Graph tab; it has no tab of its own.
    Commit {
        root: PathBuf,
        id: CommitId,
    },
    /// One file of a commit against its first parent, in a tab of its own.
    CommitFile {
        root: PathBuf,
        id: CommitId,
        path: PathBuf,
    },
    /// A conflicted file's base against one side, from the merge editor
    /// (`032` US4.2); the texts come with it.
    Compare {
        root: PathBuf,
        path: PathBuf,
        side: coris_git::Side,
        base: String,
        other: String,
    },
    /// Two versions of a file from the Timeline view (`034`), read before
    /// the tab opens; `None` is an absent side. `root` is the folder the
    /// file is shown under.
    Texts {
        root: PathBuf,
        path: PathBuf,
        title: String,
        old: Option<String>,
        new: Option<String>,
    },
    /// Every change a session's agent made, each kept, rejected or not yet
    /// decided (`030` User Story 3); `root` is its working directory. The
    /// Shell fills it from the session's review store.
    Review {
        root: PathBuf,
        session: coris_agent::SessionId,
    },
}

impl DiffKey {
    pub fn root(&self) -> &Path {
        match self {
            DiffKey::File { root, .. }
            | DiffKey::Group { root, .. }
            | DiffKey::Commit { root, .. }
            | DiffKey::CommitFile { root, .. }
            | DiffKey::Compare { root, .. }
            | DiffKey::Texts { root, .. }
            | DiffKey::Review { root, .. } => root,
        }
    }

    pub fn side(&self) -> DiffSide {
        match self {
            DiffKey::File { side, .. } | DiffKey::Group { side, .. } => *side,
            DiffKey::Commit { .. }
            | DiffKey::CommitFile { .. }
            | DiffKey::Compare { .. }
            | DiffKey::Texts { .. } => DiffSide::Commit,
            DiffKey::Review { .. } => DiffSide::Proposed,
        }
    }

    /// Whether the new side of a file is the file as it is now, line for line
    /// unless it was changed since (`078` FR-001). `unstaged`: the file has
    /// changes that are not staged.
    pub fn shows_file_now(&self, unstaged: bool) -> bool {
        match self {
            DiffKey::File { side, .. } | DiffKey::Group { side, .. } => match side {
                DiffSide::Unstaged => true,
                DiffSide::Staged => !unstaged,
                DiffSide::Commit | DiffSide::Proposed => false,
            },
            DiffKey::Review { .. } => true,
            DiffKey::Commit { .. }
            | DiffKey::CommitFile { .. }
            | DiffKey::Compare { .. }
            | DiffKey::Texts { .. } => false,
        }
    }

    /// Shown as a list of files, each under its name.
    fn grouped(&self) -> bool {
        !matches!(
            self,
            DiffKey::File { .. }
                | DiffKey::CommitFile { .. }
                | DiffKey::Compare { .. }
                | DiffKey::Texts { .. }
                | DiffKey::Review { .. }
        )
    }
}

/// One drawn row; line and hunk positions index into [`DiffData::diffs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayRow {
    /// The file's name, in group tabs.
    FileHeader {
        file: usize,
    },
    /// "and N more files": a commit with more files than are read.
    More {
        count: usize,
    },
    HunkHeader {
        file: usize,
        hunk: usize,
    },
    /// "N hidden lines": gap `gap` of [`DiffData::gaps`], open or not.
    Gap {
        file: usize,
        gap: usize,
        open: bool,
    },
    /// A line of an open gap, in both columns in Split.
    Hidden {
        file: usize,
        gap: usize,
        line: usize,
    },
    Unified {
        file: usize,
        hunk: usize,
        line: usize,
    },
    Split {
        file: usize,
        hunk: usize,
        left: Option<usize>,
        right: Option<usize>,
    },
    Binary {
        file: usize,
    },
    Empty,
}

/// The open gaps of a tab, by file path and the gap's first new line, so
/// they stay open when the diff is read again.
type OpenGaps = HashSet<(PathBuf, u32)>;

fn gap_key(diffs: &[FileDiff], gaps: &[Vec<Gap>], file: usize, gap: usize) -> (PathBuf, u32) {
    let first = gaps[file][gap]
        .lines
        .first()
        .and_then(|l| l.new_no)
        .unwrap_or_default();
    (diffs[file].path.clone(), first)
}

/// What sizes a tab's rows besides its data: the mode, the wrap and the
/// signature of the comments and the peek.
type Layout = (DiffMode, bool, u64);

/// Highlight colors of both sides of one file, as byte ranges of its texts.
#[derive(Debug, Clone, Default)]
pub struct FileStyles {
    old: Vec<(Range<usize>, Hsla)>,
    new: Vec<(Range<usize>, Hsla)>,
}

/// What a tab draws; replaced as a whole when a read, the colors or an
/// opened gap arrive.
#[derive(Debug, Default)]
pub struct DiffData {
    pub diffs: Vec<FileDiff>,
    styles: Vec<FileStyles>,
    /// Per file, the unchanged lines its hunks leave out.
    gaps: Vec<Vec<Gap>>,
    unified: Vec<DisplayRow>,
    split: Vec<DisplayRow>,
    grouped: bool,
    /// Files left out of `diffs`; a last row says so.
    more: usize,
    /// The turn of each file, in a review.
    turns: Vec<u32>,
}

/// A character of a diff's code, clicked: the commands that look up a name
/// act on it (`078` FR-013).
#[derive(Debug, Clone, PartialEq)]
pub struct CodePlace {
    /// In a review, where a file has one diff for each turn.
    pub turn: Option<u32>,
    /// As in its [`FileDiff`].
    pub path: PathBuf,
    /// On a removed line, or in the left half of Split.
    pub old_side: bool,
    /// From 1, on its side.
    pub line: u32,
    /// Bytes into the line.
    pub at: usize,
    /// Under the name there, from the corner of the line's code.
    pub under: gpui_kit::Point<gpui_kit::Pixels>,
}

impl DiffData {
    fn new(diffs: Vec<FileDiff>, grouped: bool) -> Self {
        Self::with_more(diffs, grouped, 0, &OpenGaps::new())
    }

    /// `more` files were left out of `diffs`; the gaps in `open` show.
    fn with_more(diffs: Vec<FileDiff>, grouped: bool, more: usize, open: &OpenGaps) -> Self {
        let gaps = diffs.iter().map(FileDiff::gaps).collect();
        Self::build(diffs, Vec::new(), gaps, grouped, more, open)
    }

    /// The same diffs with the gaps in `open` shown.
    fn reopened(&self, open: &OpenGaps) -> Self {
        Self::build(
            self.diffs.clone(),
            self.styles.clone(),
            self.gaps.clone(),
            self.grouped,
            self.more,
            open,
        )
    }

    fn build(
        diffs: Vec<FileDiff>,
        styles: Vec<FileStyles>,
        gaps: Vec<Vec<Gap>>,
        grouped: bool,
        more: usize,
        open: &OpenGaps,
    ) -> Self {
        let is_open = |file: usize, gap: usize| open.contains(&gap_key(&diffs, &gaps, file, gap));
        let mut unified = unified_rows(&diffs, &gaps, grouped, &is_open);
        let mut split = split_rows(&diffs, &gaps, grouped, &is_open);
        if more > 0 {
            for rows in [&mut unified, &mut split] {
                rows.retain(|r| *r != DisplayRow::Empty);
                rows.push(DisplayRow::More { count: more });
            }
        }
        Self {
            unified,
            split,
            styles,
            gaps,
            diffs,
            grouped,
            more,
            turns: Vec::new(),
        }
    }

    /// The file `place` is in.
    pub(crate) fn file_of(&self, place: &CodePlace) -> Option<usize> {
        let mut files = self.diffs.iter().enumerate();
        files.find_map(|(file, d)| {
            let same = d.path == place.path && self.turns.get(file).copied() == place.turn;
            same.then_some(file)
        })
    }

    /// The text `place` is in.
    pub(crate) fn text_of(&self, place: &CodePlace) -> Option<&str> {
        let diff = &self.diffs[self.file_of(place)?];
        match place.old_side {
            true => diff.old_text.as_deref(),
            false => diff.new_text.as_deref(),
        }
    }

    /// `place` in `now`, the same diff read again; `None` when its line is
    /// gone.
    pub(crate) fn follow(&self, place: &CodePlace, now: &DiffData) -> Option<CodePlace> {
        let (then, text) = (self.text_of(place)?, now.text_of(place)?);
        let line = place.line as usize - 1;
        let line = match then == text {
            true => line,
            false => coris_git::line_now(then, text, line)?,
        };
        Some(CodePlace {
            line: line as u32 + 1,
            ..place.clone()
        })
    }

    /// The row that shows `place`.
    pub(crate) fn row_of(&self, place: &CodePlace, mode: DiffMode) -> Option<usize> {
        let at = self.file_of(place)?;
        let is_it = |l: &coris_git::DiffLine, left: bool| {
            shown_line(l, left) == Some((place.old_side, place.line))
        };
        self.rows(mode).iter().position(|row| match *row {
            DisplayRow::Unified { file, hunk, line } => {
                file == at && is_it(&self.diffs[file].hunks[hunk].lines[line], false)
            }
            DisplayRow::Hidden { file, gap, line } => {
                file == at && is_it(&self.gaps[file][gap].lines[line], false)
            }
            DisplayRow::Split {
                file,
                hunk,
                left,
                right,
            } => {
                let lines = &self.diffs[file].hunks[hunk].lines;
                file == at
                    && (left.is_some_and(|l| is_it(&lines[l], true))
                        || right.is_some_and(|r| is_it(&lines[r], false)))
            }
            _ => false,
        })
    }

    /// The row of the header of change `(file, hunk)`.
    pub(crate) fn header_of(&self, file: usize, hunk: usize, mode: DiffMode) -> Option<usize> {
        let mut rows = self.rows(mode).iter();
        rows.position(|r| *r == DisplayRow::HunkHeader { file, hunk })
    }

    /// The start of the line that `row` shows, if it shows one.
    fn place_of(&self, row: &DisplayRow) -> Option<CodePlace> {
        let (file, line, left) = match *row {
            DisplayRow::Unified { file, hunk, line } => {
                (file, &self.diffs[file].hunks[hunk].lines[line], false)
            }
            DisplayRow::Hidden { file, gap, line } => {
                (file, &self.gaps[file][gap].lines[line], false)
            }
            DisplayRow::Split {
                file,
                hunk,
                left,
                right,
            } => {
                let lines = &self.diffs[file].hunks[hunk].lines;
                (file, &lines[right.or(left)?], right.is_none())
            }
            _ => return None,
        };
        let (old_side, line) = shown_line(line, left)?;
        Some(CodePlace {
            turn: self.turns.get(file).copied(),
            path: self.diffs[file].path.clone(),
            old_side,
            line,
            at: 0,
            under: gpui_kit::Point::default(),
        })
    }

    /// The gap that holds `place`, folded or not.
    fn gap_of(&self, place: &CodePlace) -> Option<(usize, usize)> {
        let file = self.file_of(place)?;
        let mut gaps = self.gaps.get(file)?.iter();
        let is_it = |l: &coris_git::DiffLine| l.new_no == Some(place.line);
        let gap = gaps.position(|g| !place.old_side && g.lines.iter().any(is_it))?;
        Some((file, gap))
    }

    pub(crate) fn rows(&self, mode: DiffMode) -> &[DisplayRow] {
        match mode {
            DiffMode::Unified => &self.unified,
            DiffMode::Split => &self.split,
        }
    }
}

/// How far a view looks for a line that is still there when its diff was
/// read again.
const ROWS_TRIED: usize = 20;

/// Whether a line is of the old side where it is drawn, and its number there.
/// `left`: in the left half of Split.
fn shown_line(line: &coris_git::DiffLine, left: bool) -> Option<(bool, u32)> {
    let old = left || line.kind == LineKind::Removed;
    let number = if old { line.old_no } else { line.new_no };
    number.map(|n| (old, n))
}

pub struct DiffTab {
    pub id: DiffId,
    pub key: DiffKey,
    /// `None` for a tab whose texts came with its key.
    pub(crate) repo: Option<Arc<dyn Repository>>,
    pub data: Arc<DiffData>,
    pub busy: bool,
    pub error: Option<String>,
    generation: u64,
    /// The rows' list; rows wrap, so they differ in height.
    list: ListState,
    /// What the list was last sized for. The `Weak` keeps the data's address
    /// from being reused, so new data never passes for it.
    shown: Cell<Option<(Weak<DiffData>, Layout)>>,
    /// Narrower than Split needs, as last painted.
    narrow: bool,
    /// The gaps the user opened.
    opened: OpenGaps,
    /// Collapse Unchanged Regions (`041`): on, the gaps start folded; off,
    /// every gap shows.
    pub collapsed: bool,
    /// The change Previous/Next Change landed on or a click chose, by file
    /// and hunk (`041`): what Stage Selected Ranges and the line commit act
    /// on.
    pub current: Option<(usize, usize)>,
    /// The character last clicked in the code (`078`).
    pub place: Option<CodePlace>,
    /// A Review tab's changes in the order drawn (`030`).
    pub review: Vec<ReviewItem>,
    /// The review store's revision the rows were built from, and the
    /// session's title for the tab label.
    pub(crate) review_revision: Option<u64>,
    pub(crate) review_title: String,
    /// Takes the keys while the tab has focus (`030` R11).
    pub(crate) focus: gpui_kit::FocusHandle,
}

/// One change of a Review tab: which hunk of which file of
/// [`DiffData::diffs`] draws it, and its decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewItem {
    pub at: coris_agent::ChangeRef,
    pub file: usize,
    pub hunk: usize,
    pub state: coris_agent::HunkState,
}

impl DiffTab {
    /// Takes the diff read again, drawn in `mode`: the lines in view and the
    /// place clicked stay.
    fn replace(&mut self, data: Arc<DiffData>, mode: DiffMode) {
        let old = std::mem::replace(&mut self.data, data);
        let top = self.list.logical_scroll_top();
        // The first line of code in view that is still there.
        let rows = old.rows(mode).iter().enumerate().skip(top.item_ix);
        let mut still = rows.take(ROWS_TRIED).filter_map(|(at, row)| {
            let place = old.place_of(row)?;
            let now = self.data.row_of(&old.follow(&place, &self.data)?, mode)?;
            Some((now + top.item_ix).saturating_sub(at))
        });
        if let Some(item_ix) = still.next().filter(|now| *now != top.item_ix) {
            self.list.scroll_to(ListOffset { item_ix, ..top });
        }
        let place = self.place.take();
        self.place = place.and_then(|p| old.follow(&p, &self.data));
    }

    pub(crate) fn list(&self) -> &ListState {
        &self.list
    }

    /// Puts `row` at the top, also before the rows were ever drawn.
    pub(crate) fn scroll_to_row(&self, row: usize, mode: DiffMode) {
        let rows = self.data.rows(mode).len();
        if self.list.item_count() != rows {
            self.list.reset(rows);
        }
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
    }

    /// "<file> (Working Tree)", "<file> (Index)", "Changes", "Staged Changes".
    pub fn label(&self) -> String {
        match &self.key {
            DiffKey::File { path, side, .. } => {
                let name = path
                    .file_name()
                    .map_or_else(|| path_id(path), |n| n.to_string_lossy().into_owned());
                match side {
                    DiffSide::Unstaged => format!("{name} (Working Tree)"),
                    DiffSide::Staged | DiffSide::Commit => format!("{name} (Index)"),
                    DiffSide::Proposed => format!("{name} (Proposed)"),
                }
            }
            DiffKey::Group { side, .. } => match side {
                DiffSide::Unstaged => Group::Unstaged.title().to_owned(),
                DiffSide::Staged | DiffSide::Commit | DiffSide::Proposed => {
                    Group::Staged.title().to_owned()
                }
            },
            DiffKey::Commit { id, .. } => format!("Commit {}", short(id)),
            DiffKey::CommitFile { id, path, .. } => {
                let name = path
                    .file_name()
                    .map_or_else(|| path_id(path), |n| n.to_string_lossy().into_owned());
                format!("{name} ({})", short(id))
            }
            DiffKey::Compare { path, side, .. } => {
                let name = path
                    .file_name()
                    .map_or_else(|| path_id(path), |n| n.to_string_lossy().into_owned());
                format!("{name} (Base \u{2194} {})", side_name(*side))
            }
            DiffKey::Texts { title, .. } => title.clone(),
            DiffKey::Review { .. } => format!("Review \u{b7} {}", self.review_title),
        }
    }
}

fn side_name(side: coris_git::Side) -> &'static str {
    match side {
        coris_git::Side::Incoming => "Incoming",
        coris_git::Side::Current => "Current",
    }
}

/// The first 7 characters of a commit id.
pub(crate) fn short(id: &CommitId) -> &str {
    id.0.get(..7).unwrap_or(&id.0)
}

/// The open diff tabs.
#[derive(Default)]
pub struct Diffs {
    tabs: Vec<DiffTab>,
    pub mode: DiffMode,
    next: usize,
    /// Whitespace changes are left out (`041`, Show Leading/Trailing
    /// Whitespace Differences off); for every tab, as in VS Code.
    pub ignore_whitespace: bool,
    /// The More Actions menu: its tab, where it opens, and the submenu
    /// open in it (`041`).
    pub(crate) menu: Option<crate::diff_toolbar::OpenMenu>,
}

impl Diffs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tabs(&self) -> &[DiffTab] {
        &self.tabs
    }

    pub fn tab(&self, id: DiffId) -> Option<&DiffTab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    /// Opens the tab for `key`, or the one that exists, and reads it.
    pub fn open(
        &mut self,
        key: DiffKey,
        repo: Arc<dyn Repository>,
        cx: &mut Context<Self>,
    ) -> DiffId {
        self.open_with(key, Some(repo), cx)
    }

    /// Opens a [`DiffKey::Texts`] tab, which reads no repository.
    pub fn open_texts(&mut self, key: DiffKey, cx: &mut Context<Self>) -> DiffId {
        self.open_with(key, None, cx)
    }

    fn open_with(
        &mut self,
        key: DiffKey,
        repo: Option<Arc<dyn Repository>>,
        cx: &mut Context<Self>,
    ) -> DiffId {
        let id = match self.tabs.iter().find(|t| t.key == key) {
            Some(tab) => tab.id,
            None => {
                let id = DiffId(self.next);
                self.next += 1;
                let grouped = key.grouped();
                self.tabs.push(DiffTab {
                    id,
                    key,
                    repo,
                    data: Arc::new(DiffData::new(Vec::new(), grouped)),
                    busy: false,
                    error: None,
                    generation: 0,
                    list: ListState::new(0, ListAlignment::Top, px(theme::DIFF_LIST_OVERDRAW)),
                    shown: Cell::new(None),
                    narrow: false,
                    opened: OpenGaps::new(),
                    collapsed: true,
                    current: None,
                    place: None,
                    review: Vec::new(),
                    review_revision: None,
                    review_title: String::new(),
                    focus: cx.focus_handle(),
                });
                id
            }
        };
        self.read(id, cx);
        id
    }

    pub fn close(&mut self, id: DiffId, cx: &mut Context<Self>) {
        self.tabs.retain(|t| t.id != id);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    /// Opens or closes gap `gap` of file `file`.
    pub(crate) fn toggle_gap(
        &mut self,
        id: DiffId,
        file: usize,
        gap: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if tab.data.gaps.get(file).is_none_or(|g| gap >= g.len()) {
            return;
        }
        let key = gap_key(&tab.data.diffs, &tab.data.gaps, file, gap);
        if !tab.opened.remove(&key) {
            tab.opened.insert(key);
        }
        tab.data = Arc::new(tab.data.reopened(&tab.opened));
        cx.notify();
    }

    pub(crate) fn set_place(&mut self, id: DiffId, place: CodePlace, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.place = Some(place);
            cx.notify();
        }
    }

    /// Opens the gap that hides `place`, if one does.
    pub(crate) fn uncover(&mut self, id: DiffId, place: &CodePlace, cx: &mut Context<Self>) {
        let gap = self.tab(id).and_then(|t| t.data.gap_of(place));
        if let Some((file, gap)) = gap {
            self.toggle_gap(id, file, gap, cx);
        }
    }

    /// The mode tab `tab` is drawn in.
    pub(crate) fn mode_of(&self, tab: &DiffTab) -> DiffMode {
        // A Review tab draws its changes one under another (`030`).
        match tab.narrow || matches!(tab.key, DiffKey::Review { .. }) {
            true => DiffMode::Unified,
            false => self.mode,
        }
    }

    /// Collapse Unchanged Regions on or off for tab `id` (`041`).
    pub fn set_collapsed(&mut self, id: DiffId, on: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        tab.collapsed = on;
        tab.opened = if on {
            OpenGaps::new()
        } else {
            all_gaps(&tab.data)
        };
        tab.data = Arc::new(tab.data.reopened(&tab.opened));
        cx.notify();
    }

    /// Show Leading/Trailing Whitespace Differences, for every tab: each is
    /// read again (`041`).
    pub fn set_ignore_whitespace(&mut self, on: bool, cx: &mut Context<Self>) {
        self.ignore_whitespace = on;
        let ids: Vec<DiffId> = self.tabs.iter().map(|t| t.id).collect();
        for id in ids {
            self.read(id, cx);
        }
    }

    /// The changes of tab `id` in order, by file and hunk.
    fn changes(&self, id: DiffId) -> Vec<(usize, usize)> {
        self.tab(id).map_or_else(Vec::new, |tab| {
            tab.data
                .diffs
                .iter()
                .enumerate()
                .flat_map(|(file, d)| (0..d.hunks.len()).map(move |hunk| (file, hunk)))
                .collect()
        })
    }

    pub fn has_changes(&self, id: DiffId) -> bool {
        !self.changes(id).is_empty()
    }

    /// Previous (`step` -1) or Next (+1) Change, wrapping; the list scrolls
    /// to its header (`041`).
    pub fn go_to_change(&mut self, id: DiffId, step: isize, cx: &mut Context<Self>) {
        let changes = self.changes(id);
        let mode = self.mode;
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        let n = changes.len() as isize;
        let at = match tab
            .current
            .and_then(|c| changes.iter().position(|x| *x == c))
        {
            Some(at) => (at as isize + step).rem_euclid(n),
            None if step < 0 => n - 1,
            None => 0,
        };
        let (file, hunk) = changes[at as usize];
        tab.current = Some((file, hunk));
        let mode = if tab.narrow { DiffMode::Unified } else { mode };
        if let Some(row) = tab
            .data
            .rows(mode)
            .iter()
            .position(|r| *r == DisplayRow::HunkHeader { file, hunk })
        {
            tab.list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }

    /// A click on a line of change `(file, hunk)` makes it the current one.
    fn select_change(&mut self, id: DiffId, file: usize, hunk: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.current = Some((file, hunk));
            cx.notify();
        }
    }

    /// The tab was painted `narrow`er than Split needs, or not.
    fn set_narrow(&mut self, id: DiffId, narrow: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
            && tab.narrow != narrow
        {
            tab.narrow = narrow;
            cx.notify();
        }
    }

    /// Reads again every tab of the repository at `root`.
    pub fn reload_root(&mut self, root: &Path, cx: &mut Context<Self>) {
        let ids: Vec<DiffId> = self
            .tabs
            .iter()
            .filter(|t| t.key.root() == root)
            .map(|t| t.id)
            .collect();
        for id in ids {
            self.read(id, cx);
        }
    }

    fn read(&mut self, id: DiffId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        // A Review tab's rows come from the session (`set_review`).
        if matches!(tab.key, DiffKey::Review { .. }) {
            return;
        }
        tab.busy = true;
        tab.generation += 1;
        let generation = tab.generation;
        let (repo, key) = (tab.repo.clone(), tab.key.clone());
        let ignore_whitespace = self.ignore_whitespace;
        let task = cx.background_executor().spawn(async move {
            read_diffs(repo.as_deref(), &key).map(|(diffs, more)| match ignore_whitespace {
                true => (
                    diffs.iter().map(FileDiff::ignoring_whitespace).collect(),
                    more,
                ),
                false => (diffs, more),
            })
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let to_color = this
                .update(cx, |this, cx| this.finish(id, generation, result, cx))
                .ok()
                .flatten();
            let Some(diffs) = to_color else { return };
            this.update(cx, |this, cx| this.color(id, generation, diffs, cx))
                .ok();
        })
        .detach();
    }

    /// A Review tab's changes (`030` R7): one file per turn and path, and
    /// per change its header, with its lines while undecided. The focused
    /// change stays focused.
    pub(crate) fn set_review(
        &mut self,
        id: DiffId,
        diffs: Vec<FileDiff>,
        items: Vec<ReviewItem>,
        revision: u64,
        title: String,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let focused = tab.current.and_then(|c| {
            tab.review
                .iter()
                .find(|i| (i.file, i.hunk) == c)
                .map(|i| i.at.clone())
        });
        let mut rows = Vec::new();
        for item in &items {
            rows.push(DisplayRow::HunkHeader {
                file: item.file,
                hunk: item.hunk,
            });
            if item.state == coris_agent::HunkState::Pending {
                let count = diffs[item.file].hunks[item.hunk].lines.len();
                rows.extend((0..count).map(|line| DisplayRow::Unified {
                    file: item.file,
                    hunk: item.hunk,
                    line,
                }));
            }
        }
        if rows.is_empty() {
            rows.push(DisplayRow::Empty);
        }
        tab.current =
            focused.and_then(|at| items.iter().find(|i| i.at == at).map(|i| (i.file, i.hunk)));
        tab.review = items;
        tab.review_revision = Some(revision);
        tab.review_title = title;
        tab.busy = false;
        tab.error = None;
        tab.generation += 1;
        let generation = tab.generation;
        let to_color = diffs.clone();
        let mut turns = vec![0; diffs.len()];
        for item in &tab.review {
            turns[item.file] = item.at.turn;
        }
        let data = Arc::new(DiffData {
            gaps: vec![Vec::new(); diffs.len()],
            diffs,
            styles: Vec::new(),
            unified: rows.clone(),
            split: rows,
            grouped: false,
            more: 0,
            turns,
        });
        tab.replace(data, DiffMode::Unified);
        cx.notify();
        self.color(id, generation, to_color, cx);
    }

    /// Focuses change `(file, hunk)` of a Review tab and scrolls to it.
    pub(crate) fn focus_change(
        &mut self,
        id: DiffId,
        file: usize,
        hunk: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        tab.current = Some((file, hunk));
        if let Some(row) = tab.data.header_of(file, hunk, DiffMode::Unified) {
            tab.scroll_to_row(row, DiffMode::Unified);
        }
        cx.notify();
    }

    /// Takes a finished read; returns the diffs to color when it is current.
    fn finish(
        &mut self,
        id: DiffId,
        generation: u64,
        result: Result<(Vec<FileDiff>, usize), GitError>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<FileDiff>> {
        let mode = self.mode_of(self.tab(id)?);
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        if tab.generation != generation {
            return None;
        }
        tab.busy = false;
        cx.notify();
        match result {
            Ok((diffs, more)) => {
                tab.error = None;
                let grouped = tab.key.grouped();
                let to_color = diffs.clone();
                let data = DiffData::with_more(diffs, grouped, more, &tab.opened);
                tab.replace(Arc::new(data), mode);
                if !tab.collapsed {
                    tab.opened = all_gaps(&tab.data);
                    tab.data = Arc::new(tab.data.reopened(&tab.opened));
                }
                let changes = &tab.data.diffs;
                if tab
                    .current
                    .is_some_and(|(f, h)| changes.get(f).is_none_or(|d| h >= d.hunks.len()))
                {
                    tab.current = None;
                }
                Some(to_color)
            }
            Err(error) => {
                tab.error = Some(error.to_string());
                None
            }
        }
    }

    /// Works out the syntax colours of `diffs`, those of tab `id`.
    fn color(&mut self, id: DiffId, generation: u64, diffs: Vec<FileDiff>, cx: &mut Context<Self>) {
        let theme = cx.theme().highlight_theme.clone();
        let styles = cx
            .background_executor()
            .spawn(async move { diffs.iter().map(|d| highlight(d, &theme)).collect() });
        cx.spawn(async move |this, cx| {
            let styles = styles.await;
            this.update(cx, |this, cx| this.apply_styles(id, generation, styles, cx))
                .ok();
        })
        .detach();
    }

    pub(crate) fn remeasure(&self) {
        for tab in &self.tabs {
            tab.list.remeasure();
        }
    }

    /// Colours every tab again, after the theme changed.
    pub(crate) fn recolor(&mut self, cx: &mut Context<Self>) {
        // A tab being read takes its colours after that.
        let tabs: Vec<_> = self
            .tabs
            .iter_mut()
            .filter(|t| !t.busy)
            .map(|t| {
                // Colours still being worked out are the old theme's.
                t.generation += 1;
                (t.id, t.generation, t.data.diffs.clone())
            })
            .collect();
        for (id, generation, diffs) in tabs {
            self.color(id, generation, diffs, cx);
        }
    }

    fn apply_styles(
        &mut self,
        id: DiffId,
        generation: u64,
        styles: Vec<FileStyles>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if tab.generation != generation {
            return;
        }
        let old = &tab.data;
        tab.data = Arc::new(DiffData {
            diffs: old.diffs.clone(),
            styles,
            gaps: old.gaps.clone(),
            unified: old.unified.clone(),
            split: old.split.clone(),
            grouped: old.grouped,
            more: old.more,
            turns: old.turns.clone(),
        });
        cx.notify();
    }
}

/// The diffs of a tab: one file, or every file of the group in status order.
fn read_diffs(
    repo: Option<&dyn Repository>,
    key: &DiffKey,
) -> Result<(Vec<FileDiff>, usize), GitError> {
    let repo = || repo.ok_or(GitError::Unsupported);
    match key {
        DiffKey::Texts { path, old, new, .. } => Ok((
            vec![coris_git::diff_texts(path, old.as_deref(), new.as_deref())],
            0,
        )),
        DiffKey::File { path, side, .. } => Ok((vec![repo()?.diff(path, *side)?], 0)),
        DiffKey::Commit { id, .. } => {
            let read = repo()?.commit_diffs(id)?;
            let more = read.total_files.saturating_sub(read.files.len());
            Ok((read.files, more))
        }
        DiffKey::Compare {
            path, base, other, ..
        } => Ok((
            vec![coris_git::diff_texts(path, Some(base), Some(other))],
            0,
        )),
        DiffKey::CommitFile { id, path, .. } => {
            let mut files = repo()?.commit_diffs(id)?.files;
            files.retain(|f| f.path == *path);
            Ok((files, 0))
        }
        DiffKey::Review { .. } => Ok((Vec::new(), 0)),
        DiffKey::Group { side, .. } => {
            let wanted = match side {
                DiffSide::Unstaged => Group::Unstaged,
                DiffSide::Staged | DiffSide::Commit | DiffSide::Proposed => Group::Staged,
            };
            let mut out = Vec::new();
            for change in repo()?.status()?.changes {
                if coris_git::group(&change) == wanted {
                    out.push(repo()?.diff(&change.path, *side)?);
                }
            }
            Ok((out, 0))
        }
    }
}

/// Syntax colors of both texts of a file.
fn highlight(diff: &FileDiff, theme: &HighlightTheme) -> FileStyles {
    let colors = |text: &Option<String>| -> Vec<(Range<usize>, Hsla)> {
        let Some(text) = text else { return Vec::new() };
        let mut highlighter = SyntaxHighlighter::new(language_for(&diff.path));
        highlighter.update(None, &Rope::from(text.as_str()), None);
        let mut found: Vec<(Range<usize>, Hsla)> = highlighter
            .styles(&(0..text.len()), theme)
            .into_iter()
            .filter_map(|(range, style)| style.color.map(|c| (range, c)))
            .collect();
        found.sort_by_key(|(r, _)| r.start);
        // Disjoint and in order, so a line finds its pieces by bisection.
        let mut end = 0;
        found.retain_mut(|(range, _)| {
            range.start = range.start.max(end);
            end = end.max(range.end);
            range.start < range.end
        });
        found
    };
    FileStyles {
        old: colors(&diff.old_text),
        new: colors(&diff.new_text),
    }
}

/// The colors of the part of a text that one line covers, relative to it.
fn line_styles(
    all: &[(Range<usize>, Hsla)],
    range: &Range<usize>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let first = all.partition_point(|(r, _)| r.end <= range.start);
    all[first..]
        .iter()
        .take_while(|(r, _)| r.start < range.end)
        .map(|(r, c)| {
            (
                r.start.max(range.start) - range.start..r.end.min(range.end) - range.start,
                HighlightStyle {
                    color: Some(*c),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}

/// Unified rows: per file its header (group tabs), then per hunk its
/// header and every line, each gap of unchanged lines folded into one row.
pub fn unified_rows(
    diffs: &[FileDiff],
    gaps: &[Vec<Gap>],
    grouped: bool,
    open: &dyn Fn(usize, usize) -> bool,
) -> Vec<DisplayRow> {
    rows_with(diffs, gaps, grouped, open, |file, hunk, h, out| {
        for line in 0..h.lines.len() {
            out.push(DisplayRow::Unified { file, hunk, line });
        }
    })
}

/// Split rows: a block of removed lines and the added lines after it are
/// paired side by side, the shorter side padded with empty rows.
pub fn split_rows(
    diffs: &[FileDiff],
    gaps: &[Vec<Gap>],
    grouped: bool,
    open: &dyn Fn(usize, usize) -> bool,
) -> Vec<DisplayRow> {
    rows_with(diffs, gaps, grouped, open, |file, hunk, h, out| {
        let lines = &h.lines;
        let mut at = 0;
        while at < lines.len() {
            if lines[at].kind == LineKind::Context {
                out.push(DisplayRow::Split {
                    file,
                    hunk,
                    left: Some(at),
                    right: Some(at),
                });
                at += 1;
                continue;
            }
            let removed_start = at;
            while at < lines.len() && lines[at].kind == LineKind::Removed {
                at += 1;
            }
            let added_start = at;
            while at < lines.len() && lines[at].kind == LineKind::Added {
                at += 1;
            }
            let (removed, added) = (added_start - removed_start, at - added_start);
            for k in 0..removed.max(added) {
                out.push(DisplayRow::Split {
                    file,
                    hunk,
                    left: (k < removed).then_some(removed_start + k),
                    right: (k < added).then_some(added_start + k),
                });
            }
        }
    })
}

fn rows_with(
    diffs: &[FileDiff],
    gaps: &[Vec<Gap>],
    grouped: bool,
    open: &dyn Fn(usize, usize) -> bool,
    mut lines: impl FnMut(usize, usize, &coris_git::Hunk, &mut Vec<DisplayRow>),
) -> Vec<DisplayRow> {
    let mut out = Vec::new();
    for (file, diff) in diffs.iter().enumerate() {
        if diff.hunks.is_empty() && !diff.binary {
            continue;
        }
        if grouped {
            out.push(DisplayRow::FileHeader { file });
        }
        if diff.binary {
            out.push(DisplayRow::Binary { file });
        }
        let file_gaps = gaps.get(file).map_or(&[][..], Vec::as_slice);
        let gap_rows = |before: usize, out: &mut Vec<DisplayRow>| {
            for (gap, g) in file_gaps
                .iter()
                .enumerate()
                .filter(|(_, g)| g.before == before)
            {
                let is_open = open(file, gap);
                out.push(DisplayRow::Gap {
                    file,
                    gap,
                    open: is_open,
                });
                if is_open {
                    out.extend((0..g.lines.len()).map(|line| DisplayRow::Hidden {
                        file,
                        gap,
                        line,
                    }));
                }
            }
        };
        for (hunk, h) in diff.hunks.iter().enumerate() {
            gap_rows(hunk, &mut out);
            out.push(DisplayRow::HunkHeader { file, hunk });
            lines(file, hunk, h, &mut out);
        }
        gap_rows(diff.hunks.len(), &mut out);
    }
    if out.is_empty() {
        out.push(DisplayRow::Empty);
    }
    out
}

/// Every gap of `data`, open.
fn all_gaps(data: &DiffData) -> OpenGaps {
    data.gaps
        .iter()
        .enumerate()
        .flat_map(|(file, gaps)| {
            (0..gaps.len()).map(move |gap| gap_key(&data.diffs, &data.gaps, file, gap))
        })
        .collect()
}

fn element_id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// A tab's label for the center tab bar.
pub struct DiffTabInfo {
    pub id: DiffId,
    pub label: String,
}

/// A Review tab's changes by file and hunk: their place in the list and
/// their decision.
pub(crate) type ReviewRows =
    std::collections::HashMap<(usize, usize), (usize, coris_agent::HunkState)>;

/// Everything a row needs to draw itself.
pub(crate) struct RowContext {
    pub(crate) tab: DiffId,
    side: DiffSide,
    grouped: bool,
    pub(crate) data: Arc<DiffData>,
    pub(crate) mono: SharedString,
    /// Long lines wrap (`editor.word_wrap`).
    wrap: bool,
    /// The current change, marked at its lines' left edge (`041`).
    pub(crate) current: Option<(usize, usize)>,
    /// Hunks can be staged, unstaged or discarded: not while whitespace
    /// changes are left out, as the hunks then are not Git's.
    actions: bool,
    /// A Review tab's changes, by file and hunk: their place in the list
    /// and their decision (`030`).
    pub(crate) review: Option<Rc<ReviewRows>>,
    /// The owning session's comments, when the diff takes them (`030`).
    pub(crate) comments: Option<Rc<crate::diff_comments::CommentRows>>,
    /// In a Review tab: the findings each change was made for, by its place
    /// in the list (`087`).
    pub(crate) fixes: Rc<std::collections::HashMap<usize, Vec<SharedString>>>,
    /// The character clicked, and what is said about it (`078`).
    place: Option<CodePlace>,
    note: Option<SharedString>,
    peek: Option<crate::peek::PeekRow>,
}

impl RowContext {
    /// Whether `place` is on `line`, drawn in the `left` half of Split or
    /// not.
    fn is_at(
        &self,
        place: &CodePlace,
        file: usize,
        line: &coris_git::DiffLine,
        left: bool,
    ) -> bool {
        shown_line(line, left) == Some((place.old_side, place.line))
            && self.data.file_of(place) == Some(file)
    }
}

impl Shell {
    pub(crate) fn diff_tabs(&self, cx: &App) -> Vec<DiffTabInfo> {
        self.diffs
            .read(cx)
            .tabs()
            .iter()
            .filter(|t| !matches!(t.key, DiffKey::Commit { .. }))
            .map(|t| DiffTabInfo {
                id: t.id,
                label: t.label(),
            })
            .collect()
    }

    /// A click on a change row or View Changes: shows the diff in a tab.
    pub(crate) fn open_diff(&mut self, open: OpenDiff, cx: &mut Context<Self>) {
        let Some((repo, root)) = self
            .git
            .read(cx)
            .repos
            .get(open.repo)
            .map(|b| (b.repo.clone(), b.root.clone()))
        else {
            return;
        };
        let key = match open.path {
            Some(path) => DiffKey::File {
                root,
                path,
                side: open.side,
            },
            None => DiffKey::Group {
                root,
                side: open.side,
            },
        };
        let id = self.diffs.update(cx, |diffs, cx| diffs.open(key, repo, cx));
        self.select_center(CenterTab::Diff(id), cx);
    }

    /// `coris -d a b` (`058` US5.8): `a` on the left, `b` on the right, read
    /// as the editor reads files.
    pub(crate) fn open_comparison(
        &mut self,
        a: &Path,
        b: &Path,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Result<DiffId, String> {
        let read = |path| coris_project::doc::read_text(path).map_err(|e| e.to_string());
        let (old, new) = (read(a)?.text, read(b)?.text);
        let name = |path: &Path| {
            path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        let key = DiffKey::Texts {
            root: b.parent().unwrap_or(b).to_path_buf(),
            path: name(b).into(),
            title: format!("{} \u{2194} {}", name(a), name(b)),
            old: Some(old),
            new: Some(new),
        };
        let id = self.diffs.update(cx, |d, cx| d.open_texts(key, cx));
        if select {
            self.select_center(CenterTab::Diff(id), cx);
        }
        Ok(id)
    }

    pub(crate) fn close_diff(&mut self, id: DiffId, cx: &mut Context<Self>) {
        let was_active = self.center == CenterTab::Diff(id);
        self.end_walk_in(id, cx);
        self.diffs.update(cx, |diffs, cx| diffs.close(id, cx));
        if was_active {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// `tab` if it is still open, else the latest shown tab that is, else
    /// the chat.
    pub(crate) fn live_tab(&self, tab: CenterTab, cx: &App) -> CenterTab {
        let open = |tab: CenterTab| match tab {
            CenterTab::File(id) => self.editors.read(cx).doc(id).is_some(),
            CenterTab::Diff(id) => self.diffs.read(cx).tab(id).is_some(),
            CenterTab::Merge(id) => self.merge(id).is_some(),
            CenterTab::TaskOutput(id) => self.task_output(id).is_some(),
            CenterTab::Contents(id) => self.has_contents_page(id),
            CenterTab::Settings => self.settings_tab,
            CenterTab::Rebase => self.rebase.is_some(),
            CenterTab::Compare => self.compare.is_some(),
            CenterTab::Plan(id) => self.has_plan_tab(id),
            CenterTab::Diagram(id) => self.diagram_tab(id).is_some(),
            CenterTab::Results(id) => self.results_tab(id).is_some(),
            _ => true,
        };
        if open(tab) {
            return tab;
        }
        self.recent
            .iter()
            .rev()
            .copied()
            .find(|t| open(*t))
            .unwrap_or(CenterTab::Chat)
    }

    /// A status read of the repository at `repo` finished.
    pub(crate) fn diffs_status_changed(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        let Some(root) = self.git.read(cx).repos.get(repo).map(|b| b.root.clone()) else {
            return;
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.reload_root(&root, cx));
        // What is changed decides which findings stand in a diff (`087`).
        if let Some(session) = self.agents.read(cx).owner_of(&root) {
            self.follow_findings(&session, std::time::Duration::ZERO, cx);
        }
    }

    /// Stage, Unstage or Discard on a hunk header.
    pub(crate) fn hunk_action(
        &mut self,
        tab: DiffId,
        file: usize,
        hunk: usize,
        op: HunkOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((diff, root)) = self
            .diffs
            .read(cx)
            .tab(tab)
            .and_then(|t| Some((t.data.diffs.get(file)?.clone(), t.key.root().to_path_buf())))
        else {
            return;
        };
        let name = diff
            .path
            .file_name()
            .map_or_else(|| path_id(&diff.path), |n| n.to_string_lossy().into_owned());
        let git = self.git.downgrade();
        let run: dialog::Action = Rc::new(move |window, cx| {
            let diff = diff.clone();
            git.update(cx, |git, cx| {
                if let Some(ix) = git.repos.iter().position(|b| b.root == root) {
                    git.run_hunk(ix, op, diff, hunk, window, cx);
                }
            })
            .ok();
        });
        match op {
            HunkOp::Stage | HunkOp::Unstage => run(window, cx),
            HunkOp::Discard => dialog::destructive(
                Destructive {
                    typed: None,
                    title: format!("Discard this change in {name}?").into(),
                    names: Vec::new(),
                    consequence: "This can't be undone.".into(),
                    confirm: "Discard hunk".into(),
                    on_confirm: run,
                },
                window,
                cx,
            ),
        }
    }

    /// The body of a diff tab.
    pub(crate) fn diff_body(&mut self, id: DiffId, cx: &mut Context<Self>) -> AnyElement {
        let wrap = self.editors.read(cx).word_wrap();
        let is_review = self
            .diffs
            .read(cx)
            .tab(id)
            .is_some_and(|t| matches!(t.key, DiffKey::Review { .. }));
        if is_review {
            self.refresh_review(id, cx);
        }
        let owner = self.diff_owner(id, cx);
        let comments = owner.as_ref().and_then(|s| self.comment_rows(id, s, cx));
        let foot = owner.as_ref().and_then(|s| {
            let session = self.agents.read(cx).session(s)?;
            let drafts = session.comments.drafts();
            (drafts.0 > 0).then(|| (s.clone(), drafts, session.info.agent_name.clone()))
        });
        let foot =
            foot.map(|(s, drafts, agent)| crate::diff_comments::foot_bar(&s, drafts, &agent, cx));
        let fixes = Rc::new(self.fixes_of(id, cx));
        let note = self.diff_note(id);
        let peek = self.peek_under_line(id, cx);
        let diffs = self.diffs.read(cx);
        let Some(tab) = diffs.tab(id) else {
            return div().id("diff-view").flex_1().into_any_element();
        };
        let mode = diffs.mode_of(tab);
        let review = is_review.then(|| {
            Rc::new(
                tab.review
                    .iter()
                    .enumerate()
                    .map(|(ix, item)| ((item.file, item.hunk), (ix, item.state)))
                    .collect::<std::collections::HashMap<_, _>>(),
            )
        });
        let review_header =
            is_review.then(|| crate::review_diff::review_header(id, &tab.review, cx));
        let focus = tab.focus.clone();
        let (key, data, error, label) = (
            tab.key.clone(),
            tab.data.clone(),
            tab.error.clone(),
            tab.label(),
        );
        let (tab_current, ignore_whitespace) = (tab.current, diffs.ignore_whitespace);
        let state = tab.list.clone();
        let rows = data.rows(mode).len();
        // New rows, another mode or wrap: measure again, keeping the place.
        let mut signature = comments.as_ref().map_or(0, |c| c.signature);
        let peek_row = peek.as_ref().and_then(|p| data.row_of(&p.place, mode));
        if let Some((peek, row)) = peek.as_ref().zip(peek_row) {
            let mut hasher = std::hash::DefaultHasher::new();
            (signature, row, peek.height.as_f32().to_bits(), peek.narrow).hash(&mut hasher);
            signature = hasher.finish();
        }
        let layout: Layout = (mode, wrap, signature);
        let same = tab
            .shown
            .replace(Some((Arc::downgrade(&data), layout)))
            .is_some_and(|(d, l)| d.as_ptr() == Arc::as_ptr(&data) && l == layout);
        if !same {
            if state.item_count() == rows {
                state.remeasure();
            } else {
                let top = state.logical_scroll_top();
                state.reset(rows);
                state.scroll_to(ListOffset {
                    item_ix: top.item_ix.min(rows.saturating_sub(1)),
                    offset_in_item: top.offset_in_item,
                });
            }
            // Scrolled away, it keeps its keys.
            if let Some(row) = peek_row {
                let top = state.logical_scroll_top();
                state.splice_focusable(row..row + 1, [self.peek_focus(id)]);
                state.scroll_to(top);
            }
        }
        let place = tab.place.clone();
        let top_note = note.clone().filter(|_| {
            let row = place.as_ref().and_then(|p| data.row_of(p, mode));
            row.is_none()
        });
        let side = key.side();
        let mono = Fonts::mono(cx);
        let title = match &key {
            DiffKey::File { path, .. } => path_id(path),
            DiffKey::CommitFile { path, .. }
            | DiffKey::Compare { path, .. }
            | DiffKey::Texts { path, .. } => path_id(path),
            DiffKey::Group { .. } | DiffKey::Commit { .. } | DiffKey::Review { .. } => label,
        };
        let compared = match &key {
            DiffKey::Commit { id, .. } | DiffKey::CommitFile { id, .. } => {
                format!("{} compared with its parent", short(id))
            }
            DiffKey::Compare { side, .. } => format!("Base compared with {}", side_name(*side)),
            DiffKey::Texts { title, .. } => title.clone(),
            DiffKey::Review { .. } => String::new(),
            _ => match side {
                DiffSide::Unstaged => "Index compared with working tree".to_owned(),
                _ => "HEAD compared with index".to_owned(),
            },
        };
        let header = div()
            .id("diff-header")
            .h(theme::height(theme::DIFF_HEADER_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_SM))
            .bg(color(theme::PANEL))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(compared),
            )
            .test_support();

        let context = Rc::new(RowContext {
            tab: id,
            side,
            grouped: data.grouped,
            data: data.clone(),
            mono,
            wrap,
            current: tab_current,
            actions: !ignore_whitespace,
            review,
            comments,
            fixes,
            place,
            note,
            peek,
        });
        let list = list(
            state,
            cx.processor(move |this, at: usize, _, cx| {
                let row = render_row(&context, mode, at, cx);
                let peek = context.peek.as_ref().filter(|_| peek_row == Some(at));
                match peek.and_then(|peek| this.peek_in_diff(id, peek, cx)) {
                    Some(panel) => div().child(row).child(panel).into_any_element(),
                    None => row,
                }
            }),
        )
        .flex_1()
        .min_h_0();

        let (added, removed) = data
            .diffs
            .iter()
            .fold((0, 0), |(a, r), d| (a + d.added, r + d.removed));
        div()
            .id("diff-view")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(measure_width(id, &self.diffs))
            .track_focus(&focus)
            .key_context(crate::review_diff::CONTEXT)
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.drop_notes(cx)))
            .on_scroll(cx.listener(|this, _, _, cx| this.drop_notes(cx)))
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    let focus = this.diffs.read(cx).tab(id).map(|t| t.focus.clone());
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }),
            )
            .on_key_down(
                cx.listener(move |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        this.peek_escape(CenterTab::Diff(id), window, cx);
                    }
                }),
            )
            .map(|this| match review_header {
                Some(review) => this
                    .on_action(cx.listener(
                        move |this, _: &crate::agent_sessions::KeepAgentHunk, window, cx| {
                            this.review_key(id, Some(true), window, cx)
                        },
                    ))
                    .on_action(cx.listener(
                        move |this, _: &crate::agent_sessions::RejectAgentHunk, window, cx| {
                            this.review_key(id, Some(false), window, cx)
                        },
                    ))
                    .on_action(cx.listener(
                        move |this, _: &crate::agent_sessions::NextAgentChange, _, cx| {
                            this.review_move(id, true, cx)
                        },
                    ))
                    .on_action(cx.listener(
                        move |this, _: &crate::agent_sessions::PreviousAgentChange, _, cx| {
                            this.review_move(id, false, cx)
                        },
                    ))
                    .child(review),
                None => this.child(header),
            })
            .when(mode == DiffMode::Split, |this| {
                this.child(split_headers(side, added, removed))
            })
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .id("diff-error")
                        .px(size(theme::SPACE_14))
                        .py(size(theme::SPACE_8))
                        .text_color(color(theme::DANGER))
                        .child(error)
                        .test_support(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .py(size(theme::SPACE_6))
                    .relative()
                    .children(top_note.map(|text| {
                        let at = div().absolute().top_0().left(size(theme::SPACE_14));
                        at.child(crate::code_actions::note_below(
                            text,
                            theme::code(theme::TEXT_BASE).as_f32(),
                        ))
                    }))
                    .child(list),
            )
            .children(foot)
            .children(self.diff_menu(id, cx))
            .test_support()
            .into_any_element()
    }
}

/// Measures the tab as it paints: narrower than Split needs, it shows
/// Unified.
fn measure_width(id: DiffId, diffs: &Entity<Diffs>) -> impl IntoElement {
    let diffs = diffs.downgrade();
    canvas(
        move |bounds, _, cx| {
            let narrow = bounds.size.width < px(theme::DIFF_SPLIT_MIN_WIDTH);
            let Some(diffs) = diffs.upgrade() else {
                return;
            };
            if diffs.read(cx).tab(id).is_none_or(|t| t.narrow == narrow) {
                return;
            }
            // A notify raised while painting is lost; apply it after the frame.
            cx.defer(move |cx| diffs.update(cx, |d, cx| d.set_narrow(id, narrow, cx)));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

fn split_headers(side: DiffSide, added: usize, removed: usize) -> impl IntoElement {
    let (old, new) = match side {
        DiffSide::Unstaged => ("Index", "Working tree"),
        DiffSide::Staged => ("HEAD", "Index"),
        DiffSide::Commit => ("Parent", "Commit"),
        DiffSide::Proposed => ("Before", "Agent"),
    };
    let cell = |id: &'static str| {
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(size(theme::SPLIT_HEADER_HEIGHT))
            .px(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
    };
    div()
        .flex()
        .flex_shrink_0()
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .child(cell("diff-split-old").child(old).test_support())
        .child(
            cell("diff-split-new")
                .border_l_1()
                .border_color(color(theme::BORDER))
                .child(new)
                .child(
                    div()
                        .text_color(color(theme::SUCCESS))
                        .child(format!("+{added}")),
                )
                .child(
                    div()
                        .text_color(color(theme::DANGER))
                        .child(format!("-{removed}")),
                )
                .test_support(),
        )
}

/// A line of the list, as wide as the view: Split's two halves share it
/// equally and tints reach the edge.
pub(crate) fn row_base(mono: &SharedString) -> Div {
    div()
        .w_full()
        .h(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .font_family(mono.clone())
        .font_features(theme::ligatures())
        .text_size(theme::code(theme::TEXT_BASE))
        .whitespace_nowrap()
        .overflow_hidden()
}

/// A line of code: one row high, or taller when it wraps. Number and sign
/// stay on its first row.
fn code_row(c: &RowContext) -> Div {
    let row =
        row_base(&c.mono).line_height(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE));
    if c.wrap {
        row.h_auto()
            .min_h(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
            .items_start()
            .whitespace_normal()
    } else {
        row
    }
}

fn render_row(c: &RowContext, mode: DiffMode, at: usize, cx: &mut Context<Shell>) -> AnyElement {
    let rows = c.data.rows(mode);
    match rows[at].clone() {
        DisplayRow::Empty => row_base(&c.mono)
            .id("diff-empty")
            .px(size(theme::SPACE_14))
            .text_color(color(theme::MUTED))
            .child("No changes")
            .test_support()
            .into_any_element(),
        DisplayRow::More { count } => row_base(&c.mono)
            .id("diff-more")
            .px(size(theme::SPACE_14))
            .text_color(color(theme::MUTED))
            .child(format!("and {count} more files"))
            .test_support()
            .into_any_element(),
        DisplayRow::Binary { .. } => row_base(&c.mono)
            .id("diff-binary")
            .px(size(theme::SPACE_14))
            .text_color(color(theme::MUTED))
            .child("Binary file not shown")
            .test_support()
            .into_any_element(),
        DisplayRow::FileHeader { file } => {
            let path = path_id(&c.data.diffs[file].path);
            row_base(&c.mono)
                .id(element_id(format!("diff-file-{path}")))
                .px(size(theme::SPACE_14))
                .bg(color(theme::PANEL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(path)
                .test_support()
                .into_any_element()
        }
        DisplayRow::HunkHeader { file, hunk } => {
            let row = hunk_header(c, mode, file, hunk, cx);
            crate::diff_comments::above(c, file, hunk, row, cx)
        }
        DisplayRow::Gap { file, gap, open } => gap_row(c, mode, file, gap, open, cx),
        DisplayRow::Hidden { file, gap, line } => {
            let l = &c.data.gaps[file][gap].lines[line];
            match mode {
                DiffMode::Unified => unified_line(c, file, l, at, cx),
                DiffMode::Split => split_line(c, file, Some(l), Some(l), at, rows.len(), cx),
            }
        }
        DisplayRow::Unified { file, hunk, line } => {
            let l = &c.data.diffs[file].hunks[hunk].lines[line];
            let gutter = crate::diff_comments::gutter(c, file, at, l, cx);
            let line = unified_line(c, file, l, at, cx);
            let row = change_row(c, file, hunk, at, line, gutter, cx);
            crate::diff_comments::under(c, file, &[l], row, cx)
        }
        DisplayRow::Split {
            file,
            hunk,
            left,
            right,
        } => {
            let lines = &c.data.diffs[file].hunks[hunk].lines;
            let line = split_line(
                c,
                file,
                left.map(|i| &lines[i]),
                right.map(|i| &lines[i]),
                at,
                rows.len(),
                cx,
            );
            let row = change_row(c, file, hunk, at, line, None, cx);
            let shown: Vec<_> = [left, right]
                .into_iter()
                .flatten()
                .map(|i| &lines[i])
                .collect();
            crate::diff_comments::under(c, file, &shown, row, cx)
        }
    }
}

/// A line of change `(file, hunk)`: a click makes it the current change,
/// marked at the left edge (`041`).
fn change_row(
    c: &RowContext,
    file: usize,
    hunk: usize,
    at: usize,
    line: AnyElement,
    gutter: Option<AnyElement>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let tab = c.tab;
    div()
        .id(element_id(format!("diff-row-{at}")))
        .group("diff-line")
        .relative()
        .child(line)
        .children(gutter)
        .when(c.current == Some((file, hunk)), |row| {
            row.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(size(theme::INDICATOR_THICKNESS))
                    .bg(color(theme::PRIMARY)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.diffs
                .update(cx, |diffs, cx| diffs.select_change(tab, file, hunk, cx))
        }))
        .test_support()
        .into_any_element()
}

/// A line of Unified mode: number, sign and code.
fn unified_line(
    c: &RowContext,
    file: usize,
    l: &coris_git::DiffLine,
    at: usize,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let number = match l.kind {
        LineKind::Removed => l.old_no,
        _ => l.new_no,
    };
    let (sign, sign_color, tint) = match l.kind {
        LineKind::Added => ("+", theme::SUCCESS, Some(theme::ADDED_BACKGROUND)),
        LineKind::Removed => ("-", theme::DANGER, Some(theme::REMOVED_BACKGROUND)),
        LineKind::Context => (" ", theme::MUTED, None),
    };
    code_row(c)
        .when_some(tint, |this, t| this.bg(color(t)))
        .child(
            div()
                .w(size(theme::LINE_NUMBER_WIDTH))
                .flex_shrink_0()
                .mr(size(theme::SPACE_18))
                .flex()
                .justify_end()
                .text_color(color(theme::LINE_NUMBER))
                .child(number.map(|n| n.to_string()).unwrap_or_default()),
        )
        .child(
            div()
                .w(size(theme::SPACE_16))
                .flex_shrink_0()
                .text_color(color(sign_color))
                .child(sign),
        )
        .child(code(c, file, l, false, at as u64, cx))
        .into_any_element()
}

/// A line of Split mode; `count` rows in all. Each column reads on its
/// own: a drag down one stays in it.
fn split_line(
    c: &RowContext,
    file: usize,
    left: Option<&coris_git::DiffLine>,
    right: Option<&coris_git::DiffLine>,
    at: usize,
    count: usize,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let order = |left: bool| (if left { 0 } else { count } + at) as u64;
    code_row(c)
        .when(c.wrap, |this| this.items_stretch())
        .child(
            half(c, file, left, true, order(true), cx)
                .id(element_id(format!("split-old-{at}")))
                .test_support(),
        )
        .child(
            half(c, file, right, false, order(false), cx)
                .id(element_id(format!("split-new-{at}")))
                .test_support(),
        )
        .into_any_element()
}

/// "N hidden lines" with ↕, or the open gap's row that folds it again; in
/// Split, on each column.
fn gap_row(
    c: &RowContext,
    mode: DiffMode,
    file: usize,
    gap: usize,
    open: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let count = c.data.gaps[file][gap].lines.len();
    let suffix = if c.grouped {
        format!("{file}-{gap}")
    } else {
        gap.to_string()
    };
    let (glyph, label) = if open {
        (Codicon::Fold, format!("Hide {count} lines"))
    } else {
        (Codicon::Unfold, format!("{count} hidden lines"))
    };
    let tab = c.tab;
    // The icon sits in the line numbers' column, the text where code starts.
    let half = |side: &str| {
        div()
            .id(element_id(format!("diff-gap-{side}-{suffix}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .w(size(theme::LINE_NUMBER_WIDTH))
                    .flex_shrink_0()
                    .mr(size(theme::SPACE_18))
                    .flex()
                    .justify_end()
                    .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED)),
            )
            .child(div().min_w_0().truncate().child(label.clone()))
            .test_support()
    };
    let row = row_base(&c.mono)
        .id(element_id(format!("diff-gap-{suffix}")))
        .bg(color(theme::PANEL))
        .text_color(color(theme::MUTED))
        .text_size(theme::code(theme::TEXT_SM))
        .cursor_pointer()
        .hover(|s| s.text_color(color(theme::FOREGROUND)));
    match mode {
        DiffMode::Unified => row.child(half("old")),
        DiffMode::Split => row
            .child(half("old"))
            .child(half("new").border_l_1().border_color(color(theme::BORDER))),
    }
    .aria_label(label.clone())
    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.diffs
            .update(cx, |diffs, cx| diffs.toggle_gap(tab, file, gap, cx))
    }))
    .test_support()
    .into_any_element()
}

/// The text of a line, plain until the colors arrive, selectable; `order`
/// places it among the lines a selection runs through. A click in it sets the
/// place the commands act on, whose name is underlined; `left`: in the left
/// half of Split.
fn code(
    c: &RowContext,
    file: usize,
    line: &coris_git::DiffLine,
    left: bool,
    order: u64,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let styles = c.data.styles.get(file).and_then(|s| match line.kind {
        LineKind::Removed => line.old_range.as_ref().map(|r| line_styles(&s.old, r)),
        _ => line.new_range.as_ref().map(|r| line_styles(&s.new, r)),
    });
    let mut styles = styles.unwrap_or_default();
    let here = c.place.as_ref().filter(|p| c.is_at(p, file, line, left));
    if let Some(place) = here {
        let underline = HighlightStyle {
            underline: Some(gpui_kit::UnderlineStyle {
                thickness: px(1.),
                color: Some(color(theme::PRIMARY).into()),
                wavy: false,
            }),
            ..HighlightStyle::default()
        };
        let name = crate::lsp::word_at(&line.text, place.at);
        styles = gpui_kit::combine_highlights(styles, [(name, underline)]).collect();
    }
    let note = here.and(c.note.clone()).zip(here.map(|p| p.under));
    let text = SelectableText::new(
        element_id(format!("diff-code-{}-{order}", c.tab.0)),
        line.text.clone(),
    )
    .document_order(order)
    .highlights(styles);
    let clicked = shown_line(line, left).map(|(old_side, number)| Clicked {
        tab: c.tab,
        place: CodePlace {
            turn: c.data.turns.get(file).copied(),
            path: c.data.diffs[file].path.clone(),
            old_side,
            line: number,
            at: 0,
            under: gpui_kit::Point::default(),
        },
        text: line.text.clone().into(),
        font: gpui_kit::Font {
            features: theme::ligatures(),
            ..gpui_kit::font(c.mono.clone())
        },
        wrap: c.wrap,
        bounds: Rc::default(),
    });
    div()
        .id(element_id(format!("diff-code-{order}")))
        .flex_1()
        .min_w_0()
        // The I-beam says the code can be selected.
        .cursor_text()
        .relative()
        .child(text)
        .when_some(clicked, |code, clicked| {
            let (bounds, right) = (clicked.bounds.clone(), clicked.clone());
            let measure = canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {});
            code.child(measure.absolute().top_0().left_0().size_full())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    // A drag selects text.
                    if let ClickEvent::Mouse(e) = event
                        && (e.up.position - e.down.position).magnitude() < DRAG
                    {
                        clicked.set(this, e.up.position, window, cx);
                    }
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, e: &gpui_kit::MouseDownEvent, window, cx| {
                        right.set(this, e.position, window, cx);
                        this.open_diff_menu(right.tab, e.position, window, cx);
                    }),
                )
        })
        .children(note.map(|(text, under)| {
            let at = div().absolute().left(under.x).top(under.y);
            at.child(crate::code_actions::note_below(
                text,
                theme::code(theme::TEXT_BASE).as_f32(),
            ))
        }))
        .test_support()
}

/// Moved so far, in pixels, a press is a drag.
const DRAG: f64 = 4.;

/// A line of code that can be clicked.
#[derive(Clone)]
struct Clicked {
    tab: DiffId,
    /// The line; the character comes with the click.
    place: CodePlace,
    text: SharedString,
    font: gpui_kit::Font,
    wrap: bool,
    bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
}

impl Clicked {
    /// Makes the character at `at` the place of the tab. The line is laid out
    /// again for it, as its element does not tell what is where.
    fn set(
        &self,
        shell: &mut Shell,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &Window,
        cx: &mut Context<Shell>,
    ) {
        let bounds = self.bounds.get();
        let run = gpui_kit::TextRun {
            len: self.text.len(),
            font: self.font.clone(),
            ..Default::default()
        };
        let font = theme::code(theme::TEXT_BASE);
        let line = theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE);
        let wrap = self.wrap.then_some(bounds.size.width);
        let text = window.text_system();
        let Ok(lines) = text.shape_text(self.text.clone(), font, &[run], wrap, None) else {
            return;
        };
        let mut place = self.place.clone();
        if let Some(shaped) = lines.first() {
            let at = shaped.index_for_position(at - bounds.origin, line);
            place.at = at.unwrap_or_else(|nearest| nearest);
            let name = crate::lsp::word_at(&self.text, place.at);
            let start = shaped.position_for_index(name.start, line);
            place.under = start.unwrap_or_default() + gpui_kit::point(px(0.), line);
        }
        shell
            .diffs
            .update(cx, |diffs, cx| diffs.set_place(self.tab, place, cx));
    }
}

/// One column of a Split row; a missing line is an empty row on the panel.
fn half(
    c: &RowContext,
    file: usize,
    line: Option<&coris_git::DiffLine>,
    left: bool,
    order: u64,
    cx: &mut Context<Shell>,
) -> Div {
    let column = div()
        .flex_1()
        .min_w_0()
        .flex()
        .map(|this| {
            if c.wrap {
                this.items_start()
            } else {
                this.h_full().items_center()
            }
        })
        .overflow_hidden()
        .when(!left, |this| {
            this.border_l_1().border_color(color(theme::BORDER))
        });
    let Some(l) = line else {
        return column.bg(color(theme::PANEL));
    };
    let (number, sign, sign_color, tint) = match l.kind {
        LineKind::Added => (l.new_no, "+", theme::SUCCESS, Some(theme::ADDED_BACKGROUND)),
        LineKind::Removed => (
            l.old_no,
            "-",
            theme::DANGER,
            Some(theme::REMOVED_BACKGROUND),
        ),
        LineKind::Context if left => (l.old_no, " ", theme::MUTED, None),
        LineKind::Context => (l.new_no, " ", theme::MUTED, None),
    };
    column
        .when_some(tint, |this, t| this.bg(color(t)))
        .child(
            div()
                .w(size(theme::LINE_NUMBER_WIDTH))
                .flex_shrink_0()
                .mr(size(theme::SPACE_18))
                .flex()
                .justify_end()
                .text_color(color(theme::LINE_NUMBER))
                .child(number.map(|n| n.to_string()).unwrap_or_default()),
        )
        .child(
            div()
                .w(size(theme::SPACE_16))
                .flex_shrink_0()
                .text_color(color(sign_color))
                .child(sign),
        )
        .child(code(c, file, l, left, order, cx))
}

fn hunk_header(
    c: &RowContext,
    mode: DiffMode,
    file: usize,
    hunk: usize,
    cx: &mut Context<Shell>,
) -> AnyElement {
    if let Some((ix, state)) = c
        .review
        .as_ref()
        .and_then(|r| r.get(&(file, hunk)).copied())
    {
        return crate::review_diff::change_header(c, file, hunk, ix, state, cx);
    }
    let header = c.data.diffs[file].hunks[hunk].header.clone();
    let suffix = if c.grouped {
        format!("{file}-{hunk}")
    } else {
        hunk.to_string()
    };
    let tab = c.tab;
    let button = |kind: &'static str,
                  label: &'static str,
                  glyph: Codicon,
                  op: HunkOp,
                  cx: &mut Context<Shell>| {
        icon_button(
            element_id(format!("hunk-{kind}-{suffix}")),
            label,
            codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.hunk_action(tab, file, hunk, op, window, cx)
        }))
        .test_support()
    };
    let mut actions = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .opacity(0.)
        .group_hover("hunk-row", |style| style.opacity(1.));
    match c.side {
        _ if !c.actions => {}
        DiffSide::Unstaged => {
            actions = actions
                .child(button(
                    "discard",
                    "Discard hunk",
                    Codicon::Discard,
                    HunkOp::Discard,
                    cx,
                ))
                .child(button(
                    "stage",
                    "Stage hunk",
                    Codicon::Add,
                    HunkOp::Stage,
                    cx,
                ));
        }
        DiffSide::Staged => {
            actions = actions.child(button(
                "unstage",
                "Unstage hunk",
                Codicon::Remove,
                HunkOp::Unstage,
                cx,
            ));
        }
        // A commit and an agent's proposal are read-only.
        DiffSide::Commit | DiffSide::Proposed => {}
    }
    let text = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(color(theme::MUTED))
        .child(header);
    let row = row_base(&c.mono)
        .id(element_id(format!("hunk-{suffix}")))
        .group("hunk-row")
        .bg(color(theme::ELEVATED));
    match mode {
        DiffMode::Unified => row
            .pl(size(theme::DIFF_HUNK_INSET))
            .pr(size(theme::SPACE_6))
            .child(text)
            .child(actions),
        // The padding sits inside each half, so the halves stay equal and
        // the divider lines up with the lines' own.
        DiffMode::Split => row
            .child(
                div()
                    .id(element_id(format!("hunk-old-{suffix}")))
                    .flex_1()
                    .min_w_0()
                    .child(div().pl(size(theme::DIFF_HUNK_INSET)).flex().child(text))
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_l_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .h_full()
                            .pr(size(theme::SPACE_6))
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(actions),
                    ),
            ),
    }
    .test_support()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use coris_git::{ChangeKind, DiffLine, Hunk};

    use super::*;

    fn line(kind: LineKind, n: u32) -> DiffLine {
        DiffLine {
            kind,
            old_no: (kind != LineKind::Added).then_some(n),
            new_no: (kind != LineKind::Removed).then_some(n),
            text: format!("l{n}"),
            no_newline: false,
            old_range: None,
            new_range: None,
        }
    }

    fn diff(path: &str, hunks: Vec<Vec<DiffLine>>, binary: bool) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            side: DiffSide::Unstaged,
            status: ChangeKind::Modified,
            binary,
            hunks: hunks
                .into_iter()
                .enumerate()
                .map(|(index, lines)| Hunk {
                    index,
                    old_start: 1,
                    old_lines: 1,
                    new_start: 1,
                    new_lines: 1,
                    header: "@@ -1 +1 @@".into(),
                    lines,
                })
                .collect(),
            old_text: None,
            new_text: None,
            added: 0,
            removed: 0,
            new_file: false,
            deleted_file: false,
            old_mode: 0,
            new_mode: 0,
        }
    }

    #[test]
    fn unified_rows_list_each_hunk_and_its_lines() {
        let d = diff(
            "a.txt",
            vec![
                vec![line(LineKind::Context, 1), line(LineKind::Added, 2)],
                vec![line(LineKind::Removed, 9)],
            ],
            false,
        );
        let rows = unified_rows(&[d], &[], false, &|_, _| false);
        assert_eq!(
            rows,
            vec![
                DisplayRow::HunkHeader { file: 0, hunk: 0 },
                DisplayRow::Unified {
                    file: 0,
                    hunk: 0,
                    line: 0
                },
                DisplayRow::Unified {
                    file: 0,
                    hunk: 0,
                    line: 1
                },
                DisplayRow::HunkHeader { file: 0, hunk: 1 },
                DisplayRow::Unified {
                    file: 0,
                    hunk: 1,
                    line: 0
                },
            ]
        );
    }

    #[test]
    fn binary_and_empty_files() {
        assert_eq!(
            unified_rows(&[], &[], false, &|_, _| false),
            vec![DisplayRow::Empty]
        );
        let none = diff("a.txt", vec![], false);
        assert_eq!(
            unified_rows(&[none], &[], false, &|_, _| false),
            vec![DisplayRow::Empty]
        );
        let bin = diff("a.bin", vec![], true);
        assert_eq!(
            unified_rows(&[bin], &[], false, &|_, _| false),
            vec![DisplayRow::Binary { file: 0 }]
        );
    }

    #[test]
    fn a_group_names_each_file_with_changes() {
        let a = diff("a.txt", vec![vec![line(LineKind::Added, 1)]], false);
        let skipped = diff("b.txt", vec![], false);
        let c = diff("c.txt", vec![vec![line(LineKind::Added, 1)]], false);
        let rows = unified_rows(&[a, skipped, c], &[], true, &|_, _| false);
        let headers: Vec<usize> = rows
            .iter()
            .filter_map(|r| match r {
                DisplayRow::FileHeader { file } => Some(*file),
                _ => None,
            })
            .collect();
        assert_eq!(headers, vec![0, 2]);
    }

    #[test]
    fn split_pairs_removed_and_added_and_pads_the_shorter_side() {
        let d = diff(
            "a.txt",
            vec![vec![
                line(LineKind::Context, 1),
                line(LineKind::Removed, 2),
                line(LineKind::Removed, 3),
                line(LineKind::Added, 2),
                line(LineKind::Context, 4),
                line(LineKind::Added, 5),
            ]],
            false,
        );
        let rows = split_rows(&[d], &[], false, &|_, _| false);
        let pairs: Vec<(Option<usize>, Option<usize>)> = rows
            .iter()
            .filter_map(|r| match r {
                DisplayRow::Split { left, right, .. } => Some((*left, *right)),
                _ => None,
            })
            .collect();
        assert_eq!(
            pairs,
            vec![
                (Some(0), Some(0)),
                (Some(1), Some(3)),
                (Some(2), None),
                (Some(4), Some(4)),
                (None, Some(5)),
            ]
        );
    }

    #[test]
    fn a_line_takes_the_colors_that_overlap_it() {
        let red: Hsla = color(theme::DANGER).into();
        let all = vec![(0..3, red), (5..12, red)];
        let styles = line_styles(&all, &(2..8));
        let ranges: Vec<Range<usize>> = styles.into_iter().map(|(r, _)| r).collect();
        assert_eq!(ranges, vec![0..1, 3..6]);
    }

    use std::path::Path;

    use coris_project::FsEvent;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};

    use crate::appearance_view::tests::look;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::theme;

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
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
            .status();
        assert!(status.is_ok_and(|s| s.success()), "git {args:?}");
    }

    fn numbered(n: usize) -> String {
        (1..=n).map(|i| format!("line {i}\n")).collect()
    }

    /// `list.txt` committed with 40 lines and changed at both ends (two
    /// hunks), plus an untracked `new.txt`.
    fn review_repo(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        write(proj, "list.txt", &numbered(40));
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "init"]);
        write(
            proj,
            "list.txt",
            &numbered(40)
                .replace("line 2\n", "line two\n")
                .replace("line 38\n", "line thirty-eight\n"),
        );
        write(proj, "new.txt", "hello\nworld\n");
    }

    fn open_review(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, review_repo);
        click(cx, o.window, "right-tab-Changes");
        o
    }

    fn tab_data(cx: &mut TestAppContext, o: &Opened, ix: usize) -> Arc<DiffData> {
        cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs()[ix].data.clone())
    }

    fn height(cx: &mut TestAppContext, o: &Opened, id: &str) -> gpui_kit::Pixels {
        let id = id.to_owned();
        with(cx, o.window, |w, _| w.find(id).bounds().size.height)
    }

    fn current(cx: &mut TestAppContext, o: &Opened) -> Option<(usize, usize)> {
        cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs()[0].current)
    }

    fn more(cx: &mut TestAppContext, o: &Opened, item: &str) {
        click(cx, o.window, "diff-toolbar-more");
        assert!(present(cx, o.window, "diff-menu"));
        click(cx, o.window, item);
        assert!(!present(cx, o.window, "diff-menu"));
    }

    /// Previous/Next Change wrap and a click on a line picks its change;
    /// Collapse Unchanged Regions folds and shows every gap (`041`).
    #[gpui_kit::test]
    fn the_toolbar_moves_between_changes_and_collapses(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        for id in [
            "diff-toolbar-agent",
            "diff-toolbar-open-file",
            "diff-toolbar-collapse",
            "diff-toolbar-prev-revision",
            "diff-toolbar-line-commit",
            "diff-toolbar-next-revision",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert!(!present(cx, o.window, "split-right"), "split from the menu");
        assert_eq!(current(cx, &o), None);
        click(cx, o.window, "diff-toolbar-next");
        assert_eq!(current(cx, &o), Some((0, 0)));
        click(cx, o.window, "diff-toolbar-next");
        assert_eq!(current(cx, &o), Some((0, 1)));
        click(cx, o.window, "diff-toolbar-next");
        assert_eq!(current(cx, &o), Some((0, 0)), "wraps");
        click(cx, o.window, "diff-toolbar-prev");
        assert_eq!(current(cx, &o), Some((0, 1)));

        // A line of the first change.
        let row = tab_data(cx, &o, 0)
            .rows(DiffMode::Split)
            .iter()
            .position(|r| matches!(r, DisplayRow::Split { hunk: 0, .. }))
            .unwrap();
        click(cx, o.window, &format!("diff-row-{row}"));
        assert_eq!(current(cx, &o), Some((0, 0)));

        let closed = |cx: &mut TestAppContext| {
            tab_data(cx, &o, 0)
                .rows(DiffMode::Split)
                .iter()
                .filter(|r| matches!(r, DisplayRow::Gap { open: false, .. }))
                .count()
        };
        assert!(closed(cx) > 0);
        click(cx, o.window, "diff-toolbar-collapse");
        assert_eq!(closed(cx), 0, "every unchanged line shows");
        click(cx, o.window, "diff-toolbar-collapse");
        assert!(closed(cx) > 0);

        click(cx, o.window, "diff-toolbar-open-file");
        assert!(matches!(
            cx.update(|cx| o.shell.read(cx).center),
            CenterTab::File(_)
        ));
    }

    /// The More Actions menu: whitespace, Diff View, Stage Changes and the
    /// selected change, with what Coris lacks disabled (`041`).
    #[gpui_kit::test]
    fn the_more_menu_acts_as_vs_codes(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            review_repo(proj);
            write(
                proj,
                "list.txt",
                &numbered(40)
                    .replace("line 2\n", "line two\n")
                    .replace("line 20\n", "line 20   \n")
                    .replace("line 38\n", "line thirty-eight\n"),
            );
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-list.txt");
        let hunks = |cx: &mut TestAppContext| tab_data(cx, &o, 0).diffs[0].hunks.len();
        assert_eq!(hunks(cx), 3);
        assert!(present(cx, o.window, "hunk-stage-0"));

        more(cx, &o, "diff-menu-whitespace");
        assert_eq!(hunks(cx), 2, "trailing spaces are no change");
        assert!(!present(cx, o.window, "hunk-stage-0"), "not Git's hunks");
        more(cx, &o, "diff-menu-whitespace");
        assert_eq!(hunks(cx), 3);

        // Diff View: Unified or Split, checked as chosen.
        assert!(
            !present(cx, o.window, "diff-mode-unified"),
            "off the header"
        );
        click(cx, o.window, "diff-toolbar-more");
        click(cx, o.window, "diff-menu-view-open");
        assert!(present(cx, o.window, "diff-menu-view"));
        click(cx, o.window, "diff-menu-unified");
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).diffs.read(cx).mode),
            DiffMode::Unified
        );

        // Checked, plain, disabled and submenu rows: their labels line up.
        click(cx, o.window, "diff-toolbar-more");
        let left = |cx: &mut TestAppContext, id: &str| {
            let id = format!("{id}-label");
            with(cx, o.window, move |w, _| w.find(id).bounds().origin.x)
        };
        let x = left(cx, "diff-menu-whitespace");
        for row in [
            "diff-menu-split-right",
            "diff-menu-moved",
            "diff-menu-annotations-open",
            "diff-menu-configure",
        ] {
            assert_eq!(left(cx, row), x, "{row}");
        }
        click(cx, o.window, "diff-toolbar-more");

        // Not built: shown, and they do nothing.
        click(cx, o.window, "diff-toolbar-more");
        click(cx, o.window, "diff-menu-lock");
        assert!(present(cx, o.window, "diff-menu"));
        click(cx, o.window, "diff-menu-annotations-open");
        assert!(present(cx, o.window, "diff-menu-blame"));
        click(cx, o.window, "diff-toolbar-more");
        assert!(!present(cx, o.window, "diff-menu"), "the button closes it");

        // Stage Selected Ranges takes the current change only.
        click(cx, o.window, "diff-toolbar-next");
        more(cx, &o, "diff-menu-stage-selected");
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "file-proj-staged-list.txt"));
        assert_eq!(hunks(cx), 2);

        // Stage Changes takes the rest of the file.
        more(cx, &o, "diff-menu-stage-file");
        assert!(present(cx, o.window, "diff-empty"));
        assert!(!present(cx, o.window, "file-proj-changes-list.txt"));
    }

    /// Previous and next revision walk the file's commits; the line commit
    /// opens the Git Graph (`041`).
    #[gpui_kit::test]
    fn revisions_and_the_line_commit(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            review_repo(proj);
            git(proj, &["commit", "-q", "-am", "second"]);
            write(proj, "list.txt", &numbered(41));
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-list.txt");
        let center = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).center);
        let commit_of = |cx: &mut TestAppContext| {
            let CenterTab::Diff(id) = center(cx) else {
                return None;
            };
            cx.update(|cx| match &o.shell.read(cx).diffs.read(cx).tab(id)?.key {
                DiffKey::CommitFile { id, .. } => Some(id.0.clone()),
                _ => None,
            })
        };
        let log = std::process::Command::new("git")
            .args(["log", "--format=%H"])
            .current_dir(o.proj())
            .output()
            .unwrap();
        let ids: Vec<String> = String::from_utf8_lossy(&log.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        let (second, first) = (ids[0].clone(), ids[1].clone());

        click(cx, o.window, "diff-toolbar-prev-revision");
        crate::agent_sessions::window_tests::wait_until(cx, "the second commit", |cx| {
            commit_of(cx).as_deref() == Some(second.as_str())
        });
        click(cx, o.window, "diff-toolbar-prev-revision");
        crate::agent_sessions::window_tests::wait_until(cx, "the first commit", |cx| {
            commit_of(cx).as_deref() == Some(first.as_str())
        });
        click(cx, o.window, "diff-toolbar-next-revision");
        crate::agent_sessions::window_tests::wait_until(cx, "the second again", |cx| {
            commit_of(cx).as_deref() == Some(second.as_str())
        });
        click(cx, o.window, "diff-toolbar-line-commit");
        crate::agent_sessions::window_tests::wait_until(cx, "the graph", |cx| {
            center(cx) == CenterTab::Graph
        });
    }

    /// The sparkle adds the diff's file to the selected session's chat;
    /// with no session it does nothing (`041`).
    #[gpui_kit::test]
    fn the_sparkle_adds_the_file_to_the_chat(cx: &mut TestAppContext) {
        use crate::agent_sessions::window_tests::{agents, open_with, start, wait_idle};
        let o = open_with(cx, coris_agent::testing::Script::new(), "", review_repo);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-list.txt");
        click(cx, o.window, "diff-toolbar-agent");
        assert!(matches!(
            cx.update(|cx| o.shell.read(cx).center),
            CenterTab::Diff(_)
        ));

        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        click(cx, o.window, "center-tab-diff-0");
        click(cx, o.window, "diff-toolbar-agent");
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Chat);
        let agents = agents(cx, &o);
        let attached: Vec<PathBuf> = cx.update(|cx| {
            let session = agents.read(cx).session(&id).unwrap();
            session
                .attachments
                .iter()
                .filter_map(|a| match &a.source {
                    coris_agent::AttachmentSource::File { path, .. } => Some(path.clone()),
                    _ => None,
                })
                .collect()
        });
        assert_eq!(attached, [o.proj().join("list.txt")]);
    }

    /// ⌘W closes the diff tab even when a file it covers kept the focus.
    #[gpui_kit::test]
    fn close_tab_closes_a_diff_opened_over_a_focused_file(cx: &mut TestAppContext) {
        let o = open_review(cx);
        let (shell, path) = (o.shell.clone(), o.proj().join("list.txt"));
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
        click(cx, o.window, "file-proj-changes-list.txt");
        assert!(matches!(
            cx.update(|cx| o.shell.read(cx).center),
            crate::CenterTab::Diff(_)
        ));
        cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs().is_empty()));
    }

    /// Each ⌘W goes back to the tab shown before the closed one, not to
    /// the chat.
    #[gpui_kit::test]
    fn close_tab_again_and_again_goes_back_through_the_tabs(cx: &mut TestAppContext) {
        let o = open_review(cx);
        let (shell, path) = (o.shell.clone(), o.proj().join("list.txt"));
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
        let center = |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).center);
        let file = center(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        let diff = center(cx);
        click(cx, o.window, "title-settings");
        assert_eq!(center(cx), crate::CenterTab::Settings);
        for back in [diff, file, crate::CenterTab::Chat] {
            cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
            cx.run_until_parked();
            assert_eq!(center(cx), back);
        }
    }

    #[gpui_kit::test]
    fn a_click_on_a_change_opens_its_diff_in_a_tab(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        assert!(present(cx, o.window, "center-tab-diff-0"));
        assert!(present(cx, o.window, "diff-view"));
        assert!(present(cx, o.window, "hunk-0"));
        assert!(present(cx, o.window, "hunk-1"));
        assert!(!present(cx, o.window, "hunk-2"));
        assert!(!present(cx, o.window, "diff-split-old"));

        // The same change shows the same tab.
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-list.txt");
        assert!(!present(cx, o.window, "center-tab-diff-1"));

        // Another file, another tab; an untracked file is one hunk.
        click(cx, o.window, "file-proj-changes-new.txt");
        assert!(present(cx, o.window, "center-tab-diff-1"));
        assert!(present(cx, o.window, "hunk-0"));
        assert!(!present(cx, o.window, "hunk-1"));

        // The close mark closes it and goes back.
        click(cx, o.window, "close-diff-1");
        assert!(!present(cx, o.window, "center-tab-diff-1"));
        assert!(present(cx, o.window, "diff-view"));
    }

    /// `057` FR-003: a diff tab has the file tab's menu, without Pin.
    #[gpui_kit::test]
    fn a_diff_tab_has_the_tab_menu(cx: &mut TestAppContext) {
        let o = open_review(cx);
        let menu = |cx: &mut TestAppContext, tab: &str, item: &str| {
            let tab = tab.to_owned();
            with(cx, o.window, move |w, cx| w.right_click(tab, cx));
            cx.run_until_parked();
            assert!(present(cx, o.window, "tab-menu"));
            assert!(!present(cx, o.window, "tab-menu-pin"));
            click(cx, o.window, item);
            assert!(!present(cx, o.window, "tab-menu"));
        };
        click(cx, o.window, "file-proj-changes-list.txt");
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-new.txt");
        menu(cx, "center-tab-diff-1", "tab-menu-copy-relative-path");
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        assert_eq!(copied.as_deref(), Some("new.txt"));
        menu(cx, "center-tab-diff-1", "tab-menu-close-others");
        assert!(!present(cx, o.window, "center-tab-diff-0"));
        assert!(present(cx, o.window, "center-tab-diff-1"));
        menu(cx, "center-tab-diff-1", "tab-menu-close");
        assert!(cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs().is_empty()));
    }

    #[gpui_kit::test]
    fn open_file_on_a_change_opens_the_file_in_the_editor(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "open-proj-list.txt");
        let paths: Vec<_> = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .docs()
                .iter()
                .map(|d| d.path.clone())
                .collect()
        });
        assert_eq!(paths.len(), 1);
        assert!(paths[0].ends_with("list.txt"), "{paths:?}");
        assert!(!present(cx, o.window, "diff-view"));
    }

    #[gpui_kit::test]
    fn the_parts_have_the_designed_sizes_and_split_applies_to_every_tab(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        assert_eq!(
            height(cx, &o, "diff-header"),
            theme::height(theme::DIFF_HEADER_HEIGHT)
        );
        assert_eq!(
            height(cx, &o, "hunk-0"),
            gpui_kit::px(theme::LINE_HEIGHT_CODE)
        );

        // Split is the choice, but the test window is too narrow for it.
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).diffs.read(cx).mode),
            DiffMode::Split
        );
        assert!(!present(cx, o.window, "diff-split-old"));
        let resize = |cx: &mut TestAppContext, width: f32| {
            cx.simulate_window_resize(
                o.window.into(),
                gpui_kit::size(gpui_kit::px(width), gpui_kit::px(900.)),
            );
            cx.run_until_parked();
        };
        resize(cx, 2400.);
        assert!(present(cx, o.window, "diff-split-old"));
        assert!(present(cx, o.window, "diff-split-new"));
        assert_eq!(
            height(cx, &o, "diff-split-old"),
            gpui_kit::px(theme::SPLIT_HEADER_HEIGHT)
        );
        assert!(present(cx, o.window, "hunk-1"));
        // Every line spans the view; its halves are equal, under the headers.
        let bounds = |cx: &mut TestAppContext, id: String| {
            with(cx, o.window, move |w, _| w.find(id).bounds())
        };
        let view = bounds(cx, "diff-view".into());
        assert_eq!(bounds(cx, "hunk-0".into()).size.width, view.size.width);
        let rows = tab_data(cx, &o, 0).rows(DiffMode::Split).len();
        let at = (0..rows)
            .find(|at| present(cx, o.window, &format!("split-old-{at}")))
            .expect("a split line");
        let (old, new) = (
            bounds(cx, format!("split-old-{at}")),
            bounds(cx, format!("split-new-{at}")),
        );
        // Equal but for the 1 px divider on the new side.
        assert!((old.size.width - new.size.width).abs() <= gpui_kit::px(1.));
        assert_eq!(old.size.width + new.size.width, view.size.width);
        assert_eq!(new.origin.x, bounds(cx, "diff-split-new".into()).origin.x);
        // The hunk line's halves split at the same place.
        assert_eq!(bounds(cx, "hunk-old-0".into()).size.width, old.size.width);

        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-new.txt");
        assert!(
            present(cx, o.window, "diff-split-new"),
            "one mode for every tab"
        );
        let view = |cx: &mut TestAppContext, item: &str| {
            click(cx, o.window, "diff-toolbar-more");
            click(cx, o.window, "diff-menu-view-open");
            click(cx, o.window, item);
        };
        view(cx, "diff-menu-unified");
        assert!(!present(cx, o.window, "diff-split-new"));
        view(cx, "diff-menu-split");
        assert!(present(cx, o.window, "diff-split-new"));
        resize(cx, 800.);
        assert!(!present(cx, o.window, "diff-split-new"));
    }

    /// The index of the first row showing `text` in Unified mode.
    fn row_of(cx: &mut TestAppContext, o: &Opened, text: &str) -> usize {
        let data = tab_data(cx, o, 0);
        data.rows(DiffMode::Unified)
            .iter()
            .position(|r| match r {
                DisplayRow::Unified { file, hunk, line } => data.diffs[*file].hunks[*hunk].lines
                    [*line]
                    .text
                    .contains(text),
                DisplayRow::Hidden { file, gap, line } => {
                    data.gaps[*file][*gap].lines[*line].text == text
                }
                _ => false,
            })
            .unwrap()
    }

    #[test]
    fn gaps_fold_into_one_row_and_open_into_their_lines() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let new = old.replace("\n10\n", "\nten\n");
        let diffs = vec![coris_git::diff_texts(
            Path::new("a.txt"),
            Some(&old),
            Some(&new),
        )];
        let gaps: Vec<Vec<Gap>> = diffs.iter().map(FileDiff::gaps).collect();
        // Lines 1–6 before the hunk (7–13), 14–20 after it.
        assert_eq!(gaps[0].len(), 2);
        let shape = |rows: &[DisplayRow]| -> Vec<String> {
            rows.iter()
                .map(|r| match r {
                    DisplayRow::Gap { gap, open, .. } => format!("gap {gap} {open}"),
                    DisplayRow::Hidden { gap, line, .. } => format!("hidden {gap}.{line}"),
                    DisplayRow::HunkHeader { .. } => "hunk".into(),
                    _ => "line".into(),
                })
                .filter(|r| r != "line")
                .collect()
        };
        let closed = unified_rows(&diffs, &gaps, false, &|_, _| false);
        assert_eq!(shape(&closed), ["gap 0 false", "hunk", "gap 1 false"]);
        let open = split_rows(&diffs, &gaps, false, &|_, gap| gap == 1);
        let mut want = vec!["gap 0 false".to_owned(), "hunk".into(), "gap 1 true".into()];
        want.extend((0..7).map(|l| format!("hidden 1.{l}")));
        assert_eq!(shape(&open), want);
    }

    #[gpui_kit::test]
    fn hidden_lines_open_and_close_and_stay_open_on_reload(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        // list.txt: hunks at 1–5 and 35–40; lines 6–34 are hidden.
        assert_eq!(label(cx, o.window, "diff-gap-0"), "29 hidden lines");
        let rows = tab_data(cx, &o, 0).rows(DiffMode::Unified).len();
        click(cx, o.window, "diff-gap-0");
        assert_eq!(label(cx, o.window, "diff-gap-0"), "Hide 29 lines");
        assert_eq!(tab_data(cx, &o, 0).rows(DiffMode::Unified).len(), rows + 29);
        let at = row_of(cx, &o, "line 6");
        assert!(present(cx, o.window, &format!("diff-code-{at}")));

        // A change on disk reads the diff again; the gap stays open.
        let proj = o.proj();
        write(
            &proj,
            "list.txt",
            &numbered(40)
                .replace("line 2\n", "line 2!\n")
                .replace("line 38\n", "line thirty-eight\n"),
        );
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.on_fs_event(FsEvent::DirChanged(proj.clone()), window, cx)
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "diff-gap-0"), "Hide 29 lines");

        click(cx, o.window, "diff-gap-0");
        assert_eq!(label(cx, o.window, "diff-gap-0"), "29 hidden lines");
        assert_eq!(tab_data(cx, &o, 0).rows(DiffMode::Unified).len(), rows);
        assert!(!present(cx, o.window, "diff-gap-new-0"));

        // In Split the row shows on both columns, split where they are.
        cx.simulate_window_resize(
            o.window.into(),
            gpui_kit::size(gpui_kit::px(2400.), gpui_kit::px(900.)),
        );
        cx.run_until_parked();
        assert!(present(cx, o.window, "diff-split-new"));
        let bounds = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, move |w, _| w.find(id).bounds())
        };
        let (old, new) = (bounds(cx, "diff-gap-old-0"), bounds(cx, "diff-gap-new-0"));
        assert_eq!(new.origin.x, bounds(cx, "diff-split-new").origin.x);
        assert!((old.size.width - new.size.width).abs() <= gpui_kit::px(1.));
        click(cx, o.window, "diff-gap-new-0");
        assert_eq!(label(cx, o.window, "diff-gap-0"), "Hide 29 lines");
    }

    #[gpui_kit::test]
    fn long_lines_wrap_as_the_editor_setting_says(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
            write(proj, "a.txt", "short\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "init"]);
            write(proj, "a.txt", &format!("short\n{}\n", "word ".repeat(80)));
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-a.txt");
        let at = row_of(cx, &o, "word");
        let code = format!("diff-code-{at}");
        let line = gpui_kit::px(theme::LINE_HEIGHT_CODE);
        assert_eq!(height(cx, &o, &code), line, "one row without wrap");

        let shell = o.shell.clone();
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.editors.update(cx, |e, _| e.set_word_wrap(true));
                cx.notify();
            })
        });
        cx.run_until_parked();
        let wrapped = height(cx, &o, &code);
        assert!(wrapped >= line * 2., "{wrapped:?}");
        // The short line above it stays one row.
        assert_eq!(height(cx, &o, &format!("diff-code-{}", at - 1)), line);
    }

    #[gpui_kit::test]
    fn a_line_of_the_diff_can_be_selected_and_copied(cx: &mut TestAppContext) {
        use gpui_kit::test::ClickOptions;
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        let code = format!("diff-code-{}", row_of(cx, &o, "line two"));
        // A double click on the first word selects it.
        let at = gpui_kit::point(gpui_kit::px(4.), gpui_kit::px(8.));
        with(cx, o.window, |w, cx| {
            w.click_with_options(code, ClickOptions::new().with_offset(at).with_count(2), cx)
        });
        cx.run_until_parked();
        with(cx, o.window, |w, cx| w.press("secondary-c", cx));
        cx.run_until_parked();
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("line"));
    }

    #[gpui_kit::test]
    fn the_diff_follows_changes_on_disk(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        assert_eq!(tab_data(cx, &o, 0).diffs[0].added, 2);
        let proj = o.proj();
        write(
            &proj,
            "list.txt",
            &numbered(40)
                .replace("line 2\n", "line two\n")
                .replace("line 20\n", "line twenty\n")
                .replace("line 38\n", "line thirty-eight\n"),
        );
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.on_fs_event(FsEvent::DirChanged(proj.clone()), window, cx)
            })
        })
        .unwrap();
        cx.run_until_parked();
        let data = tab_data(cx, &o, 0);
        assert_eq!(data.diffs[0].added, 3);
        assert_eq!(data.diffs[0].hunks.len(), 3);
        assert!(present(cx, o.window, "hunk-2"));
    }

    /// New data can land where data freed before it was drawn used to be;
    /// the list must still be sized for it.
    #[gpui_kit::test]
    fn shorter_data_at_a_reused_address_resizes_the_list(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        let diffs = cx.update(|cx| o.shell.read(cx).diffs.clone());
        diffs.update(cx, |diffs, cx| {
            let tab = &mut diffs.tabs[0];
            let drawn = Arc::as_ptr(&tab.data);
            for _ in 0..1000 {
                tab.data = Arc::new(DiffData::new(Vec::new(), false));
                if Arc::as_ptr(&tab.data) == drawn {
                    break;
                }
            }
            cx.notify();
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "diff-empty"));
        let count = cx.update(|cx| diffs.read(cx).tabs[0].list.item_count());
        assert_eq!(count, 1);
    }

    #[gpui_kit::test]
    fn view_changes_opens_one_tab_with_every_file(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "view-changes-proj");
        assert!(present(cx, o.window, "center-tab-diff-0"));
        assert!(present(cx, o.window, "diff-file-list.txt"));
        assert!(present(cx, o.window, "diff-file-new.txt"));
        assert_eq!(tab_data(cx, &o, 0).diffs.len(), 2);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "view-changes-proj");
        assert!(!present(cx, o.window, "center-tab-diff-1"));
    }

    #[gpui_kit::test]
    fn hunk_actions_stage_unstage_and_discard(cx: &mut TestAppContext) {
        let o = open_review(cx);
        click(cx, o.window, "file-proj-changes-list.txt");
        assert!(present(cx, o.window, "hunk-stage-0"));
        assert!(present(cx, o.window, "hunk-discard-0"));
        assert!(!present(cx, o.window, "hunk-unstage-0"));

        // The first write in an untrusted folder asks first.
        click(cx, o.window, "hunk-stage-0");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "file-proj-staged-list.txt"));
        assert!(present(cx, o.window, "file-proj-changes-list.txt"));
        assert_eq!(
            tab_data(cx, &o, 0).diffs[0].hunks.len(),
            1,
            "the other hunk"
        );

        // The Staged side offers Unstage and no Discard.
        click(cx, o.window, "file-proj-staged-list.txt");
        assert!(present(cx, o.window, "center-tab-diff-1"));
        assert!(present(cx, o.window, "hunk-unstage-0"));
        assert!(!present(cx, o.window, "hunk-discard-0"));
        assert!(!present(cx, o.window, "hunk-stage-0"));
        click(cx, o.window, "hunk-unstage-0");
        assert!(!present(cx, o.window, "file-proj-staged-list.txt"));
        assert!(
            present(cx, o.window, "diff-empty"),
            "nothing staged is left"
        );

        // Discard asks, and Cancel is the default.
        click(cx, o.window, "center-tab-diff-0");
        assert_eq!(tab_data(cx, &o, 0).diffs[0].hunks.len(), 2);
        click(cx, o.window, "hunk-discard-1");
        assert!(present(cx, o.window, "dialog"));
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(tab_data(cx, &o, 0).diffs[0].hunks.len(), 2);

        click(cx, o.window, "hunk-discard-1");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(tab_data(cx, &o, 0).diffs[0].hunks.len(), 1);
        let text = std::fs::read_to_string(o.proj().join("list.txt")).unwrap();
        assert!(text.contains("line two"));
        assert!(text.contains("line 38\n"));

        // Staging the last hunk leaves nothing to show.
        click(cx, o.window, "hunk-stage-0");
        assert!(present(cx, o.window, "diff-empty"));
    }

    /// `016`: a tab that is open takes the colours of the new appearance.
    #[gpui_kit::test]
    fn colors_follow_the_theme(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
            write(proj, "main.rs", "fn main() {}\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "init"]);
            write(proj, "main.rs", "fn other() {}\n");
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-main.rs");
        let keyword = |cx: &mut TestAppContext| tab_data(cx, &o, 0).styles[0].new[0].1;
        assert_eq!(keyword(cx), gpui_kit::rgb(0xd55fde).into());
        let classic = coris_settings::AppearanceSettings {
            vivid: false,
            ..Default::default()
        };
        cx.update(|cx| crate::apply_theme(&classic, cx));
        cx.run_until_parked();
        assert_eq!(keyword(cx), gpui_kit::rgb(0xc678dd).into());
    }

    #[gpui_kit::test]
    fn colors_arrive_after_the_rows(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
            write(proj, "main.rs", "fn main() {}\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "init"]);
            write(proj, "main.rs", "fn main() {\n    let x = \"a\";\n}\n");
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-main.rs");
        let data = tab_data(cx, &o, 0);
        assert_eq!(data.styles.len(), 1);
        let new = &data.styles[0].new;
        assert!(!new.is_empty(), "the new text is colored");
        let line = data.diffs[0].hunks[0]
            .lines
            .iter()
            .find(|l| l.text.contains("let"))
            .unwrap();
        let range = line.new_range.clone().unwrap();
        assert!(!line_styles(new, &range).is_empty());
    }

    /// `078` FR-001: which diffs show the file as it is now.
    #[test]
    fn the_new_side_is_the_file_as_it_is_now() {
        let (root, path) = (PathBuf::from("/p"), PathBuf::from("a.txt"));
        let now = |key: DiffKey| [key.shows_file_now(false), key.shows_file_now(true)];
        for (side, expected) in [
            (DiffSide::Unstaged, [true, true]),
            (DiffSide::Staged, [true, false]),
            (DiffSide::Commit, [false, false]),
            (DiffSide::Proposed, [false, false]),
        ] {
            let (root, path) = (root.clone(), path.clone());
            let group = DiffKey::Group {
                root: root.clone(),
                side,
            };
            assert_eq!(now(group), expected, "{side:?}");
            assert_eq!(now(DiffKey::File { root, path, side }), expected);
        }
        let id = coris_git::CommitId("1".into());
        let review = DiffKey::Review {
            root: root.clone(),
            session: coris_agent::SessionId("s".into()),
        };
        assert_eq!(now(review), [true, true]);
        for old in [
            DiffKey::Commit {
                root: root.clone(),
                id: id.clone(),
            },
            DiffKey::CommitFile {
                root: root.clone(),
                id,
                path: path.clone(),
            },
            DiffKey::Compare {
                root: root.clone(),
                path: path.clone(),
                side: coris_git::Side::Current,
                base: String::new(),
                other: String::new(),
            },
            DiffKey::Texts {
                root,
                path,
                title: String::new(),
                old: None,
                new: None,
            },
        ] {
            assert_eq!(now(old), [false, false]);
        }
    }

    /// `078` FR-013: a click finds its character after tabs and wide ones,
    /// in a wrapped line and in both halves of Split; a drag selects.
    #[gpui_kit::test]
    fn a_click_in_the_code_is_the_place_of_the_diff(cx: &mut TestAppContext) {
        let long = format!("{}name end", "word ".repeat(80));
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q", "-b", "main"]);
            write(proj, "a.txt", "old name here\nsame\n");
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", "init"]);
            let new = format!("\t\t\u{4f60}\u{597d}\u{1f600} name here\nsame\n{long}\n");
            write(proj, "a.txt", &new);
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "file-proj-changes-a.txt");
        let place = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).diffs.read(cx).tabs()[0].place.clone())
        };
        let shell = o.shell.clone();
        let note = |cx: &mut TestAppContext| {
            cx.update(|cx| shell.update(cx, |s, cx| s.note_at_cursor("Why", cx)));
            cx.run_until_parked();
            with(cx, o.window, |w, _| w.find("code-note").bounds())
        };
        // Clicks the middle of character `at` of `text`, in element `id`.
        let click_char = |cx: &mut TestAppContext, id: &str, text: &str, at: usize| {
            let (id, text) = (id.to_owned(), SharedString::from(text.to_owned()));
            with(cx, o.window, move |w, cx| {
                let bounds = w.find(id.clone()).bounds();
                let wraps = shell_wraps(bounds);
                let run = gpui_kit::TextRun {
                    len: text.len(),
                    font: gpui_kit::font(Fonts::mono(cx)),
                    ..Default::default()
                };
                let font = theme::code(theme::TEXT_BASE);
                let line = theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE);
                let system = w.text_system();
                let wrap = wraps.then_some(bounds.size.width);
                let shaped = system.shape_text(text, font, &[run], wrap, None).unwrap();
                let at = shaped[0].position_for_index(at, line).unwrap();
                let at = at + gpui_kit::point(px(1.), line / 2.);
                w.click_with_options(id, gpui_kit::test::ClickOptions::new().with_offset(at), cx);
            });
            cx.run_until_parked();
        };
        fn shell_wraps(bounds: gpui_kit::Bounds<gpui_kit::Pixels>) -> bool {
            bounds.size.height > theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE) * 1.5
        }

        // Without a place, at the top of the view.
        let view = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let diffs = o.shell.read(cx).diffs.read(cx);
                diffs.tabs()[0].list.viewport_bounds()
            })
        };
        assert_eq!(place(cx), None);
        let (at, top) = (note(cx), view(cx).top());
        assert!((at.top() - top).abs() < px(8.), "{at:?} {top:?}");

        // The new line has 2 tabs, 2 wide characters and an emoji first.
        let first = "\t\t\u{4f60}\u{597d}\u{1f600} name here";
        let new = format!("diff-code-{}", row_of(cx, &o, "\u{1f600}"));
        let name = first.find("name").unwrap();
        click_char(cx, &new, first, name + 2);
        let clicked = place(cx).unwrap();
        assert_eq!(
            (clicked.old_side, clicked.line, clicked.at),
            (false, 1, name + 2)
        );
        // The note is below the name, and goes with the next press.
        let line = with(cx, o.window, {
            let new = new.clone();
            move |w, _| w.find(new).bounds()
        });
        let under = note(cx);
        assert!((under.top() - line.bottom()).abs() < px(2.));
        assert!((under.left() - line.left() - clicked.under.x).abs() < px(2.));
        assert!(clicked.under.x > px(0.));
        let old = format!("diff-code-{}", row_of(cx, &o, "old name"));
        click_char(cx, &old, "old name here", 5);
        assert!(!present(cx, o.window, "code-note"));
        let clicked = place(cx).unwrap();
        assert_eq!((clicked.old_side, clicked.line, clicked.at), (true, 1, 5));
        assert!(current(cx, &o).is_some(), "its change is the current one");

        // With larger code (`016`): the row is higher, a click still finds it.
        look(cx, &o, serde_json::json!({ "code_font_size": 18 }));
        assert_eq!(height(cx, &o, &old), px(29.));
        click_char(cx, &old, "old name here", 10);
        assert_eq!(place(cx).unwrap().at, 10);
        look(cx, &o, serde_json::json!({}));

        // Wrapped, on a later row of the same line.
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.editors.update(cx, |e, _| e.set_word_wrap(true));
                cx.notify();
            })
        });
        cx.run_until_parked();
        let wrapped = format!("diff-code-{}", row_of(cx, &o, "name end"));
        let name = long.find("name").unwrap();
        click_char(cx, &wrapped, &long, name + 1);
        let clicked = place(cx).unwrap();
        assert_eq!((clicked.line, clicked.at), (3, name + 1));
        assert!(clicked.under.y > size(theme::LINE_HEIGHT_CODE));

        // Both halves of Split, where a line that is the same has two sides.
        let size = gpui_kit::size(px(2400.), px(900.));
        cx.simulate_window_resize(o.window.into(), size);
        cx.run_until_parked();
        let data = tab_data(cx, &o, 0);
        let rows = data.rows(DiffMode::Split);
        let same = |r: &DisplayRow| match r {
            DisplayRow::Split {
                left: Some(l),
                hunk,
                file,
                ..
            } => data.diffs[*file].hunks[*hunk].lines[*l].text == "same",
            _ => false,
        };
        let at = rows.iter().position(same).unwrap();
        click_char(cx, &format!("diff-code-{at}"), "same", 2);
        let clicked = place(cx).unwrap();
        assert_eq!((clicked.old_side, clicked.line, clicked.at), (true, 2, 2));
        click_char(cx, &format!("diff-code-{}", rows.len() + at), "same", 2);
        let clicked = place(cx).unwrap();
        assert_eq!((clicked.old_side, clicked.line, clicked.at), (false, 2, 2));

        // A drag selects, and leaves the place.
        let id = format!("diff-code-{}", rows.len() + at);
        with(cx, o.window, |w, cx| {
            w.render_frame(cx);
            let line = w.find(id).bounds();
            let start = line.origin + gpui_kit::point(px(1.), px(8.));
            w.drag(start, start + gpui_kit::point(px(200.), px(0.)), cx);
        });
        cx.run_until_parked();
        assert_eq!(place(cx), Some(clicked));
        with(cx, o.window, |w, cx| w.press("secondary-c", cx));
        cx.run_until_parked();
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("same"));
    }
}
