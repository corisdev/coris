//! Open files of the center column (`specs/018-editor`): one text buffer per
//! file, its saved state, auto save and the "changed on disk" notice.
//!
//! Reading, writing and telling a foreign change from our own write live in
//! `coris_project::doc`; this entity only holds the open buffers and drives
//! those functions.

mod edits;

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_project::change;
use coris_project::diagram::is_diagram_file;
use coris_project::doc::{
    self, DiskState, DiskVersion, OpenError, SavedMark, TextFormat, check_disk, language_for,
    read_text, write_text,
};
use coris_project::edit::{self, Sel};
use coris_project::indent::{self, Indent};
use coris_project::media::MediaKind;
use coris_project::replace::{self, FileError, LineOutcome, Replacement, UndoText};
use coris_project::results::FileLines;
use coris_project::search::Matcher;
use coris_settings::AutoSave;
use gpui_kit::component::RopeExt as _;
use gpui_kit::component::input::{
    Cut, EditorState, Escape, GutterDecoration, GutterDecorationCollection, InputEvent,
    LineDecoration, LineDecorationCollection, LineDecorationProvider, Paste, Position, Replace,
    Search, TabSize, TextDecoration, TextDecorationCollection,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, Entity,
    EntityInputHandler as _, EventEmitter, Focusable as _, HighlightStyle, InteractiveElement as _,
    IntoElement, KeyDownEvent, Keystroke, MouseMoveEvent, ParentElement as _, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, Window, div, relative,
};

use crate::find_bar::FindBar;
use crate::icons::Codicon;
use crate::image_view::{Picture, PictureId, Zoom};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, code_editor};
use crate::{CenterTab, Shell};

/// How long typing must stop before "After delay" saves.
pub const AUTO_SAVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocId(pub u64);

/// Why the buffer and the disk disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Changed,
    Deleted,
}

/// What the entity tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorsEvent {
    /// Tabs were opened or closed, or a buffer started or stopped being
    /// changed.
    Changed,
    /// The text of a buffer changed; `user` unless Coris wrote it: an agent's
    /// write, a reload, or an edit made in another tab of the file.
    Edited { id: DocId, user: bool },
    /// A buffer was written to disk.
    Saved(DocId),
    /// The user's save or auto save wrote this text; an agent's write
    /// through a buffer is not one (`034` local history).
    UserSaved { path: PathBuf, text: String },
    /// A message for the user: a save or read that failed.
    Notice(String),
}

pub struct OpenDoc {
    pub id: DocId,
    /// The path the file was opened by (a symlink stays a symlink).
    pub path: PathBuf,
    /// The canonical path, so one file is one tab.
    pub(crate) key: PathBuf,
    pub state: Entity<EditorState>,
    /// What Tab puts in, and what formatting is asked for.
    pub(crate) indent: Indent,
    format: TextFormat,
    disk: DiskVersion,
    saved: SavedMark,
    modified: bool,
    /// Whether the buffer wraps, and shows whitespace, as last applied.
    wrap: bool,
    whitespace: bool,
    /// A Markdown or SVG file shown rendered instead of as text (Ctrl Shift
    /// V).
    pub preview: bool,
    /// Where the preview of a Markdown file is scrolled to.
    pub(crate) preview_scroll: ScrollHandle,
    /// An image (`050`): a raster file has no text and is always a picture;
    /// an SVG is one while `preview` is on.
    pub picture: Option<Picture>,
    /// Kept leftmost, shrunk to its icon and spared by the bulk close
    /// items (`018` FR-019).
    pub pinned: bool,
    /// A tab that following (`030` R4) or a search result (`010` US2)
    /// opened: the next one in its group takes its place. The user's first
    /// edit or a double click on the tab makes it a normal tab.
    pub preview_tab: bool,
    /// Opened from a definition outside every folder: typing does nothing
    /// (`019` US5 s6).
    pub read_only: bool,
    pub notice: Option<Notice>,
    /// Applied the first time the tab is shown.
    pending: Option<Position>,
    save_failed: bool,
    autosave: Option<Task<()>>,
    /// The matches of the last search opened in this file.
    found: Option<Found>,
    /// The find bar, once it was opened; it keeps its fields while closed.
    pub find: Option<Entity<FindBar>>,
    /// The commands applied, for their Undo and Redo (`068` R2).
    steps: Vec<edits::EditStep>,
    /// The running searches of Add Next Occurrence and Expand Selection.
    occurrences: Option<edits::Occurrences>,
    expansion: Option<edits::Expansion>,
    /// The text Coris last wrote into the buffer: a change that leaves it is
    /// not the user's (`068` R9).
    own_text: Option<SavedMark>,
    /// The cursor when last seen, to re-render the status bar on a move.
    cursor: Position,
    /// Rows of the agents' pending hunks (US3a.4), set by the shell as it
    /// renders and painted by `_agent_marks`.
    agent_rows: Rc<RefCell<Vec<Range<usize>>>>,
    _agent_marks: LineDecorationCollection,
    /// Rows with problems and their worst severity, set by the shell when
    /// diagnostics change (`019`).
    problem_rows: Rc<RefCell<Vec<(usize, coris_lsp::diagnostics::Severity)>>>,
    _problem_marks: LineDecorationCollection,
    /// The bar on the lines the selected session's agent added (`012`
    /// US2); only while there are some, as the strip takes gutter room.
    agent_lines: Option<GutterDecorationCollection>,
    /// The strip of `agent_lines` has room for the marks of tests (`077`).
    test_marks: bool,
    /// The row the followed agent is at (`030` R5).
    follow_row: Rc<std::cell::Cell<Option<usize>>>,
    _follow_mark: LineDecorationCollection,
    _subscriptions: [Subscription; 2],
}

/// What a replacement did in an open file (`072`).
pub struct TabChange {
    pub outcomes: Vec<LineOutcome>,
    /// `None` when nothing changed. Over the text of the tab when `unsaved`,
    /// else over the file's.
    pub undo: Option<UndoText>,
    pub unsaved: bool,
}

/// The edits for one open file, over the text its tabs show (`075`).
pub struct TabEdits {
    pub id: DocId,
    pub path: PathBuf,
    /// The text they were made for.
    pub text: SavedMark,
    pub edits: Vec<(Range<usize>, String)>,
}

/// An open file that [`Editors::change_files`] changed.
pub struct ChangedTab {
    pub root: PathBuf,
    pub rel: PathBuf,
    /// Over the text of the tab when `unsaved`, else over the file's.
    pub undo: UndoText,
    pub unsaved: bool,
}

/// The highlights of a search in one file (`specs/010-search`, R7).
struct Found {
    text: TextDecorationCollection,
    line: LineDecorationCollection,
    current: usize,
    /// The place is one of the References tab's, not a search result.
    reference: bool,
}

/// Matches of a search, marked in the text.
pub(crate) fn match_marks(ranges: impl IntoIterator<Item = Range<usize>>) -> Vec<TextDecoration> {
    let style = HighlightStyle {
        background_color: Some(color(theme::MATCH_HIGHLIGHT).into()),
        color: Some(color(theme::FOREGROUND_BRIGHT).into()),
        ..HighlightStyle::default()
    };
    ranges
        .into_iter()
        .map(|r| TextDecoration::new(r, style))
        .collect()
}

/// Paints the row of the current match.
pub(crate) struct CurrentRow(pub(crate) usize, pub(crate) u32);

impl LineDecorationProvider for CurrentRow {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        if rows.contains(&self.0) {
            vec![LineDecoration::new(self.0).with_background(color(self.1).into())]
        } else {
            Vec::new()
        }
    }
}

/// Marks the rows of the agents' pending hunks with the agent bar.
struct AgentRows(Rc<RefCell<Vec<Range<usize>>>>);

impl LineDecorationProvider for AgentRows {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        self.0
            .borrow()
            .iter()
            .flat_map(|r| r.start.max(rows.start)..r.end.min(rows.end))
            .map(|row| {
                LineDecoration::new(row)
                    .with_background(color(theme::APPROVAL_BACKGROUND).into())
                    .with_gutter_icon(Codicon::CircleFilled.path(), color(theme::AGENT).into())
            })
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// Marks the row the followed agent is at (`030` US1).
struct FollowRow(Rc<std::cell::Cell<Option<usize>>>);

impl LineDecorationProvider for FollowRow {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        self.0
            .get()
            .filter(|row| rows.contains(row))
            .map(|row| {
                LineDecoration::new(row).with_background(color(theme::APPROVAL_BACKGROUND).into())
            })
            .into_iter()
            .collect()
    }
}

/// Marks the rows with problems (`019` US2.1): the error tint, and a
/// severity mark in the gutter.
struct ProblemRows(Rc<RefCell<Vec<(usize, coris_lsp::diagnostics::Severity)>>>);

impl LineDecorationProvider for ProblemRows {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        use coris_lsp::diagnostics::Severity;
        self.0
            .borrow()
            .iter()
            .filter(|(row, _)| rows.contains(row))
            .map(|&(row, severity)| {
                let (icon, token) = match severity {
                    Severity::Error => (Codicon::Error, theme::DANGER),
                    Severity::Warning => (Codicon::Warning, theme::WARNING),
                    Severity::Information | Severity::Hint => (Codicon::Info, theme::PRIMARY),
                };
                let line =
                    LineDecoration::new(row).with_gutter_icon(icon.path(), color(token).into());
                if severity == Severity::Error {
                    line.with_background(color(theme::ERROR_LINE_BACKGROUND).into())
                } else {
                    line
                }
            })
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// Byte offset of a zero-based line and character column, both clamped.
pub fn offset_of(text: &str, line: u32, column: u32) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => break,
        }
    }
    let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    text[start..end]
        .char_indices()
        .nth(column as usize)
        .map_or(end, |(at, _)| start + at)
}

/// Puts the cursor on `offset` of `text` and its line in the middle of the
/// view, and focuses the editor.
pub(crate) fn put_in_the_middle(
    state: &Entity<EditorState>,
    text: &str,
    offset: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let position = position_of(text, offset);
    state.update(cx, |state, cx| {
        state.set_cursor_position(position, window, cx);
        if !center(state, offset, cx) {
            // Not drawn yet: the first layout brings the cursor in with
            // this margin, which stops at half the view.
            state.set_cursor_surrounding_lines(Some(usize::MAX), window, cx);
        }
    });
}

/// Scrolls the line of `offset` to the middle of the view; false before the
/// first layout, which has no view yet.
pub(crate) fn center(
    state: &mut EditorState,
    offset: usize,
    cx: &mut Context<EditorState>,
) -> bool {
    let Some(line) = state.line_height() else {
        return false;
    };
    let row = state.display_map().offset_to_display_row(offset, false);
    let line = f64::from(line.as_f32());
    let view = f64::from(state.input_bounds().size.height.as_f32());
    // The editor stops at the ends of the file (`067`).
    state.set_scroll_y_f64((view - line) / 2. - row as f64 * line, cx);
    true
}

/// The line and column of the byte `offset`.
fn position_of(text: &str, offset: usize) -> Position {
    let line = text[..offset].rsplit('\n').next().unwrap_or_default();
    Position::new(row_of(text, offset) as u32, line.chars().count() as u32)
}

/// Where `new` differs from `old`: the start, and the end in each, as byte
/// offsets on character boundaries.
pub(crate) fn changed_span(old: &str, new: &str) -> (usize, usize, usize) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let room = old.len().min(new.len()) - start;
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (start, old.len() - tail, new.len() - tail)
}

/// Zero-based row of a byte offset.
pub(crate) fn row_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count()
}

pub struct Editors {
    docs: Vec<OpenDoc>,
    next: u64,
    auto_save: AutoSave,
    /// `editor.word_wrap`; buffers take it when shown or toggled.
    word_wrap: bool,
    /// `editor.render_whitespace`, taken as `word_wrap` is.
    render_whitespace: bool,
    /// `editor.font_size`, in pixels.
    font_size: f32,
    /// The line or lines last cut whole. While the clipboard still holds
    /// them, Paste puts one line above the cursor's.
    cut_line: Option<String>,
}

/// What Save All could not save.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SaveAll {
    /// The names of the files that changed or are gone on disk.
    pub skipped: Vec<String>,
    /// Messages that name the file and the reason.
    pub failed: Vec<String>,
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

impl EventEmitter<EditorsEvent> for Editors {}

fn tab_size(indent: Indent) -> TabSize {
    TabSize {
        tab_size: indent.size,
        hard_tabs: indent.tabs,
    }
}

impl Editors {
    pub fn new() -> Self {
        Self {
            docs: Vec::new(),
            next: 1,
            auto_save: AutoSave::Off,
            word_wrap: false,
            render_whitespace: false,
            font_size: theme::TEXT_BASE,
            cut_line: None,
        }
    }

    pub fn docs(&self) -> &[OpenDoc] {
        &self.docs
    }

    pub fn doc(&self, id: DocId) -> Option<&OpenDoc> {
        self.docs.iter().find(|d| d.id == id)
    }

    fn doc_mut(&mut self, id: DocId) -> Option<&mut OpenDoc> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    pub fn is_modified(&self, id: DocId) -> bool {
        self.doc(id).is_some_and(|d| d.modified)
    }

    pub fn modified_ids(&self) -> Vec<DocId> {
        self.docs
            .iter()
            .filter(|d| d.modified)
            .map(|d| d.id)
            .collect()
    }

    #[cfg(test)]
    pub fn auto_save(&self) -> AutoSave {
        self.auto_save
    }

    pub fn set_auto_save(&mut self, mode: AutoSave) {
        self.auto_save = mode;
    }

    /// The wrap new and shown buffers take; see [`Self::apply_word_wrap`].
    pub fn set_word_wrap(&mut self, wrap: bool) {
        self.word_wrap = wrap;
    }

    /// `editor.word_wrap`, which diff tabs follow too.
    pub fn word_wrap(&self) -> bool {
        self.word_wrap
    }

    pub fn set_font_size(&mut self, px: f32) {
        self.font_size = px;
    }

    /// `editor.font_size`, which every buffer is drawn at.
    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Brings every open buffer to the current wrap.
    pub fn apply_word_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wrap = self.word_wrap;
        for doc in self.docs.iter_mut().filter(|d| d.wrap != wrap) {
            doc.wrap = wrap;
            doc.state
                .update(cx, |s, cx| s.set_soft_wrap(wrap, window, cx));
        }
    }

    /// Whether buffers mark spaces and tabs; see
    /// [`Self::apply_render_whitespace`].
    pub fn set_render_whitespace(&mut self, show: bool) {
        self.render_whitespace = show;
    }

    /// Brings every open buffer to the current setting.
    pub fn apply_render_whitespace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.render_whitespace;
        for doc in self.docs.iter_mut().filter(|d| d.whitespace != show) {
            doc.whitespace = show;
            doc.state
                .update(cx, |s, cx| s.set_show_whitespaces(show, window, cx));
        }
    }

    #[cfg(test)]
    pub fn shows_whitespace(&self, id: DocId) -> Option<bool> {
        self.doc(id).map(|d| d.whitespace)
    }

    /// Shows a Markdown, SVG or Mermaid file rendered or as text; other files stay
    /// as they are. Returns whether it is rendered now.
    pub fn set_preview(&mut self, id: DocId, preview: bool, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc_mut(id) else {
            return false;
        };
        doc.preview = preview && has_preview(&doc.path);
        cx.notify();
        doc.preview
    }

    #[cfg(test)]
    pub fn wraps(&self, id: DocId) -> Option<bool> {
        self.doc(id).map(|d| d.wrap)
    }

    /// The text of a buffer.
    pub fn text(&self, id: DocId, cx: &gpui_kit::App) -> Option<String> {
        self.doc(id).map(|d| d.state.read(cx).value().to_string())
    }

    /// Zero-based line of the cursor.
    pub fn cursor_line(&self, id: DocId, cx: &gpui_kit::App) -> u32 {
        self.doc(id)
            .map_or(0, |d| d.state.read(cx).cursor_position().line)
    }

    /// One-based first and last line of the selection, or the cursor's
    /// line twice. A selection ending at the start of a line leaves that
    /// line out, as VS Code does.
    pub fn selected_lines(&self, id: DocId, cx: &gpui_kit::App) -> (usize, usize) {
        let Some(doc) = self.doc(id) else {
            return (1, 1);
        };
        let state = doc.state.read(cx);
        let range = state.selected_range();
        if range.is_empty() {
            let line = state.cursor_position().line as usize + 1;
            return (line, line);
        }
        let text = state.value();
        let line_at = |offset: usize| text[..offset.min(text.len())].matches('\n').count() + 1;
        let first = line_at(range.start);
        let mut last = line_at(range.end);
        if last > first && text[..range.end.min(text.len())].ends_with('\n') {
            last -= 1;
        }
        (first, last)
    }

    /// The tab whose file is `path`, if open.
    pub fn find(&self, path: &Path) -> Option<DocId> {
        let key = canonical(path);
        self.docs.iter().find(|d| d.key == key).map(|d| d.id)
    }

    /// Opens `path`, or returns the tab it is already open in.
    pub fn open(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<DocId, OpenError> {
        if let Some(id) = self.find(path) {
            return Ok(id);
        }
        if let Some(kind) = MediaKind::of(path).filter(|k| k.is_raster()) {
            return Ok(self.open_image(path, kind, window, cx));
        }
        let loaded = read_text(path)?;
        let saved = SavedMark::new(&loaded.text);
        let id = self.add_doc(
            path,
            loaded.text,
            (loaded.format, loaded.disk, saved),
            window,
            cx,
        );
        cx.emit(EditorsEvent::Changed);
        cx.notify();
        Ok(id)
    }

    /// Opens a raster image: an empty buffer that is never edited, and the
    /// picture, decoded off the UI thread.
    fn open_image(
        &mut self,
        path: &Path,
        kind: MediaKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DocId {
        let disk = doc::disk_version(path).unwrap_or(DiskVersion {
            modified: None,
            len: 0,
        });
        let marks = (TextFormat::default(), disk, SavedMark::new(""));
        let id = self.add_doc(path, String::new(), marks, window, cx);
        if let Some(doc) = self.doc_mut(id) {
            doc.picture = Some(Picture::new(kind, disk.len));
        }
        self.load_picture(id, cx);
        cx.emit(EditorsEvent::Changed);
        cx.notify();
        id
    }

    /// Reads and decodes the raster file of `id` again.
    fn load_picture(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some((path, kind)) = self
            .doc(id)
            .and_then(|d| Some((d.path.clone(), d.picture.as_ref()?.kind)))
        else {
            return;
        };
        let task = crate::image_view::load(path, kind, cx);
        cx.spawn(async move |this, cx| {
            let image = task.await;
            this.update(cx, |this, cx| {
                if let Some(picture) = this.doc(id).and_then(|d| d.picture.clone()) {
                    picture.set_image(image, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Sets the zoom of the image tab `id`.
    pub fn set_zoom(&mut self, id: DocId, zoom: Zoom, cx: &mut Context<Self>) {
        if let Some(picture) = self.doc_mut(id).and_then(|d| d.picture.as_mut()) {
            picture.zoom = zoom;
            cx.notify();
        }
    }

    /// "Open as Text" on an image that could not be decoded: the file as
    /// any other, or the reason it cannot be shown as text.
    pub fn open_as_text(
        &mut self,
        id: DocId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), OpenError> {
        let Some(doc) = self.doc(id) else {
            return Ok(());
        };
        let loaded = read_text(&doc.path)?;
        let state = doc.state.clone();
        let text: SharedString = loaded.text.clone().into();
        state.update(cx, |state, cx| state.set_value(text, window, cx));
        self.read_indent(id, &loaded.text, cx);
        let doc = self.doc_mut(id).expect("checked above");
        if let Some(picture) = doc.picture.take() {
            picture.release(cx);
        }
        doc.format = loaded.format;
        doc.disk = loaded.disk;
        doc.saved = SavedMark::new(&loaded.text);
        doc.steps.clear();
        cx.notify();
        Ok(())
    }

    /// Opens the file of `id` once more, for another editor group: its own
    /// caret and scroll over the same text, kept in step with the others
    /// (`011` US4).
    pub fn open_twin(
        &mut self,
        id: DocId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<DocId> {
        let doc = self.doc(id)?;
        let (path, text) = (doc.path.clone(), doc.state.read(cx).value().to_string());
        let (marks, modified, preview) =
            ((doc.format, doc.disk, doc.saved), doc.modified, doc.preview);
        let twin = self.add_doc(&path, text, marks, window, cx);
        let picture = self
            .doc(id)
            .and_then(|d| d.picture.as_ref())
            .map(Picture::twin);
        if let Some(doc) = self.doc_mut(twin) {
            doc.modified = modified;
            doc.preview = preview;
            doc.picture = picture;
        }
        cx.emit(EditorsEvent::Changed);
        cx.notify();
        Some(twin)
    }

    /// The other tabs of the file of `id`.
    pub fn twins(&self, id: DocId) -> Vec<DocId> {
        let Some(key) = self.doc(id).map(|d| d.key.clone()) else {
            return Vec::new();
        };
        self.docs
            .iter()
            .filter(|d| d.key == key && d.id != id)
            .map(|d| d.id)
            .collect()
    }

    /// Every tab of the file at `path`.
    pub fn docs_of(&self, path: &Path) -> Vec<DocId> {
        let key = canonical(path);
        self.docs
            .iter()
            .filter(|d| d.key == key)
            .map(|d| d.id)
            .collect()
    }

    /// `from` was renamed to `to` on disk: the tabs of it, or of what it
    /// held, now name the new path.
    pub fn retarget(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        for doc in &mut self.docs {
            if let Ok(rest) = doc.path.strip_prefix(from) {
                doc.path = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
                doc.key = canonical(&doc.path);
            }
        }
        cx.notify();
    }

    /// Tab follows the text that was loaded (`075` FR-010).
    fn read_indent(&mut self, id: DocId, text: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc_mut(id) else { return };
        doc.indent = indent::detect(text);
        let (state, size) = (doc.state.clone(), tab_size(doc.indent));
        state.update(cx, |state, cx| state.set_tab_size(size, cx));
    }

    fn add_doc(
        &mut self,
        path: &Path,
        text: String,
        (format, disk, saved): (TextFormat, DiskVersion, SavedMark),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DocId {
        let id = DocId(self.next);
        self.next += 1;
        let language = language_for(path);
        let indent = indent::detect(&text);
        let text_len = text.len() as u64;
        let text: SharedString = text.into();
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .soft_wrap(self.word_wrap)
                // Find and Replace open Coris's own bar.
                .searchable(false)
                .default_value(text)
        });
        state.update(cx, |state, cx| state.set_tab_size(tab_size(indent), cx));
        state.update(cx, |state, _| {
            state.lsp_mut().semantic_tokens_provider =
                Some(crate::syntax_tokens::provider(language));
        });
        let subscription = cx.subscribe_in(
            &state,
            window,
            move |this, _, event: &InputEvent, window, cx| this.on_input(id, event, window, cx),
        );
        let agent_rows = Rc::new(RefCell::new(Vec::new()));
        let agent_marks = state.update(cx, |state, cx| {
            state.create_line_decorations_collection(Rc::new(AgentRows(agent_rows.clone())), cx)
        });
        let problem_rows = Rc::new(RefCell::new(Vec::new()));
        let problem_marks = state.update(cx, |state, cx| {
            state.create_line_decorations_collection(Rc::new(ProblemRows(problem_rows.clone())), cx)
        });
        let follow_row = Rc::new(std::cell::Cell::new(None));
        let follow_mark = state.update(cx, |state, cx| {
            state.create_line_decorations_collection(Rc::new(FollowRow(follow_row.clone())), cx)
        });
        let moves = cx.observe_in(&state, window, move |this, state, window, cx| {
            // Laid out: the margin `show_match` asked for has done its work.
            if state.read(cx).line_height().is_some() {
                state.update(cx, |state, cx| {
                    state.set_cursor_surrounding_lines(None, window, cx)
                });
            }
            let cursor = state.read(cx).cursor_position();
            if let Some(doc) = this.doc_mut(id)
                && doc.cursor != cursor
            {
                doc.cursor = cursor;
                cx.notify();
            }
        });
        self.docs.push(OpenDoc {
            id,
            path: path.to_path_buf(),
            key: canonical(path),
            state,
            format,
            indent,
            disk,
            saved,
            modified: false,
            wrap: self.word_wrap,
            whitespace: false,
            preview: false,
            preview_scroll: ScrollHandle::new(),
            picture: is_drawing(path).then(|| Picture::new(MediaKind::Svg, text_len)),
            pinned: false,
            preview_tab: false,
            read_only: false,
            notice: None,
            pending: None,
            save_failed: false,
            autosave: None,
            found: None,
            find: None,
            steps: Vec::new(),
            occurrences: None,
            expansion: None,
            own_text: None,
            cursor: Position::new(0, 0),
            agent_rows,
            _agent_marks: agent_marks,
            problem_rows,
            _problem_marks: problem_marks,
            agent_lines: None,
            test_marks: false,
            follow_row,
            _follow_mark: follow_mark,
            _subscriptions: [subscription, moves],
        });
        id
    }

    /// Brings the other tabs of the file of `id` to its text: only the
    /// changed span is replaced, so their carets and scroll stay.
    fn sync_twins(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id) else { return };
        let (text, modified) = (doc.state.read(cx).value().to_string(), doc.modified);
        for twin in self.twins(id) {
            let Some(state) = self.doc(twin).map(|d| d.state.clone()) else {
                continue;
            };
            let old = state.read(cx).value().to_string();
            if old == text {
                continue;
            }
            self.wrote(twin, &text);
            let (start, old_end, new_end) = changed_span(&old, &text);
            let utf16 = |s: &str, at: usize| s[..at].encode_utf16().count();
            let range = utf16(&old, start)..utf16(&old, old_end);
            let moved = |at: usize| {
                if at <= start {
                    at
                } else if at >= old_end {
                    at - old_end + new_end
                } else {
                    new_end
                }
            };
            state.update(cx, |state, cx| {
                let selections: Vec<(Range<usize>, bool)> = state
                    .selections()
                    .into_iter()
                    .map(|(r, reversed)| (moved(r.start)..moved(r.end), reversed))
                    .collect();
                let scroll = state.scroll_offset();
                state.replace_text_in_range(Some(range), &text[start..new_end], window, cx);
                state.set_selections(selections, cx);
                state.set_scroll_offset(scroll, cx);
            });
            if let Some(doc) = self.doc_mut(twin) {
                doc.modified = modified;
            }
        }
    }

    /// Coris is about to put `text` into the buffer.
    fn wrote(&mut self, id: DocId, text: &str) {
        if let Some(doc) = self.doc_mut(id) {
            doc.own_text = Some(SavedMark::new(text));
        }
    }

    /// The rows of the agents' pending hunks in the file, painted on the
    /// next frame. Called while the shell renders, so it notifies nothing.
    /// Marks `rows` of the file of `id` with the agent-line bar (`012`
    /// US2), replacing the previous marks; no rows remove the strip.
    pub fn set_agent_lines(&mut self, id: DocId, rows: Vec<Range<usize>>, cx: &mut App) {
        let Some(doc) = self.doc_mut(id) else { return };
        // The marks of tests stand in the same strip, whatever it holds.
        if rows.is_empty() && !doc.test_marks {
            if let Some(marks) = doc.agent_lines.take() {
                marks.dispose(cx);
            }
            return;
        }
        let text = doc.state.read(cx).value().to_string();
        let (bar, width) = match doc.test_marks {
            // `test_marks::column` draws the bar.
            true => (
                gpui_kit::transparent_black(),
                theme::AGENT_LINE_BAR_WIDTH + theme::TEST_MARKS_WIDTH,
            ),
            false => (color(theme::SUCCESS).into(), theme::AGENT_LINE_BAR_WIDTH),
        };
        doc.state.update(cx, |state, cx| {
            state.set_gutter_decorations_width(gpui_kit::px(width), cx)
        });
        let marks: Vec<GutterDecoration> = rows
            .iter()
            .map(|r| {
                // Half-open: the end is the start of the row after.
                let start = offset_of(&text, r.start as u32, 0);
                let end = if r.end >= text.lines().count() {
                    text.len()
                } else {
                    offset_of(&text, r.end as u32, 0)
                };
                GutterDecoration::new(start..end).with_color(bar)
            })
            .collect();
        match &doc.agent_lines {
            Some(collection) => collection.set(marks, cx),
            None => {
                let collection = doc.state.update(cx, |state, cx| {
                    state.create_gutter_decorations_collection(marks, cx)
                });
                doc.agent_lines = Some(collection);
            }
        }
    }

    /// The file of `id` has tests: their marks get a place left of its line
    /// numbers, with or without results (`077` FR-010).
    pub fn set_test_marks(&mut self, id: DocId, on: bool, cx: &mut App) {
        if self.doc(id).is_none_or(|doc| doc.test_marks == on) {
            return;
        }
        let rows = self.agent_bars(id, cx);
        if let Some(doc) = self.doc_mut(id) {
            doc.test_marks = on;
        }
        self.set_agent_lines(id, rows, cx);
    }

    /// The rows with the agent-line bar.
    pub fn agent_bars(&self, id: DocId, cx: &App) -> Vec<Range<usize>> {
        let Some((doc, marks)) = self
            .doc(id)
            .and_then(|d| Some((d, d.agent_lines.as_ref()?)))
        else {
            return Vec::new();
        };
        let text = doc.state.read(cx).text();
        let row = |offset: usize| text.offset_to_position(offset).line as usize;
        (marks.get_ranges(cx).into_iter())
            .map(|r| row(r.start)..row(r.end.saturating_sub(1).max(r.start)) + 1)
            .collect()
    }

    /// The rows the agent-line bar covers now, as the editor tracks them.
    #[cfg(test)]
    pub fn agent_line_rows(&self, id: DocId, cx: &App) -> Vec<Range<usize>> {
        let Some(doc) = self.doc(id) else {
            return Vec::new();
        };
        let text = doc.state.read(cx).value().to_string();
        doc.agent_lines
            .as_ref()
            .map(|c| c.get_ranges(cx))
            .unwrap_or_default()
            .into_iter()
            .map(|r| row_of(&text, r.start)..row_of(&text, r.end))
            .collect()
    }

    /// Whether the file of `id` shows the agent-line bar.
    pub fn has_agent_lines(&self, id: DocId, cx: &App) -> bool {
        let lines = self.doc(id).and_then(|d| d.agent_lines.as_ref());
        lines.is_some_and(|marks| !marks.get_ranges(cx).is_empty())
    }

    pub fn set_agent_rows(&self, id: DocId, rows: Vec<Range<usize>>) {
        if let Some(doc) = self.doc(id) {
            *doc.agent_rows.borrow_mut() = rows;
        }
    }

    /// The rows with problems in the file of `id`, and their worst
    /// severity.
    pub fn set_problem_rows(
        &self,
        id: DocId,
        rows: Vec<(usize, coris_lsp::diagnostics::Severity)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.doc(id) {
            *doc.problem_rows.borrow_mut() = rows;
            doc.state.update(cx, |_, cx| cx.notify());
        }
    }

    #[cfg(test)]
    pub fn problem_rows(&self, id: DocId) -> Vec<(usize, coris_lsp::diagnostics::Severity)> {
        self.doc(id)
            .map(|d| d.problem_rows.borrow().clone())
            .unwrap_or_default()
    }

    /// The tab only shows its file (`019` US5 s6).
    pub fn set_read_only(&mut self, id: DocId, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc_mut(id) {
            doc.read_only = true;
            // The editor element applies it when it renders.
            cx.notify();
        }
    }

    /// Puts the cursor on `line` when the tab is first shown.
    pub fn set_pending_line(&mut self, id: DocId, line: u32) {
        if let Some(doc) = self.doc_mut(id) {
            doc.pending = Some(Position::new(line, 0));
        }
    }

    /// Puts the cursor on `line` and `column`, clamped to the text, when the
    /// tab is next shown, as text rather than rendered.
    pub fn set_pending(&mut self, id: DocId, line: u32, column: u32, cx: &gpui_kit::App) {
        let Some(doc) = self.doc_mut(id) else { return };
        let text = doc.state.read(cx).value();
        doc.pending = Some(position_of(&text, offset_of(&text, line, column)));
        doc.preview = false;
    }

    /// Opens `path` for a look: the tab it is open in, else a new preview
    /// tab in the place of `old`, the preview tabs of the group it will
    /// show in ([`Shell::preview_tabs`]), which are closed.
    pub fn open_preview(
        &mut self,
        path: &Path,
        old: &[DocId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<DocId, OpenError> {
        if let Some(id) = self.find(path) {
            return Ok(id);
        }
        let id = self.open(path, window, cx)?;
        let place = self.docs.iter().position(|d| old.contains(&d.id));
        for doc in old {
            self.close(*doc, cx);
        }
        // Just opened: the last one.
        if let Some(mut doc) = self.docs.pop() {
            doc.preview_tab = true;
            let at = place.unwrap_or(self.docs.len());
            self.docs.insert(at, doc);
        }
        Ok(id)
    }

    /// A restored tab was a preview.
    pub fn set_preview_tab(&mut self, id: DocId) {
        if let Some(doc) = self.doc_mut(id) {
            doc.preview_tab = true;
        }
    }

    /// Makes a preview tab a normal one, which stays open.
    pub fn keep_open(&mut self, id: DocId, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc_mut(id).filter(|d| d.preview_tab) {
            doc.preview_tab = false;
            cx.emit(EditorsEvent::Changed);
            cx.notify();
        }
    }

    /// Marks `row` as the followed agent's place, or clears the mark.
    pub fn set_follow_row(&self, id: DocId, row: Option<usize>) {
        if let Some(doc) = self.doc(id) {
            doc.follow_row.set(row);
        }
    }

    #[cfg(test)]
    pub fn follow_row(&self, id: DocId) -> Option<usize> {
        self.doc(id).and_then(|d| d.follow_row.get())
    }

    /// The tab is about to be shown: apply what waited for a window.
    pub fn show(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_word_wrap(window, cx);
        self.apply_render_whitespace(window, cx);
        let Some(doc) = self.doc_mut(id) else { return };
        let place = doc.pending.take();
        let state = doc.state.clone();
        state.update(cx, |state, cx| match place {
            Some(place) => state.set_cursor_position(place, window, cx),
            None => state.focus(window, cx),
        });
    }

    /// Draws the marks that keep their colour again, after the theme changed.
    pub(crate) fn recolor(&mut self, cx: &mut Context<Self>) {
        for doc in &self.docs {
            if let Some(found) = &doc.found {
                found.text.set(match_marks(found.text.get_ranges(cx)), cx);
            }
            if let Some(find) = &doc.find {
                find.update(cx, |find, cx| find.recolor(cx));
            }
        }
    }

    /// Highlights every match of `matcher` in the file and puts the cursor
    /// on the match at `line` and `column` (clamped to the text).
    pub fn show_match(
        &mut self,
        id: DocId,
        matcher: &Matcher,
        line: u32,
        column: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A match is shown in the text, not the rendered Markdown.
        let Some(doc) = self.doc_mut(id) else { return };
        doc.preview = false;
        let state = doc.state.clone();
        let text = state.read(cx).value().to_string();
        let ranges = matcher.ranges(&text);
        let offset = offset_of(&text, line, column);
        let current = ranges
            .iter()
            .position(|r| r.end > offset)
            .unwrap_or(ranges.len().saturating_sub(1));
        let decorations = match_marks(ranges.iter().cloned());
        let row = ranges
            .get(current)
            .map_or(row_of(&text, offset), |r| row_of(&text, r.start));
        let found = match self.doc_mut(id).and_then(|d| d.found.take()) {
            Some(found) => {
                found.text.set(decorations, cx);
                found
                    .line
                    .set_provider(Rc::new(CurrentRow(row, theme::ELEVATED)), cx);
                Found {
                    current,
                    reference: false,
                    ..found
                }
            }
            None => state.update(cx, |state, cx| Found {
                text: state.create_decorations_collection(decorations, cx),
                line: state.create_line_decorations_collection(
                    Rc::new(CurrentRow(row, theme::ELEVATED)),
                    cx,
                ),
                current,
                reference: false,
            }),
        };
        if let Some(doc) = self.doc_mut(id) {
            doc.found = Some(found);
            doc.pending = None;
        }
        put_in_the_middle(&state, &text, offset, window, cx);
        cx.notify();
    }

    /// Puts the cursor on `line` and `column`, from 0 and clamped to the
    /// text, in the middle of the view, and focuses the editor (`068` R9).
    pub fn jump(
        &mut self,
        id: DocId,
        line: u32,
        column: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The place is in the text, not in the rendered Markdown.
        let Some(doc) = self.doc_mut(id) else { return };
        doc.preview = false;
        doc.pending = None;
        let state = doc.state.clone();
        let text = state.read(cx).value();
        let offset = offset_of(&text, line, column);
        put_in_the_middle(&state, &text, offset, window, cx);
        cx.notify();
    }

    /// Find or Replace in the file: its bar opens, in place of the
    /// highlights of a match opened from Search.
    pub fn open_find(
        &mut self,
        id: DocId,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc_mut(id) else { return };
        if let Some(found) = doc.found.take() {
            found.text.clear(cx);
            found.line.clear(cx);
        }
        let state = doc.state.clone();
        let find = doc
            .find
            .get_or_insert_with(|| cx.new(|cx| FindBar::new(state, window, cx)))
            .clone();
        find.update(cx, |find, cx| find.show(replace, window, cx));
        cx.notify();
    }

    /// The place `show_match` just showed is one of the References tab's.
    pub fn mark_references(&mut self, id: DocId) {
        if let Some(found) = self.doc_mut(id).and_then(|d| d.found.as_mut()) {
            found.reference = true;
        }
    }

    pub fn shows_reference(&self, id: DocId) -> bool {
        self.doc(id)
            .and_then(|d| d.found.as_ref())
            .is_some_and(|f| f.reference)
    }

    /// Removes the highlights of the search, or of the `references`, from
    /// every file.
    pub fn clear_matches(&mut self, references: bool, cx: &mut Context<Self>) {
        for doc in &mut self.docs {
            if let Some(found) = doc.found.take_if(|f| f.reference == references) {
                found.text.clear(cx);
                found.line.clear(cx);
            }
        }
        cx.notify();
    }

    /// "Match K of N" for the file, while it has highlights.
    pub fn match_counter(&self, id: DocId, cx: &App) -> Option<(usize, usize)> {
        let found = self.doc(id)?.found.as_ref()?;
        let total = found.text.get_ranges(cx).len();
        (total > 0).then(|| (found.current.min(total - 1) + 1, total))
    }

    /// Keeps the current match's row painted as edits move it.
    fn follow_current(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id) else { return };
        let Some(found) = &doc.found else { return };
        let ranges = found.text.get_ranges(cx);
        let Some(range) = ranges.get(found.current.min(ranges.len().saturating_sub(1))) else {
            found.line.clear(cx);
            return;
        };
        let text = doc.state.read(cx).value();
        let row = row_of(&text, range.start);
        found
            .line
            .set_provider(Rc::new(CurrentRow(row, theme::ELEVATED)), cx);
    }

    /// The cursor of the file as "Ln L, Col C", one-based.
    pub fn position(&self, id: DocId, cx: &App) -> Option<(u32, u32)> {
        let position = self.doc(id)?.state.read(cx).cursor_position();
        Some((position.line + 1, position.character + 1))
    }

    /// Pins or unpins `id`: a pinned tab moves to the end of the pinned
    /// ones at the left, an unpinned one to just after them.
    pub fn set_pinned(&mut self, id: DocId, pinned: bool, cx: &mut Context<Self>) {
        let Some(from) = self.docs.iter().position(|d| d.id == id) else {
            return;
        };
        let mut doc = self.docs.remove(from);
        doc.pinned = pinned;
        doc.preview_tab &= !pinned;
        let at = self.docs.iter().take_while(|d| d.pinned).count();
        self.docs.insert(at, doc);
        cx.emit(EditorsEvent::Changed);
        cx.notify();
    }

    pub fn close(&mut self, id: DocId, cx: &mut Context<Self>) {
        let picture = self.doc(id).and_then(|d| d.picture.clone());
        self.docs.retain(|d| d.id != id);
        if let Some(picture) = picture {
            picture.release(cx);
        }
        cx.emit(EditorsEvent::Changed);
        cx.notify();
    }

    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        for doc in std::mem::take(&mut self.docs) {
            if let Some(picture) = doc.picture {
                picture.release(cx);
            }
        }
        cx.emit(EditorsEvent::Changed);
        cx.notify();
    }

    fn on_input(
        &mut self,
        id: DocId,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.on_change(id, window, cx),
            InputEvent::Blur if self.auto_save == AutoSave::OnFocusChange => {
                self.auto_save_now(id, cx)
            }
            _ => {}
        }
    }

    /// The text and selections of `id` while its text, not its find bar, has
    /// the focus and no input method is composing.
    fn focused_text(
        &self,
        id: DocId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(String, Vec<Sel>)> {
        let state = self.doc(id)?.state.clone();
        if !state.focus_handle(cx).is_focused(window) {
            return None;
        }
        state.update(cx, |state, cx| {
            if state.marked_text_range(window, cx).is_some() {
                return None;
            }
            let sels = state
                .selections()
                .into_iter()
                .map(|(range, reversed)| Sel { range, reversed })
                .collect();
            Some((state.value().to_string(), sels))
        })
    }

    /// Cut with nothing selected takes the whole line, as in VS Code; the
    /// component would only empty the clipboard. With a selection it cuts.
    fn cut(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some((text, sels)) = self.focused_text(id, window, cx) else {
            return;
        };
        if sels.iter().any(|s| !s.range.is_empty()) {
            return;
        }
        cx.stop_propagation();
        if self.doc(id).is_none_or(|d| d.read_only) {
            return;
        }
        if let Some((line, edit)) = edit::cut_lines(&text, &sels) {
            cx.write_to_clipboard(ClipboardItem::new_string(line.clone()));
            self.cut_line = Some(line);
            self.apply_edit(id, |_, _| Some(edit), window, cx);
        }
    }

    /// A line cut whole is pasted above the cursor's line; anything else is
    /// left to the component.
    fn paste(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.cut_line.clone() else {
            return;
        };
        if self.doc(id).is_none_or(|d| d.read_only)
            || cx.read_from_clipboard().and_then(|c| c.text()).as_ref() != Some(&line)
        {
            return;
        }
        if let Some((text, sels)) = self.focused_text(id, window, cx)
            && let Some(edit) = edit::paste_line(&text, &sels, &line)
        {
            cx.stop_propagation();
            self.apply_edit(id, |_, _| Some(edit), window, cx);
        }
    }

    /// A quote or bracket typed over a selection goes around it.
    fn surround(
        &mut self,
        id: DocId,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut chars = key.key_char.iter().flat_map(|k| k.chars());
        let (Some(typed), None) = (chars.next(), chars.next()) else {
            return;
        };
        if !matches!(typed, '"' | '\'' | '`' | '(' | '[' | '{')
            || key.modifiers.platform
            || key.modifiers.control
            || self.doc(id).is_none_or(|d| d.read_only)
        {
            return;
        }
        if let Some((text, sels)) = self.focused_text(id, window, cx)
            && let Some(edit) = edit::surround(&text, &sels, typed)
        {
            cx.stop_propagation();
            self.apply_edit(id, |_, _| Some(edit), window, cx);
        }
    }

    fn on_change(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) else {
            return;
        };
        let text = doc.state.read(cx).value();
        let modified = doc.saved.is_modified(&text);
        let user = doc.own_text.is_none_or(|own| own.is_modified(&text));
        // The agent's writes are saved at once; a change left unsaved is
        // the user's, and keeps the tab (`030` US1.7).
        let kept = modified && std::mem::take(&mut doc.preview_tab);
        let flipped = modified != doc.modified || kept;
        doc.modified = modified;
        doc.save_failed = false;
        doc.autosave = None;
        doc.occurrences = None;
        doc.expansion = None;
        if modified && self.auto_save == AutoSave::AfterDelay {
            doc.autosave = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(AUTO_SAVE_DELAY).await;
                this.update(cx, |this, cx| this.auto_save_now(id, cx)).ok();
            }));
        }
        self.restore_selections(id, cx);
        self.sync_twins(id, window, cx);
        if flipped {
            cx.emit(EditorsEvent::Changed);
        }
        cx.emit(EditorsEvent::Edited { id, user });
        self.follow_current(id, cx);
        cx.notify();
    }

    /// Saves from auto save: a failure is reported once, then waits for the
    /// next edit.
    fn auto_save_now(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id) else { return };
        if !doc.modified || doc.save_failed {
            return;
        }
        match self.save(id, cx) {
            Ok(()) => self.emit_user_saved(id, cx),
            Err(message) => {
                if let Some(doc) = self.doc_mut(id) {
                    doc.save_failed = true;
                }
                cx.emit(EditorsEvent::Notice(message));
            }
        }
    }

    /// Tells the shell what a save by the user wrote.
    fn emit_user_saved(&self, id: DocId, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id).filter(|d| !is_raster(d)) else {
            return;
        };
        let text = doc.state.read(cx).value().to_string();
        cx.emit(EditorsEvent::UserSaved {
            path: doc.path.clone(),
            text,
        });
    }

    /// Saves every changed buffer (the window lost focus).
    pub fn auto_save_all(&mut self, cx: &mut Context<Self>) {
        if self.auto_save != AutoSave::OnFocusChange {
            return;
        }
        for id in self.modified_ids() {
            self.auto_save_now(id, cx);
        }
    }

    /// Writes the buffer to disk; the error is a message for the user.
    pub fn save(&mut self, id: DocId, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) else {
            return Ok(());
        };
        // A raster image has no text to write.
        if is_raster(doc) {
            return Ok(());
        }
        let text = doc.state.read(cx).value().to_string();
        match write_text(&doc.path, &text, &doc.format) {
            Ok(version) => {
                let saved = SavedMark::new(&text);
                for twin in self.twins(id).into_iter().chain([id]) {
                    let Some(doc) = self.doc_mut(twin) else {
                        continue;
                    };
                    doc.disk = version;
                    doc.saved = saved;
                    doc.modified = false;
                    doc.notice = None;
                    doc.save_failed = false;
                    doc.autosave = None;
                }
                cx.emit(EditorsEvent::Changed);
                cx.emit(EditorsEvent::Saved(id));
                cx.notify();
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    /// Saves for the user: a failure becomes a message.
    pub fn save_reporting(&mut self, id: DocId, cx: &mut Context<Self>) -> bool {
        match self.save(id, cx) {
            Ok(()) => {
                self.emit_user_saved(id, cx);
                true
            }
            Err(message) => {
                cx.emit(EditorsEvent::Notice(message));
                false
            }
        }
    }

    /// One tab of every changed file.
    pub fn modified_files(&self) -> Vec<DocId> {
        let mut seen: Vec<&Path> = Vec::new();
        let mut ids = self.modified_ids();
        ids.retain(|id| {
            let key = self.doc(*id).map(|d| d.key.as_path());
            key.is_some_and(|key| {
                let new = !seen.contains(&key);
                seen.push(key);
                new
            })
        });
        ids
    }

    /// Saves the files of `ids`, but for those that changed or are gone on
    /// disk (`068` R10): the disk is looked at first, as the watcher's notice
    /// may be late.
    pub fn save_all(
        &mut self,
        ids: Vec<DocId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SaveAll {
        let mut result = SaveAll::default();
        for id in ids {
            self.check(id, window, cx);
            let Some(doc) = self.doc(id) else { continue };
            if doc.notice.is_some() {
                result.skipped.push(file_name(&doc.path));
                continue;
            }
            match self.save(id, cx) {
                Ok(()) => self.emit_user_saved(id, cx),
                Err(message) => result.failed.push(message),
            }
        }
        result
    }

    /// Writes the text of `id` to `to`, which the tab then is (`068` R11).
    /// Returns the tabs of `to` it closed. Nothing changes when it fails; the
    /// error is a message for the user.
    pub fn save_as(
        &mut self,
        id: DocId,
        to: &Path,
        cx: &mut Context<Self>,
    ) -> Result<Vec<DocId>, String> {
        let Some(doc) = self.doc(id).filter(|d| !is_raster(d)) else {
            return Ok(Vec::new());
        };
        if doc.key == canonical(to) {
            self.save(id, cx)?;
            self.emit_user_saved(id, cx);
            return Ok(Vec::new());
        }
        let replaced = self.docs_of(to);
        if replaced.iter().any(|d| self.is_modified(*d)) {
            return Err(format!(
                "{} is open with unsaved changes. Save or close it first.",
                file_name(to)
            ));
        }
        let text = doc.state.read(cx).value().to_string();
        let disk = write_text(to, &text, &doc.format).map_err(|e| e.to_string())?;
        for other in &replaced {
            self.close(*other, cx);
        }
        let doc = self.doc_mut(id).expect("checked above");
        doc.path = to.to_path_buf();
        doc.key = canonical(to);
        doc.disk = disk;
        doc.saved = SavedMark::new(&text);
        doc.modified = false;
        doc.notice = None;
        doc.save_failed = false;
        doc.autosave = None;
        doc.read_only = false;
        doc.preview_tab = false;
        doc.preview &= has_preview(to);
        let picture = is_drawing(to).then(|| Picture::new(MediaKind::Svg, text.len() as u64));
        let old = std::mem::replace(&mut doc.picture, picture);
        doc.problem_rows.borrow_mut().clear();
        doc.state.clone().update(cx, |state, cx| {
            state.set_highlighter(language_for(to), cx);
            // They hold the old path; the shell sets them again.
            let lsp = state.lsp_mut();
            lsp.hover_provider = None;
            lsp.completion_provider = None;
            lsp.definition_provider = None;
            lsp.show_document = None;
            lsp.inlay_hint_provider = None;
            lsp.semantic_tokens_provider = Some(crate::syntax_tokens::provider(language_for(to)));
            if let Some(diagnostics) = state.diagnostics_mut() {
                diagnostics.clear();
            }
            state.refresh(cx);
        });
        if let Some(old) = old {
            old.release(cx);
        }
        cx.emit(EditorsEvent::Changed);
        cx.emit(EditorsEvent::Saved(id));
        self.emit_user_saved(id, cx);
        cx.notify();
        Ok(replaced)
    }

    /// Something changed in `dir`: look at the open files in it.
    pub fn on_dir_changed(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<DocId> = self
            .docs
            .iter()
            .filter(|d| {
                d.path.parent() == Some(dir) || d.key.parent() == Some(canonical(dir).as_path())
            })
            .map(|d| d.id)
            .collect();
        for id in ids {
            self.check(id, window, cx);
        }
    }

    /// The directories to watch for the open files.
    pub fn watched_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self
            .docs
            .iter()
            .filter_map(|d| d.path.parent().map(Path::to_path_buf))
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }

    pub fn check(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id) else { return };
        match check_disk(&doc.path, &doc.disk) {
            DiskState::Same => {}
            DiskState::Missing => {
                let doc = self.doc_mut(id).expect("checked above");
                if doc.notice != Some(Notice::Deleted) {
                    doc.notice = Some(Notice::Deleted);
                    cx.notify();
                }
            }
            DiskState::Changed => {
                if doc.modified {
                    let doc = self.doc_mut(id).expect("checked above");
                    doc.notice = Some(Notice::Changed);
                    cx.notify();
                } else {
                    self.reload(id, window, cx);
                }
            }
        }
    }

    /// Replaces the listed lines in an open file (`072` R4), as one step of
    /// Undo. Without unsaved edits the file is written too; with them it is
    /// changed in its tabs only and stays unsaved.
    pub fn replace_in_file(
        &mut self,
        id: DocId,
        file: &FileLines,
        with: &Replacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<TabChange, FileError> {
        let text = self.text_to_change(id, &file.rel, window, cx)?;
        let in_tab = replace::apply(&text, &file.lines, with, "\n");
        if self.is_modified(id) {
            self.change_text(id, &in_tab.edits(), window, cx);
            let changed = !in_tab.pieces.is_empty();
            return Ok(TabChange {
                undo: changed.then(|| UndoText::new(&in_tab)),
                outcomes: in_tab.outcomes,
                unsaved: changed,
            });
        }
        let done = replace::replace_file(&file.root, &file.rel, &file.lines, with, true)?;
        let changed = !done.applied.pieces.is_empty();
        if changed {
            self.written(id, &in_tab.text, done.disk, cx);
            self.change_text(id, &in_tab.edits(), window, cx);
        }
        Ok(TabChange {
            undo: changed.then(|| UndoText::new(&done.applied)),
            outcomes: done.applied.outcomes,
            unsaved: false,
        })
    }

    /// Takes a replacement in an open file back; `in_tab` when it was made in
    /// the tab only. False when the file changed since: it is left alone.
    #[allow(clippy::too_many_arguments)]
    pub fn undo_in_file(
        &mut self,
        id: DocId,
        root: &Path,
        rel: &Path,
        undo: &UndoText,
        in_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, FileError> {
        let text = self.text_to_change(id, rel, window, cx)?;
        let before = if in_tab {
            undo.undo(&text)
        } else if self.is_modified(id) {
            None
        } else {
            replace::undo_file(root, rel, undo, true)?.map(|(raw, disk)| {
                let before = doc::normalize(&raw).0;
                self.written(id, &before, disk, cx);
                before
            })
        };
        let Some(before) = before else {
            return Ok(false);
        };
        let (start, old_end, new_end) = changed_span(&text, &before);
        let edit = (start..old_end, before[start..new_end].to_owned());
        self.change_text(id, &[edit], window, cx);
        Ok(true)
    }

    /// Makes one change in several open files, or in none (`075` R2): those
    /// without unsaved edits are written too. One undo step in each.
    pub fn change_files(
        &mut self,
        roots: &[PathBuf],
        files: &[TabEdits],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Vec<ChangedTab>, change::Failed> {
        let mut unsaved = Vec::new();
        let mut to_write = Vec::new();
        for file in files {
            let refuse = |reason: &str| FileError {
                path: file.path.clone(),
                reason: reason.into(),
            };
            let text = self.text_to_change(file.id, &file.path, window, cx)?;
            // Typed in, or read again from the disk.
            if file.text.is_modified(&text) {
                return Err(refuse(change::CHANGED).into());
            }
            if self.is_modified(file.id) {
                let (root, rel) = change::check_place(roots, &file.path)?;
                let applied = change::apply(&text, &file.edits, "\n")
                    .ok_or_else(|| refuse(change::CHANGED))?;
                unsaved.push(ChangedTab {
                    root,
                    rel,
                    undo: UndoText::new(&applied),
                    unsaved: true,
                });
            } else if let Some(disk) = self.doc(file.id).map(|d| d.disk) {
                let raw = std::fs::read_to_string(&file.path).unwrap_or_default();
                let edits = change::to_raw(&raw, &file.edits);
                let path = file.path.clone();
                let file = change::FileChange { path, edits, disk };
                to_write.push(change::prepare(roots, &file)?);
            }
        }
        let written = change::write_all(to_write, true)?;
        let mut done = unsaved;
        for file in written {
            let path = file.path();
            if let Some(tab) = files.iter().find(|f| f.path == path) {
                let text = doc::normalize(&file.applied.text).0;
                self.written(tab.id, &text, file.disk, cx);
            }
            done.push(ChangedTab {
                undo: UndoText::new(&file.applied),
                root: file.root,
                rel: file.rel,
                unsaved: false,
            });
        }
        // Checked above, so none of these fails.
        for file in files {
            self.change_text(file.id, &file.edits, window, cx);
        }
        Ok(done)
    }

    /// Makes `edits` in the tabs of a file, which stays unsaved (`075`
    /// FR-004).
    pub fn change_tab(
        &mut self,
        file: &TabEdits,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), FileError> {
        let text = self.text_to_change(file.id, &file.path, window, cx)?;
        if file.text.is_modified(&text) {
            return Err(FileError {
                path: file.path.clone(),
                reason: change::CHANGED.into(),
            });
        }
        self.change_text(file.id, &file.edits, window, cx);
        Ok(())
    }

    /// The text of a tab, after a look at the disk, or why it cannot be
    /// changed now.
    fn text_to_change(
        &mut self,
        id: DocId,
        rel: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, FileError> {
        self.check(id, window, cx);
        let refuse = |reason: &str| FileError {
            path: rel.to_owned(),
            reason: reason.into(),
        };
        let doc = self.doc(id).ok_or_else(|| refuse("no longer open"))?;
        if doc.read_only {
            return Err(refuse("read-only"));
        }
        let state = doc.state.read(cx);
        if state.is_composing() {
            return Err(refuse("a character is being typed in it"));
        }
        Ok(state.value().to_string())
    }

    /// The file of `id` now holds `text` on disk, as its tabs are about to.
    fn written(&mut self, id: DocId, text: &str, disk: DiskVersion, cx: &mut Context<Self>) {
        let saved = SavedMark::new(text);
        for tab in self.twins(id).into_iter().chain([id]) {
            if let Some(doc) = self.doc_mut(tab) {
                doc.disk = disk;
                doc.saved = saved;
                doc.notice = None;
            }
        }
        if let Some(path) = self.doc(id).map(|d| d.path.clone()) {
            let text = text.to_owned();
            cx.emit(EditorsEvent::Saved(id));
            cx.emit(EditorsEvent::UserSaved { path, text });
        }
    }

    /// Writes an agent's text through an open buffer (027 R4): one edit
    /// the user can undo, then saved. The error is a message for the user.
    pub fn write_through(
        &mut self,
        id: DocId,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(doc) = self.doc(id) else {
            return Err("the file is not open".into());
        };
        let state = doc.state.clone();
        self.wrote(id, &text);
        let text: SharedString = text.into();
        state.update(cx, |state, cx| state.replace_all(text, window, cx));
        self.save(id, cx)
    }

    /// Replaces the buffer, and its other tabs', by what is on disk. A
    /// changed buffer keeps its undo history, so the edits can be brought
    /// back.
    pub fn reload(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        for doc in [id].into_iter().chain(self.twins(id)) {
            self.reload_one(doc, window, cx);
        }
    }

    fn reload_one(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id) else { return };
        if is_raster(doc) {
            let disk = doc::disk_version(&doc.path);
            let doc = self.doc_mut(id).expect("checked above");
            if let Some(disk) = disk {
                doc.disk = disk;
                if let Some(picture) = doc.picture.as_mut() {
                    picture.bytes = disk.len;
                }
            }
            doc.notice = None;
            self.load_picture(id, cx);
            cx.notify();
            return;
        }
        let loaded = match read_text(&doc.path) {
            Ok(loaded) => loaded,
            Err(e) => {
                cx.emit(EditorsEvent::Notice(e.to_string()));
                return;
            }
        };
        let state = doc.state.clone();
        let was_modified = doc.modified;
        let line = state.read(cx).cursor_position().line;
        let focused = state.read(cx).focus_handle(cx).is_focused(window);
        let last_line = loaded.text.matches('\n').count() as u32;
        self.wrote(id, &loaded.text);
        let text: SharedString = loaded.text.clone().into();
        state.update(cx, |state, cx| {
            if was_modified {
                state.replace_all(text, window, cx);
            } else {
                state.set_value(text, window, cx);
            }
            if focused {
                state.set_cursor_position(Position::new(line.min(last_line), 0), window, cx);
            }
        });
        self.read_indent(id, &loaded.text, cx);
        let doc = self.doc_mut(id).expect("checked above");
        if !was_modified {
            // The component's history went with the old text.
            doc.steps.clear();
        }
        doc.format = loaded.format;
        doc.disk = loaded.disk;
        doc.saved = SavedMark::new(&loaded.text);
        doc.modified = false;
        doc.notice = None;
        if let Some(find) = doc.find.clone() {
            // `set_value` tells of no change.
            find.update(cx, |find, cx| find.reloaded(cx));
        }
        cx.emit(EditorsEvent::Changed);
        cx.notify();
    }

    /// "Keep mine": the notice goes away and this disk version is accepted;
    /// the buffer stays changed and the next save overwrites the disk.
    pub fn keep_mine(&mut self, id: DocId, cx: &mut Context<Self>) {
        for twin in [id].into_iter().chain(self.twins(id)) {
            if let Some(doc) = self.doc_mut(twin) {
                if let Some(version) = doc::disk_version(&doc.path) {
                    doc.disk = version;
                }
                doc.notice = None;
            }
        }
        cx.notify();
    }
}

impl Default for Editors {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Tab labels: the file name, with the parent folder in front when two open
/// files share a name.
pub fn tab_labels(paths: &[&Path]) -> Vec<String> {
    let names: Vec<String> = paths
        .iter()
        .map(|p| {
            p.file_name()
                .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into())
        })
        .collect();
    paths
        .iter()
        .zip(&names)
        .map(|(path, name)| {
            if paths
                .iter()
                .zip(&names)
                .any(|(other, n)| n == name && other != path)
                && let Some(parent) = path
                    .parent()
                    .and_then(Path::file_name)
                    .map(|p| p.to_string_lossy())
            {
                format!("{parent}/{name}")
            } else {
                name.clone()
            }
        })
        .collect()
}

/// The parts of the path bar: the folder's name, then the path inside it.
/// A file outside every folder shows its last two components.
pub fn breadcrumb(roots: &[(&str, &Path)], path: &Path) -> Vec<String> {
    let canon = canonical(path);
    for (name, root) in roots {
        let rel = path
            .strip_prefix(root)
            .ok()
            .or_else(|| canon.strip_prefix(canonical(root)).ok());
        if let Some(rel) = rel {
            let mut parts = vec![(*name).to_string()];
            parts.extend(rel.iter().map(|p| p.to_string_lossy().into_owned()));
            return parts;
        }
    }
    let mut parts: Vec<String> = path
        .iter()
        .rev()
        .take(2)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    parts.reverse();
    parts
}

/// What the tab bar needs to know about one open file.
#[derive(Clone, Debug)]
pub struct TabInfo {
    pub id: DocId,
    pub label: String,
    pub modified: bool,
    pub pinned: bool,
    /// A preview tab: its title is italic (`030` R4, `010` US2).
    pub preview: bool,
    /// The file's git status, as the Changes tab shows it (`012` US3).
    pub change: Option<coris_git::ChangeKind>,
}

/// Whether `path` is a Markdown file, which can be shown rendered.
pub fn is_markdown(path: &Path) -> bool {
    language_for(path) == "markdown"
}

/// Whether `path` can be shown rendered or as text: Markdown, SVG and
/// Mermaid.
pub fn has_preview(path: &Path) -> bool {
    is_markdown(path) || is_drawing(path)
}

/// Whether `path` is text that draws one picture: an SVG or a diagram.
fn is_drawing(path: &Path) -> bool {
    MediaKind::of(path) == Some(MediaKind::Svg) || is_diagram_file(path)
}

/// Whether the tab shows a raster image, which has no text.
fn is_raster(doc: &OpenDoc) -> bool {
    doc.picture.as_ref().is_some_and(|p| p.kind.is_raster())
}

/// What the center column shows for the active file.
pub struct FileView {
    pub id: DocId,
    pub crumbs: Vec<String>,
    pub state: Entity<EditorState>,
    pub find: Option<Entity<FindBar>>,
    pub notice: Option<Notice>,
    /// "Match K of N", while the file has search highlights, or
    /// "Reference K of N".
    pub counter: Option<(&'static str, usize, usize)>,
    /// "Agent change K of N", while agents have pending hunks in the file.
    pub agent: Option<(usize, usize)>,
    /// For a Markdown, SVG or Mermaid file: whether it is shown rendered.
    pub preview: Option<bool>,
    /// A Mermaid file.
    pub diagram: bool,
    /// For an image (raster, or SVG): its picture.
    pub picture: Option<Picture>,
    /// The file's name, for the image view's messages.
    pub name: String,
    /// The file's folder, which relative image paths start from.
    pub dir: PathBuf,
    pub(crate) preview_scroll: ScrollHandle,
    /// Git blame of the file (US8).
    pub blame: crate::blame_view::BlameView,
    /// The marks of its tests, in a file that has any (`077`).
    pub tests: Option<crate::test_marks::Column>,
    /// The lines changed since the last commit (`068` US1.9).
    pub line_changes: Option<std::sync::Arc<Vec<coris_git::RowChange>>>,
    /// Why the file has no blame, once it was tried.
    pub blame_reason: Option<String>,
    /// `editor.font_size`, in pixels.
    pub font_size: f32,
    /// "read only" in the path bar (`019` US5 s6).
    pub read_only: bool,
    /// The symbols around the cursor, outermost first, and where each
    /// starts (`019` US6).
    pub symbols: Vec<(String, usize)>,
    /// The file has lines the agent added: the path bar says what the bar
    /// means (`012` FR-007).
    pub agent_legend: bool,
    /// The followed agent's bar (`030` US1).
    pub follow: Option<crate::follow_view::FollowBar>,
}

/// What the path bar says about the agent-line bar.
pub const AGENT_LEGEND: &str = "Green bar: lines the agent added";

/// The id of a center tab's element.
pub fn center_tab_id(tab: CenterTab) -> String {
    match tab {
        CenterTab::Chat => "center-tab-Chat".into(),
        CenterTab::Terminal => "center-tab-Terminal".into(),
        CenterTab::Graph => "center-tab-Graph".into(),
        CenterTab::Rebase => "center-tab-Rebase".into(),
        CenterTab::Settings => "center-tab-Settings".into(),
        CenterTab::Compare => "center-tab-Compare".into(),
        CenterTab::Plan(id) => format!("center-tab-plan-{}", id.0),
        CenterTab::Diagram(id) => format!("center-tab-diagram-{}", id.0),
        CenterTab::Results(id) => format!("center-tab-results-{}", id.0),
        CenterTab::File(id) => format!("center-tab-file-{}", id.0),
        CenterTab::Diff(id) => format!("center-tab-diff-{}", id.0),
        CenterTab::Merge(id) => format!("center-tab-merge-{}", id.0),
        CenterTab::TaskOutput(id) => format!("center-tab-output-{}", id.0),
        CenterTab::Contents(id) => format!("center-tab-contents-{}", id.0),
    }
}

/// The file tabs and the path bar, notice and text of the active file.
/// `peek` is the panel over the text (`078`).
pub fn file_view(view: &FileView, peek: Option<AnyElement>, cx: &mut Context<Shell>) -> AnyElement {
    let follow = view
        .follow
        .clone()
        .map(|bar| crate::follow_view::follow_bar(bar, cx));
    let mono = Fonts::mono(cx);
    let id = view.id;
    let raster = view.picture.as_ref().is_some_and(|p| p.kind.is_raster());
    let last = view.crumbs.len().saturating_sub(1);
    let mut crumbs = div()
        .id("path-bar")
        .h(size(theme::PATH_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .px(size(theme::SPACE_16))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED));
    for (index, part) in view.crumbs.iter().enumerate() {
        if index > 0 {
            crumbs = crumbs.child("\u{203a}");
        }
        crumbs = crumbs.child(if index == last && view.symbols.is_empty() {
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(part.clone())
        } else {
            div().child(part.clone())
        });
    }
    let innermost = view.symbols.len().saturating_sub(1);
    for (index, (name, offset)) in view.symbols.iter().enumerate() {
        let offset = *offset;
        crumbs = crumbs.child("\u{203a}").child(
            div()
                .id(gpui_kit::ElementId::Name(
                    format!("path-symbol-{index}").into(),
                ))
                .cursor_pointer()
                .when(index == innermost, |s| {
                    s.text_color(color(theme::FOREGROUND_BRIGHT))
                })
                .aria_label(name.clone())
                .child(name.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.go_to_symbol_at(id, offset, window, cx)
                }))
                .test_support(),
        );
    }
    let crumbs = crumbs
        .when(view.read_only, |this| {
            this.child(
                div()
                    .id("path-read-only")
                    .text_color(color(theme::MUTED))
                    .child("read only")
                    .test_support(),
            )
        })
        .child(div().flex_1())
        .when(view.agent_legend, |this| {
            this.child(
                div()
                    .id("path-bar-agent-legend")
                    .aria_label(AGENT_LEGEND)
                    .child(AGENT_LEGEND)
                    .test_support(),
            )
        })
        .when_some(view.counter, |this, (word, current, total)| {
            this.child(
                div()
                    .id("match-counter")
                    .aria_label(format!("{word} {current} of {total}"))
                    .child(format!("{word} {current} of {total}"))
                    .test_support(),
            )
        })
        .when(view.preview != Some(true) && !raster, |this| {
            let on = view.blame.gutter;
            let reason = view.blame_reason.clone();
            this.child(
                chip()
                    .id("blame-toggle")
                    .aria_label("Toggle File Blame")
                    .cursor_pointer()
                    .when(on, |c| c.text_color(color(theme::FOREGROUND_BRIGHT)))
                    .when(reason.is_some() && !on, |c| {
                        c.opacity(theme::DISABLED_OPACITY)
                    })
                    .child("Blame")
                    .tooltip(move |window, cx| {
                        let text = reason.clone().unwrap_or_else(|| "Toggle File Blame".into());
                        gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_file_blame(window, cx)
                    }))
                    .test_support(),
            )
        })
        .when_some(view.preview, |this, preview| {
            let label = if preview {
                "Show Source"
            } else {
                "Open Preview"
            };
            this.child(
                chip()
                    .id("markdown-toggle")
                    .aria_label(label)
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_markdown_preview(window, cx)
                    }))
                    .test_support(),
            )
        })
        .test_support();

    let notice = view.notice.map(|notice| {
        let text = match notice {
            Notice::Changed => "Changed on disk",
            Notice::Deleted => "Deleted on disk",
        };
        let mut bar = div()
            .id("file-notice")
            .h(size(theme::BANNER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .px(size(theme::SPACE_16))
            .bg(color(theme::BANNER_WARNING))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::WARNING))
            .child(text)
            .child(div().flex_1());
        if notice == Notice::Changed {
            bar = bar
                .child(
                    chip()
                        .id("notice-reload")
                        .cursor_pointer()
                        .child("Reload")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.editors
                                .update(cx, |editors, cx| editors.reload(id, window, cx));
                        }))
                        .test_support(),
                )
                .child(
                    chip()
                        .id("notice-keep")
                        .cursor_pointer()
                        .child("Keep mine")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.editors
                                .update(cx, |editors, cx| editors.keep_mine(id, cx));
                        }))
                        .test_support(),
                );
        }
        bar.test_support()
    });

    let agent = view.agent.map(|(current, total)| {
        div()
            .id("agent-hunk-bar")
            .h(size(theme::BANNER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .px(size(theme::SPACE_16))
            .bg(color(theme::APPROVAL_BACKGROUND))
            .border_b_1()
            .border_color(color(theme::APPROVAL_BORDER))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::AGENT))
            .child(format!("Agent change {current} of {total}"))
            .child(div().flex_1())
            .child(
                chip()
                    .id("agent-hunk-keep")
                    .cursor_pointer()
                    .child(format!("Keep {}", crate::agent_sessions::KEEP_HINT))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.keep_agent_hunk(cx);
                    }))
                    .test_support(),
            )
            .child(
                chip()
                    .id("agent-hunk-reject")
                    .cursor_pointer()
                    .child(format!("Reject {}", crate::agent_sessions::REJECT_HINT))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.reject_agent_hunk(window, cx);
                    }))
                    .test_support(),
            )
            .test_support()
    });

    div()
        .id("file-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(crumbs)
        .children(follow)
        .children(notice)
        .children(agent)
        .child(
            div()
                .key_context(crate::edit_commands::FILE_EDITOR)
                .when(peek.is_some(), |this| {
                    this.on_action(cx.listener(move |this, _: &Escape, window, cx| {
                        this.peek_escape(CenterTab::File(id), window, cx)
                    }))
                })
                .flex_1()
                .min_h_0()
                .font_family(mono)
                .text_size(theme::code(theme::TEXT_BASE))
                // A click or a caret key far from the last place is a new
                // place for Go Back (`008`, R17).
                .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.record_place(cx)))
                .on_key_up(cx.listener(|this, _, _, cx| this.record_place(cx)))
                // The user's own scroll, click or key pauses following.
                .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                    this.follow_input(id, cx);
                    this.drop_notes(cx);
                }))
                .on_scroll(cx.listener(move |this, _, _, cx| {
                    this.follow_input(id, cx);
                    this.drop_notes(cx);
                }))
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    this.follow_card(event.position, cx)
                }))
                .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    this.follow_input(id, cx);
                    this.editors
                        .update(cx, |e, cx| e.surround(id, &event.keystroke, window, cx));
                }))
                .capture_action(cx.listener(move |this, _: &Cut, window, cx| {
                    this.editors.update(cx, |e, cx| e.cut(id, window, cx))
                }))
                .capture_action(cx.listener(move |this, _: &Paste, window, cx| {
                    this.editors.update(cx, |e, cx| e.paste(id, window, cx))
                }))
                .map(|this| match (view.preview, &view.picture) {
                    (_, Some(picture)) if raster => {
                        let focus = view.state.read(cx).focus_handle(cx);
                        this.child(crate::image_view::render(
                            PictureId::File(id),
                            picture,
                            None,
                            &view.name,
                            &focus,
                            cx,
                        ))
                    }
                    (Some(true), Some(picture)) => {
                        let focus = view.state.read(cx).focus_handle(cx);
                        let text = view.state.read(cx).value().to_string();
                        if view.diagram {
                            let place = crate::diagrams::Place::File(id);
                            return this.child(crate::diagrams::alone(
                                PictureId::File(id),
                                place,
                                picture,
                                text.into(),
                                false,
                                &focus,
                                cx,
                            ));
                        }
                        this.child(crate::image_view::render(
                            PictureId::File(id),
                            picture,
                            Some(&text),
                            &view.name,
                            &focus,
                            cx,
                        ))
                    }
                    (Some(true), None) => this.child(markdown_preview(view, cx)),
                    _ => this.child(
                        div()
                            .size_full()
                            .relative()
                            .overflow_hidden()
                            .flex()
                            .on_action(cx.listener(move |this, _: &Search, window, cx| {
                                this.editors
                                    .update(cx, |e, cx| e.open_find(id, false, window, cx))
                            }))
                            .on_action(cx.listener(move |this, _: &Replace, window, cx| {
                                this.editors
                                    .update(cx, |e, cx| e.open_find(id, true, window, cx))
                            }))
                            // From the bar, or from the text once it has
                            // nothing of its own to close.
                            .when_some(view.find.clone(), |row, find| {
                                row.on_action(move |_: &Escape, window, cx| {
                                    if find.read(cx).is_open() {
                                        find.update(cx, |find, cx| find.close(window, cx));
                                    } else {
                                        cx.propagate();
                                    }
                                })
                            })
                            .when(view.blame.blame.is_some(), |row| {
                                let state = view.state.clone();
                                row.capture_any_mouse_down(
                                    cx.listener(|this, _, _, cx| this.blame_press(cx)),
                                )
                                .on_mouse_move(cx.listener(
                                    move |this, event: &gpui_kit::MouseMoveEvent, window, cx| {
                                        this.blame_hover_code(id, &state, event, window, cx)
                                    },
                                ))
                            })
                            .when(view.blame.gutter, |row| {
                                row.child(crate::blame_view::gutter(
                                    id,
                                    &view.state,
                                    view.blame.blame.clone(),
                                    cx,
                                ))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    // What is open over the text has its
                                    // keys before the text.
                                    .map(|text| crate::completion_menu::over_text(text, id, cx))
                                    .child(
                                        code_editor(&view.state)
                                            .context_menu({
                                                // An empty system menu shows
                                                // nothing: ours opens instead.
                                                let shell = cx.entity().downgrade();
                                                move |menu, window, cx| {
                                                    let at = window.mouse_position();
                                                    let _ = shell.update(cx, |shell, cx| {
                                                        shell.open_editor_menu(id, at, window, cx)
                                                    });
                                                    menu
                                                }
                                            })
                                            .readonly(view.read_only)
                                            .h(relative(1.))
                                            .text_size(size(view.font_size)),
                                    ),
                            )
                            .children(
                                view.line_changes
                                    .clone()
                                    .map(|c| crate::line_changes::marks(&view.state, c)),
                            )
                            .child(crate::blame_view::inline(
                                &view.state,
                                &view.blame,
                                view.font_size,
                            ))
                            .children(
                                view.tests
                                    .clone()
                                    .map(|tests| crate::test_marks::column(id, tests, view, cx)),
                            )
                            .children(view.find.clone()),
                    ),
                }),
        )
        .children(
            view.blame
                .card
                .as_ref()
                .zip(view.blame.blame.as_ref())
                .and_then(|(card, blame)| crate::blame_view::card(card, blame, cx)),
        )
        .children(peek)
        .test_support()
        .into_any_element()
}

/// The local file a preview image reads, relative to the Markdown file's
/// folder; none for a remote one (`https://`, `data:` …), which is not
/// fetched.
fn preview_image(dir: &Path, url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://").unwrap_or(url);
    (!path.contains(':')).then(|| dir.join(path))
}

/// Where a link in a preview goes.
#[derive(Debug, PartialEq, Eq)]
enum PreviewLink {
    /// A file of the project, relative to the Markdown file: opens in Coris.
    File(PathBuf),
    /// A web page or mail address: the system opens it.
    External(String),
    /// An anchor in the page or a scheme Coris does not follow.
    Ignore,
}

fn preview_link(dir: &Path, url: &str) -> PreviewLink {
    if let Some((scheme, _)) = url.split_once(':')
        && !scheme.contains('/')
        && scheme.len() > 1
    {
        return match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" | "mailto" => PreviewLink::External(url.to_owned()),
            "file" => preview_link(dir, url.trim_start_matches("file://")),
            _ => PreviewLink::Ignore,
        };
    }
    let path = url.split(['#', '?']).next().unwrap_or_default();
    if path.is_empty() {
        return PreviewLink::Ignore;
    }
    PreviewLink::File(dir.join(path.replace("%20", " ")))
}

/// VS Code's preview keeps 26 px on each side of the text.
const MD_SIDE_PADDING: f32 = 26.;
/// The space under a block, as VS Code's `margin: 0 0 16px`.
const MD_BLOCK_GAP: f32 = 16.;

/// The look of a Markdown file preview, after VS Code's built-in preview
/// drawn in One Dark Pro (`050` US4). Tables and inline code look as in
/// the chat ([`crate::widgets::markdown_table`]).
fn preview_style(mono: SharedString) -> gpui_kit::base::text::TextViewStyle {
    use crate::widgets::{markdown_inline_code, markdown_table};
    use gpui_kit::{FontWeight, StyleRefinement, Styled as _, rems};
    let c = |token| gpui_kit::Hsla::from(color(token));
    let (table, table_head, table_cell) = markdown_table();
    gpui_kit::base::text::TextViewStyle::default()
        .with_dark(true)
        .with_foreground(c(theme::FOREGROUND))
        .with_muted_foreground(c(theme::MUTED))
        .with_link(c(theme::PRIMARY))
        .with_selection(c(theme::PRIMARY).opacity(0.25))
        .with_code_background(c(theme::SUNKEN))
        .with_border(c(theme::BORDER_STRONG))
        .with_paragraph_gap(rems(MD_BLOCK_GAP / theme::TEXT_MESSAGE))
        .with_heading(move |level| {
            let (em, line) = match level {
                1 => (2., true),
                2 => (1.5, true),
                3 => (1.25, false),
                4 => (1., false),
                5 => (0.875, false),
                _ => (0.85, false),
            };
            let text = if level >= 6 {
                theme::MUTED
            } else {
                theme::FOREGROUND_BRIGHT
            };
            let heading = StyleRefinement::default()
                .text_size(theme::text(theme::TEXT_MESSAGE) * em)
                .text_color(c(text))
                .font_weight(FontWeight::SEMIBOLD);
            if !line {
                return heading;
            }
            heading
                .border_b_1()
                .border_color(c(theme::BORDER_STRONG))
                .pb(size(theme::TEXT_MESSAGE * em * 0.3))
                .mb(size(MD_BLOCK_GAP))
        })
        .with_code_block(
            StyleRefinement::default()
                .bg(c(theme::SUNKEN))
                .rounded(size(4.))
                .border_0()
                .p(size(MD_BLOCK_GAP))
                .font_family(mono.clone())
                .font_features(theme::ligatures())
                .text_size(theme::code(theme::TEXT_BASE))
                .line_height(theme::code_line(20., theme::TEXT_BASE)),
        )
        .with_inline_code_style(markdown_inline_code(mono))
        .with_list_style(StyleRefinement::default().text_color(c(theme::MUTED)))
        .with_blockquote_style(
            StyleRefinement::default()
                .border_l(size(4.))
                .border_color(c(theme::BORDER_STRONG))
                .bg(c(theme::ELEVATED).opacity(0.5))
                .px(size(MD_BLOCK_GAP))
                .text_color(c(theme::MUTED)),
        )
        .with_table(table)
        .with_table_head(table_head)
        .with_table_cell(table_cell)
}

/// A Markdown file rendered, from the buffer so unsaved edits show. Images
/// load only from local files, relative to the file; a remote image is not
/// fetched, since the repository is untrusted.
fn markdown_preview(view: &FileView, cx: &mut Context<Shell>) -> AnyElement {
    use gpui_kit::{ImageSource, Resource};
    let text = view.state.read(cx).value().to_string();
    let dir = view.dir.clone();
    let (link_dir, shell) = (view.dir.clone(), cx.entity().downgrade());
    // The buffer's focus moves here, so the shell's keys (Ctrl Shift V,
    // Save) still reach it while the text is hidden.
    let focus = view.state.read(cx).focus_handle(cx);
    let mono = cx.global::<Fonts>().mono.clone();
    let code_mono = mono.clone();
    let extensions = crate::diagrams::extend(
        Default::default(),
        crate::diagrams::Place::File(view.id),
        std::sync::Arc::new(move |id, text| {
            gpui_kit::base::text::TextView::markdown(id, text)
                .style(preview_style(code_mono.clone()))
                .selectable(true)
                .into_any_element()
        }),
        &shell,
    );
    div()
        .id("markdown-preview")
        .track_focus(&focus)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&view.preview_scroll)
        .font_family(cx.global::<Fonts>().ui.clone())
        .text_size(theme::text(theme::TEXT_MESSAGE))
        .line_height(theme::line(theme::LINE_HEIGHT_MESSAGE, theme::TEXT_MESSAGE))
        .text_color(color(theme::FOREGROUND))
        .child(
            div()
                .id("markdown-column")
                .w_full()
                .max_w(size(theme::CHAT_MAX_WIDTH))
                .mx_auto()
                .px(size(MD_SIDE_PADDING))
                .py(size(theme::SPACE_16))
                .child(
                    gpui_kit::base::text::TextView::markdown(
                        SharedString::from(format!("markdown-{}", view.id.0)),
                        text,
                    )
                    .style(preview_style(mono))
                    .markdown_extensions(extensions)
                    .selectable(true)
                    .on_link_click(
                        move |url, _, window, cx| match preview_link(&link_dir, url) {
                            PreviewLink::File(path) if path.is_file() => {
                                shell
                                    .update(cx, |s, cx| s.open_file_preview(path, window, cx))
                                    .ok();
                            }
                            PreviewLink::File(path) => {
                                crate::toast::show(
                                    crate::toast::Toast::note(format!(
                                        "{} does not exist",
                                        path.display()
                                    )),
                                    window,
                                    cx,
                                );
                            }
                            PreviewLink::External(url) => cx.open_url(&url),
                            PreviewLink::Ignore => {}
                        },
                    )
                    .image_source(move |uri| {
                        match preview_image(&dir, uri.as_ref()) {
                            Some(path) => ImageSource::Resource(Resource::Path(path.into())),
                            None => ImageSource::from(|_: &mut Window, _: &mut App| None),
                        }
                    }),
                )
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod pure_tests {
    use super::*;

    #[test]
    fn equal_names_get_their_parent_folder() {
        let a = Path::new("/p/api/mod.rs");
        let b = Path::new("/p/web/mod.rs");
        let c = Path::new("/p/main.rs");
        assert_eq!(
            tab_labels(&[a, b, c]),
            vec!["api/mod.rs", "web/mod.rs", "main.rs"]
        );
    }

    #[test]
    fn breadcrumb_starts_at_the_folder_name() {
        let root = Path::new("/work/api");
        let roots = [("api", root)];
        assert_eq!(
            breadcrumb(&roots, Path::new("/work/api/src/routes/orders.rs")),
            vec!["api", "src", "routes", "orders.rs"]
        );
        assert_eq!(
            breadcrumb(&roots, Path::new("/elsewhere/dir/x.rs")),
            vec!["dir", "x.rs"]
        );
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use coris_project::FsEvent;
    use coris_workspace::Workspace;
    use gpui_kit::component::input::Undo;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{App, TestAppContext};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    fn sample(proj: &Path) {
        write(proj, "main.rs", "fn main() {}\n");
        write(proj, "other.rs", "// other\n");
        write(proj, "src/mod.rs", "// a\n");
        write(proj, "web/mod.rs", "// b\n");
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
        with(cx, o.window, |_, _| {});
        out
    }

    fn open(cx: &mut TestAppContext, o: &Opened, rel: &str) {
        let path = o.proj().join(rel);
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
    }

    fn editors(o: &Opened, cx: &App) -> Entity<Editors> {
        o.shell.read(cx).editors.clone()
    }

    fn type_text(cx: &mut TestAppContext, o: &Opened, id: u64, text: &'static str) {
        let ed = cx.update(|cx| editors(o, cx));
        let state = cx.update(|cx| ed.read(cx).doc(DocId(id)).unwrap().state.clone());
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert(text, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn buffer(cx: &mut TestAppContext, o: &Opened, id: u64) -> String {
        cx.update(|cx| editors(o, cx).read(cx).text(DocId(id), cx).unwrap())
    }

    fn tab_count(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| editors(o, cx).read(cx).docs().len())
    }

    fn disk(o: &Opened, rel: &str) -> String {
        std::fs::read_to_string(o.proj().join(rel)).unwrap()
    }

    fn dir_changed(cx: &mut TestAppContext, o: &Opened, rel_dir: &str) {
        let dir = o.proj().join(rel_dir);
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(dir));
        with(cx, o.window, |_, _| {});
    }

    fn settings(proj: &Path, editor: &str) {
        write(
            proj,
            ".coris/settings.json",
            &format!("{{ \"editor\": {{ {editor} }} }}"),
        );
    }

    #[gpui_kit::test]
    fn a_click_opens_a_tab_and_the_same_file_opens_once(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        assert!(!present(cx, o.window, "center-tab-file-1"));
        click(cx, o.window, "files-row-proj-main.rs");
        assert!(present(cx, o.window, "center-tab-file-1"));
        assert!(present(cx, o.window, "file-view"));
        assert!(present(cx, o.window, "path-bar"));
        cx.update(|cx| {
            assert_eq!(o.shell.read(cx).center, CenterTab::File(DocId(1)));
        });
        assert_eq!(buffer(cx, &o, 1), "fn main() {}\n");

        click(cx, o.window, "files-row-proj-main.rs");
        assert_eq!(tab_count(cx, &o), 1);
        open(cx, &o, "other.rs");
        assert_eq!(tab_count(cx, &o), 2);
    }

    #[gpui_kit::test]
    fn enter_on_the_selected_file_opens_it_and_the_close_action_closes_the_tab(
        cx: &mut TestAppContext,
    ) {
        let o = open_proj(cx, sample);
        click(cx, o.window, "files-row-proj-main.rs");
        assert_eq!(tab_count(cx, &o), 1);
        cx.update_window(o.window.into(), |_, window, cx| {
            window.dispatch_action(Box::new(crate::editing::CloseTab), cx)
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(tab_count(cx, &o), 0);

        // The row is still selected: Enter in the list opens it again.
        let focus = cx.update(|cx| o.shell.read(cx).files.read(cx).focus.clone());
        with(cx, o.window, |window, cx| window.focus(&focus, cx));
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert_eq!(tab_count(cx, &o), 1);
    }

    #[gpui_kit::test]
    fn the_path_bar_names_the_folder_then_the_path(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "src/mod.rs");
        let crumbs = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .file_view_of(shell.active_doc().unwrap(), cx)
                .unwrap()
                .crumbs
        });
        assert_eq!(crumbs, vec!["proj", "src", "mod.rs"]);
    }

    #[gpui_kit::test]
    fn typing_marks_the_tab_and_undo_clears_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        assert!(!present(cx, o.window, "tab-dot-1"));
        type_text(cx, &o, 1, "// hi\n");
        assert!(present(cx, o.window, "tab-dot-1"));
        assert!(buffer(cx, &o, 1).starts_with("// hi\n"));
        cx.update_window(o.window.into(), |_, window, cx| {
            window.dispatch_action(Box::new(Undo), cx)
        })
        .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert_eq!(buffer(cx, &o, 1), "fn main() {}\n");
        assert!(!present(cx, o.window, "tab-dot-1"));
    }

    fn select(cx: &mut TestAppContext, o: &Opened, id: u64, range: Range<usize>) {
        let state = cx.update(|cx| {
            editors(o, cx)
                .read(cx)
                .doc(DocId(id))
                .unwrap()
                .state
                .clone()
        });
        cx.update(|cx| state.update(cx, |s, cx| s.set_selected_range(range, cx)));
    }

    fn selected(cx: &mut TestAppContext, o: &Opened, id: u64) -> Range<usize> {
        cx.update(|cx| {
            let state = editors(o, cx)
                .read(cx)
                .doc(DocId(id))
                .unwrap()
                .state
                .clone();
            state.read(cx).selected_range()
        })
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        with(cx, o.window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
    }

    fn clipboard(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
    }

    #[gpui_kit::test]
    fn cut_without_a_selection_takes_the_line_and_paste_puts_it_above(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "one\ntwo\nthree\n"));
        open(cx, &o, "a.rs");
        select(cx, &o, 1, 5..5);
        press(cx, &o, "secondary-x");
        assert_eq!(buffer(cx, &o, 1), "one\nthree\n");
        assert_eq!(clipboard(cx).as_deref(), Some("two\n"));
        assert_eq!(selected(cx, &o, 1), 4..4);
        assert!(present(cx, o.window, "tab-dot-1"));
        // One Undo, with the cursor where it was.
        press(cx, &o, "secondary-z");
        assert_eq!(buffer(cx, &o, 1), "one\ntwo\nthree\n");
        assert_eq!(selected(cx, &o, 1), 5..5);

        press(cx, &o, "secondary-x");
        select(cx, &o, 1, 2..2);
        press(cx, &o, "secondary-v");
        assert_eq!(buffer(cx, &o, 1), "two\none\nthree\n");
        assert_eq!(selected(cx, &o, 1), 6..6);

        // A selection is cut and pasted as before.
        select(cx, &o, 1, 0..2);
        press(cx, &o, "secondary-x");
        assert_eq!(clipboard(cx).as_deref(), Some("tw"));
        press(cx, &o, "secondary-v");
        assert_eq!(buffer(cx, &o, 1), "two\none\nthree\n");
    }

    #[gpui_kit::test]
    fn a_quote_or_bracket_typed_over_a_selection_wraps_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.txt", "say hello\n"));
        open(cx, &o, "a.txt");
        select(cx, &o, 1, 4..9);
        press(cx, &o, "\"");
        assert_eq!(buffer(cx, &o, 1), "say \"hello\"\n");
        assert_eq!(selected(cx, &o, 1), 5..10);
        press(cx, &o, "(");
        assert_eq!(buffer(cx, &o, 1), "say \"(hello)\"\n");
        press(cx, &o, "secondary-z");
        press(cx, &o, "secondary-z");
        assert_eq!(buffer(cx, &o, 1), "say hello\n");
        assert_eq!(selected(cx, &o, 1), 4..9);
        // Any other key replaces the selection.
        press(cx, &o, "x");
        assert_eq!(buffer(cx, &o, 1), "say x\n");
    }

    #[gpui_kit::test]
    fn a_read_only_file_keeps_its_text_and_the_clipboard(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.txt", "one\ntwo\n"));
        open(cx, &o, "a.txt");
        cx.update(|cx| {
            editors(&o, cx).update(cx, |e, cx| {
                e.doc_mut(DocId(1)).unwrap().read_only = true;
                cx.notify();
            });
            cx.write_to_clipboard(ClipboardItem::new_string("kept".into()));
        });
        with(cx, o.window, |_, _| {});
        press(cx, &o, "secondary-x");
        select(cx, &o, 1, 0..3);
        press(cx, &o, "\"");
        assert_eq!(buffer(cx, &o, 1), "one\ntwo\n");
        assert_eq!(clipboard(cx).as_deref(), Some("kept"));
    }

    #[gpui_kit::test]
    fn the_save_action_writes_the_buffer_and_keeps_the_line_endings(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "crlf.txt", "a\r\nb\r\n"));
        open(cx, &o, "crlf.txt");
        type_text(cx, &o, 1, "x");
        assert!(present(cx, o.window, "tab-dot-1"));
        cx.update_window(o.window.into(), |_, window, cx| {
            window.dispatch_action(Box::new(crate::editing::Save), cx)
        })
        .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert_eq!(disk(&o, "crlf.txt"), "xa\r\nb\r\n");
        assert!(!present(cx, o.window, "tab-dot-1"));
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_failed_save_keeps_the_buffer_changed(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// edit\n");
        let path = o.proj().join("main.rs");
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms).unwrap();
        act(cx, &o, |s, _, cx| s.save_active(cx));
        assert!(present(cx, o.window, "tab-dot-1"));
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");
    }

    #[gpui_kit::test]
    fn tabs_keep_their_own_buffers_and_equal_names_get_their_folder(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "src/mod.rs");
        open(cx, &o, "web/mod.rs");
        open(cx, &o, "main.rs");
        type_text(cx, &o, 3, "// own\n");
        click(cx, o.window, "center-tab-file-1");
        cx.update(|cx| assert_eq!(o.shell.read(cx).center, CenterTab::File(DocId(1))));
        click(cx, o.window, "center-tab-file-3");
        assert!(buffer(cx, &o, 3).starts_with("// own\n"));
        let labels = cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            tabs.into_iter().map(|t| t.label).collect::<Vec<_>>()
        });
        assert_eq!(labels, vec!["src/mod.rs", "web/mod.rs", "main.rs"]);
    }

    #[test]
    fn preview_images_are_local_files_only() {
        let dir = Path::new("/w/docs");
        assert_eq!(preview_image(dir, "img/a.png"), Some(dir.join("img/a.png")));
        assert_eq!(
            preview_image(dir, "file:///w/a.png"),
            Some(PathBuf::from("/w/a.png"))
        );
        assert_eq!(preview_image(dir, "https://example.com/a.png"), None);
        assert_eq!(preview_image(dir, "data:image/png;base64,AAAA"), None);
    }

    #[gpui_kit::test]
    fn a_markdown_file_from_the_explorer_opens_rendered_and_toggles(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "README.md", "# Title\n\nSome *text*.\n");
            write(p, "main.rs", "fn main() {}\n");
        });
        click(cx, o.window, "files-row-proj-README.md");
        assert!(present(cx, o.window, "markdown-preview"));
        assert_eq!(label(cx, o.window, "markdown-toggle"), "Show Source");
        for key in PREVIEW_TEST_KEY.split(' ') {
            with(cx, o.window, |w, cx| w.press(key, cx));
        }
        cx.run_until_parked();
        assert!(!present(cx, o.window, "markdown-preview"));
        assert_eq!(label(cx, o.window, "markdown-toggle"), "Open Preview");
        click(cx, o.window, "markdown-toggle");
        assert!(present(cx, o.window, "markdown-preview"));
        // Other files open as text, with no toggle.
        click(cx, o.window, "files-row-proj-main.rs");
        assert!(!present(cx, o.window, "markdown-preview"));
        assert!(!present(cx, o.window, "markdown-toggle"));
        // Opened another way (search, Go to file), Markdown is text too.
        click(cx, o.window, "close-tab-1");
        open(cx, &o, "README.md");
        assert!(!present(cx, o.window, "markdown-preview"));
    }

    #[cfg(target_os = "macos")]
    const PREVIEW_TEST_KEY: &str = "cmd-shift-v";
    #[cfg(not(target_os = "macos"))]
    const PREVIEW_TEST_KEY: &str = "ctrl-shift-v";

    #[gpui_kit::test]
    fn alt_z_toggles_word_wrap_in_the_user_settings_and_every_buffer(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        let wraps = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                (
                    shell.editors.read(cx).wraps(DocId(1)),
                    shell.editor_settings().word_wrap,
                )
            })
        };
        assert_eq!(wraps(cx), (Some(false), false));
        with(cx, o.window, |w, cx| w.press("alt-z", cx));
        cx.run_until_parked();
        assert_eq!(wraps(cx), (Some(true), true));
        // A file opened now wraps too.
        open(cx, &o, "other.rs");
        let second = cx.update(|cx| o.shell.read(cx).editors.read(cx).wraps(DocId(2)));
        assert_eq!(second, Some(true));
        with(cx, o.window, |w, cx| w.press("alt-z", cx));
        cx.run_until_parked();
        assert_eq!(wraps(cx), (Some(false), false));
    }

    #[gpui_kit::test]
    fn the_text_follows_editor_font_size(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        let state = cx.update(|cx| {
            editors(&o, cx)
                .read(cx)
                .doc(DocId(1))
                .unwrap()
                .state
                .clone()
        });
        let line_height = |cx: &mut TestAppContext| {
            with(cx, o.window, |_, _| {});
            cx.update(|cx| state.read(cx).line_height().unwrap())
        };
        let before = line_height(cx);
        act(cx, &o, |s, _, cx| {
            s.settings
                .write(coris_settings::Scope::User, "editor.font_size", 20.into())
                .unwrap();
            s.apply_settings_change(cx);
        });
        // Rows are one and a half times the size.
        assert_eq!(line_height(cx), gpui_kit::px(30.));
        assert!(before < gpui_kit::px(30.));
    }

    #[gpui_kit::test]
    fn closing_a_clean_tab_returns_to_the_previous_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        click(cx, o.window, "center-tab-Terminal");
        open(cx, &o, "main.rs");
        click(cx, o.window, "close-tab-1");
        assert_eq!(tab_count(cx, &o), 0);
        cx.update(|cx| assert_eq!(o.shell.read(cx).center, CenterTab::Terminal));
    }

    #[gpui_kit::test]
    fn closing_a_changed_tab_asks_and_each_answer_does_its_thing(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// edit\n");

        click(cx, o.window, "close-tab-1");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(tab_count(cx, &o), 1);
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");

        click(cx, o.window, "close-tab-1");
        click(cx, o.window, "dialog-discard");
        assert_eq!(tab_count(cx, &o), 0);
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");

        open(cx, &o, "main.rs");
        type_text(cx, &o, 2, "// kept\n");
        click(cx, o.window, "close-tab-2");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(tab_count(cx, &o), 0);
        assert_eq!(disk(&o, "main.rs"), "// kept\nfn main() {}\n");
    }

    #[gpui_kit::test]
    fn with_the_confirmation_off_a_changed_tab_closes_without_asking(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            sample(p);
            settings(p, r#""confirm_close_unsaved": false"#);
        });
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// edit\n");
        click(cx, o.window, "close-tab-1");
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(tab_count(cx, &o), 0);
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");
    }

    #[gpui_kit::test]
    fn quitting_asks_once_per_changed_file_and_cancel_stops_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        assert!(
            act(cx, &o, |s, w, cx| s.close_requested(w, cx)),
            "nothing to ask"
        );
        type_text(cx, &o, 1, "// edit\n");
        open(cx, &o, "other.rs");
        type_text(cx, &o, 2, "// edit\n");
        assert!(!act(cx, &o, |s, w, cx| s.close_requested(w, cx)));
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-confirm");
        assert!(
            present(cx, o.window, "dialog"),
            "the second file is asked about"
        );
        click(cx, o.window, "dialog-cancel");
        assert_eq!(disk(&o, "main.rs"), "// edit\nfn main() {}\n");
        assert_eq!(disk(&o, "other.rs"), "// other\n");
        assert_eq!(tab_count(cx, &o), 2);
    }

    #[gpui_kit::test]
    fn opening_another_folder_asks_first_and_cancel_keeps_the_workspace(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let other = o.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// edit\n");
        act(cx, &o, |s, w, cx| s.open_path_or_notify(&other, w, cx));
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        cx.update(|cx| assert_eq!(o.shell.read(cx).workspace.projects.len(), 1));
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).workspace.projects[0].name.clone()),
            "proj"
        );
        assert_eq!(tab_count(cx, &o), 1);

        act(cx, &o, |s, w, cx| s.open_path_or_notify(&other, w, cx));
        click(cx, o.window, "dialog-discard");
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).workspace.projects[0].name.clone()),
            "other"
        );
        assert_eq!(tab_count(cx, &o), 0);
    }

    #[gpui_kit::test]
    fn auto_save_after_the_delay_writes_once_typing_stops(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            sample(p);
            settings(p, r#""auto_save": "after_delay""#);
        });
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// auto\n");
        cx.executor().advance_clock(Duration::from_millis(900));
        cx.run_until_parked();
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n", "not yet");
        type_text(cx, &o, 1, "// more\n");
        cx.executor().advance_clock(Duration::from_millis(900));
        cx.run_until_parked();
        assert_eq!(
            disk(&o, "main.rs"),
            "fn main() {}\n",
            "typing restarted the wait"
        );
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(disk(&o, "main.rs"), "// auto\n// more\nfn main() {}\n");
        with(cx, o.window, |_, _| {});
        assert!(!present(cx, o.window, "tab-dot-1"));
    }

    #[gpui_kit::test]
    fn auto_save_off_writes_nothing_by_itself(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// edit\n");
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");
    }

    #[gpui_kit::test]
    fn auto_save_on_focus_change_writes_when_the_buffer_loses_focus(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            sample(p);
            settings(p, r#""auto_save": "on_focus_change""#);
        });
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// focus\n");
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n");
        // The widget reports a focus that moved away as `Blur`; the headless
        // window does not move focus by itself, so say it here.
        let ed = cx.update(|cx| editors(&o, cx));
        let state = cx.update(|cx| ed.read(cx).doc(DocId(1)).unwrap().state.clone());
        cx.update(|cx| state.update(cx, |_, cx| cx.emit(InputEvent::Blur)));
        cx.run_until_parked();
        assert_eq!(disk(&o, "main.rs"), "// focus\nfn main() {}\n");
    }

    #[gpui_kit::test]
    fn a_failed_auto_save_is_not_retried_until_the_next_edit(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            sample(p);
            settings(p, r#""auto_save": "after_delay""#);
        });
        open(cx, &o, "main.rs");
        let path = o.proj().join("main.rs");
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms.clone()).unwrap();
        type_text(cx, &o, 1, "// edit\n");
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert!(present(cx, o.window, "tab-dot-1"));
        let failed = cx.update(|cx| editors(&o, cx).read(cx).doc(DocId(1)).unwrap().save_failed);
        assert!(failed);
        #[allow(clippy::permissions_set_readonly_false)]
        {
            perms.set_readonly(false);
        }
        std::fs::set_permissions(&path, perms).unwrap();
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(disk(&o, "main.rs"), "fn main() {}\n", "no retry by itself");
        type_text(cx, &o, 1, "// again\n");
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert!(disk(&o, "main.rs").contains("// again\n"));
    }

    #[gpui_kit::test]
    fn a_clean_buffer_follows_the_disk_and_our_own_save_raises_nothing(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        write(&o.proj(), "main.rs", "// from outside, longer\n");
        dir_changed(cx, &o, "");
        assert_eq!(buffer(cx, &o, 1), "// from outside, longer\n");
        assert!(!present(cx, o.window, "tab-dot-1"));
        assert!(!present(cx, o.window, "file-notice"));

        type_text(cx, &o, 1, "// mine\n");
        act(cx, &o, |s, _, cx| s.save_active(cx));
        dir_changed(cx, &o, "");
        assert!(!present(cx, o.window, "file-notice"));
        assert!(!present(cx, o.window, "tab-dot-1"));
    }

    #[gpui_kit::test]
    fn a_changed_buffer_is_kept_and_asks(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// mine\n");
        write(&o.proj(), "main.rs", "// theirs, quite a bit longer\n");
        dir_changed(cx, &o, "");
        assert!(present(cx, o.window, "file-notice"));
        assert!(buffer(cx, &o, 1).starts_with("// mine\n"));
        assert_eq!(disk(&o, "main.rs"), "// theirs, quite a bit longer\n");

        // Keep mine: the notice goes, the buffer stays changed.
        click(cx, o.window, "notice-keep");
        assert!(!present(cx, o.window, "file-notice"));
        assert!(present(cx, o.window, "tab-dot-1"));
        dir_changed(cx, &o, "");
        assert!(
            !present(cx, o.window, "file-notice"),
            "the same version is not reported again"
        );
        write(&o.proj(), "main.rs", "// theirs again, and longer still\n");
        dir_changed(cx, &o, "");
        assert!(present(cx, o.window, "file-notice"));

        // Reload takes the disk text.
        click(cx, o.window, "notice-reload");
        assert_eq!(buffer(cx, &o, 1), "// theirs again, and longer still\n");
        assert!(!present(cx, o.window, "file-notice"));
        assert!(!present(cx, o.window, "tab-dot-1"));
    }

    #[gpui_kit::test]
    fn saving_over_a_changed_disk_overwrites_it_and_clears_the_notice(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "// mine\n");
        write(&o.proj(), "main.rs", "// theirs, quite a bit longer\n");
        dir_changed(cx, &o, "");
        act(cx, &o, |s, _, cx| s.save_active(cx));
        assert_eq!(disk(&o, "main.rs"), "// mine\nfn main() {}\n");
        assert!(!present(cx, o.window, "file-notice"));
    }

    #[gpui_kit::test]
    fn a_deleted_file_keeps_its_tab_and_saving_recreates_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "main.rs");
        std::fs::remove_file(o.proj().join("main.rs")).unwrap();
        dir_changed(cx, &o, "");
        assert!(present(cx, o.window, "file-notice"));
        assert_eq!(tab_count(cx, &o), 1);
        type_text(cx, &o, 1, "// back\n");
        act(cx, &o, |s, _, cx| s.save_active(cx));
        assert_eq!(disk(&o, "main.rs"), "// back\nfn main() {}\n");
        assert!(!present(cx, o.window, "file-notice"));
    }

    #[gpui_kit::test]
    fn files_that_cannot_be_edited_open_no_tab(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "bin.dat", "ab\0cd");
            write(p, "bad.txt", "ok");
            std::fs::write(p.join("bad.txt"), [0xffu8, 0xfe, 0xfa]).unwrap();
            let big = vec![b'a'; coris_project::doc::MAX_FILE_BYTES as usize + 1];
            std::fs::write(p.join("big.log"), big).unwrap();
        });
        for name in ["bin.dat", "bad.txt", "big.log", "missing.rs"] {
            open(cx, &o, name);
            assert_eq!(tab_count(cx, &o), 0, "{name}");
        }
        assert!(!present(cx, o.window, "file-view"));
    }

    fn tab_labels(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            tabs.into_iter().map(|t| t.label.to_string()).collect()
        })
    }

    fn tab_menu(cx: &mut TestAppContext, o: &Opened, tab: u64, item: &str) {
        let tab = format!("center-tab-file-{tab}");
        with(cx, o.window, |w, cx| w.right_click(tab, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "tab-menu"));
        click(cx, o.window, item);
        assert!(
            !present(cx, o.window, "tab-menu"),
            "a choice closes the menu"
        );
    }

    #[gpui_kit::test]
    fn the_tab_menu_closes_tabs_as_vs_code_does(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        for rel in ["main.rs", "other.rs", "src/mod.rs", "web/mod.rs"] {
            open(cx, &o, rel);
        }
        tab_menu(cx, &o, 2, "tab-menu-close-right");
        assert_eq!(tab_labels(cx, &o), vec!["main.rs", "other.rs"]);
        assert_eq!(
            cx.update(|cx| o.shell.read(cx).center),
            CenterTab::File(DocId(2)),
            "the active tab closed: the one the menu was on shows"
        );
        tab_menu(cx, &o, 2, "tab-menu-close-others");
        assert_eq!(tab_labels(cx, &o), vec!["other.rs"]);
        open(cx, &o, "main.rs");
        type_text(cx, &o, 2, "// unsaved\n");
        tab_menu(cx, &o, 2, "tab-menu-close-saved");
        assert_eq!(tab_labels(cx, &o), vec!["other.rs"], "an unsaved tab stays");
        tab_menu(cx, &o, 2, "tab-menu-close-all");
        // The unsaved one is asked about first, as closing it alone would.
        assert_eq!(tab_count(cx, &o), 1);
        click(cx, o.window, "dialog-discard");
        assert_eq!(tab_count(cx, &o), 0);
    }

    fn pinned_labels(cx: &mut TestAppContext, o: &Opened) -> Vec<(String, bool)> {
        cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            tabs.into_iter().map(|t| (t.label, t.pinned)).collect()
        })
    }

    /// FR-019: a pinned tab stays leftmost, as its icon, and the bulk close
    /// items spare it; it comes back pinned.
    #[gpui_kit::test]
    fn pinned_tabs_stay_left_survive_bulk_closes_and_come_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        for rel in ["main.rs", "other.rs", "src/mod.rs", "web/mod.rs"] {
            open(cx, &o, rel);
        }
        tab_menu(cx, &o, 3, "tab-menu-pin");
        assert_eq!(
            pinned_labels(cx, &o),
            vec![
                ("src/mod.rs".into(), true),
                ("main.rs".into(), false),
                ("other.rs".into(), false),
                ("web/mod.rs".into(), false),
            ]
        );
        assert!(!present(cx, o.window, "close-tab-3"), "shrunk to its icon");

        tab_menu(cx, &o, 2, "tab-menu-close-others");
        let labels = |cx: &mut TestAppContext| -> Vec<String> {
            pinned_labels(cx, &o).into_iter().map(|t| t.0).collect()
        };
        assert_eq!(labels(cx), vec!["mod.rs", "other.rs"]);
        open(cx, &o, "main.rs");
        tab_menu(cx, &o, 3, "tab-menu-close-right");
        assert_eq!(labels(cx), vec!["mod.rs"]);
        open(cx, &o, "main.rs");
        tab_menu(cx, &o, 6, "tab-menu-close-all");
        assert_eq!(labels(cx), vec!["mod.rs"], "Close All keeps the pinned tab");

        open(cx, &o, "other.rs");
        act(cx, &o, |s, _, cx| s.save_layout(cx));
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        assert_eq!(
            pinned_labels(cx, &o),
            vec![("mod.rs".into(), true), ("other.rs".into(), false)]
        );

        let id = cx.update(|cx| o.shell.read(cx).file_tabs(cx)[0].id);
        tab_menu(cx, &o, id.0, "tab-menu-pin");
        assert_eq!(
            pinned_labels(cx, &o),
            vec![("mod.rs".into(), false), ("other.rs".into(), false)],
            "Unpin keeps it first, after no pinned tabs"
        );
        // Close on a pinned tab still closes it.
        tab_menu(cx, &o, id.0, "tab-menu-pin");
        tab_menu(cx, &o, id.0, "tab-menu-close");
        assert_eq!(labels(cx), vec!["other.rs"]);
    }

    #[gpui_kit::test]
    fn the_tab_menu_copies_paths_and_reveals_the_file(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "src/mod.rs");
        tab_menu(cx, &o, 1, "tab-menu-copy-relative-path");
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        let rel = Path::new("src").join("mod.rs");
        assert_eq!(copied.as_deref(), Some(rel.to_str().unwrap()));
        tab_menu(cx, &o, 1, "tab-menu-copy-path");
        let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
        assert!(Path::new(&copied).is_absolute() && copied.ends_with(rel.to_str().unwrap()));
        tab_menu(cx, &o, 1, "tab-menu-reveal");
        let selected = cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            files.selected().map(|(_, rel)| rel.to_path_buf())
        });
        assert_eq!(selected, Some(rel));
        assert!(present(cx, o.window, "files-row-proj-src/mod.rs"));
    }

    #[gpui_kit::test]
    fn open_files_come_back_in_order_with_the_active_one(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        open(cx, &o, "src/mod.rs");
        open(cx, &o, "other.rs");
        open(cx, &o, "main.rs");
        click(cx, o.window, "center-tab-file-2");
        // An unsaved edit is not restored.
        type_text(cx, &o, 2, "// unsaved\n");
        std::fs::remove_file(o.proj().join("src/mod.rs")).unwrap();
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        let names = cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            tabs.into_iter().map(|t| t.label).collect::<Vec<_>>()
        });
        assert_eq!(
            names,
            vec!["other.rs", "main.rs"],
            "the deleted file is skipped"
        );
        let active = cx.update(|cx| o.shell.read(cx).center);
        assert!(matches!(active, CenterTab::File(_)));
        let tabs = cx.update(|cx| o.shell.read(cx).file_tabs(cx));
        assert_eq!(active, CenterTab::File(tabs[0].id), "other.rs was active");
        assert_eq!(
            cx.update(|cx| editors(&o, cx).read(cx).text(tabs[0].id, cx).unwrap()),
            "// other\n"
        );
    }

    #[test]
    fn preview_links_open_files_and_hand_web_links_to_the_system() {
        let dir = Path::new("/w/docs");
        assert_eq!(
            preview_link(dir, "../CONTRIBUTING.md"),
            PreviewLink::File(dir.join("../CONTRIBUTING.md"))
        );
        assert_eq!(
            preview_link(dir, "guide%20one.md#install"),
            PreviewLink::File(dir.join("guide one.md"))
        );
        assert_eq!(
            preview_link(dir, "file:///w/a.md"),
            PreviewLink::File(PathBuf::from("/w/a.md"))
        );
        assert_eq!(
            preview_link(dir, "https://example.com"),
            PreviewLink::External("https://example.com".into())
        );
        assert_eq!(
            preview_link(dir, "mailto:a@b.c"),
            PreviewLink::External("mailto:a@b.c".into())
        );
        assert_eq!(preview_link(dir, "#install"), PreviewLink::Ignore);
        assert_eq!(
            preview_link(dir, "javascript:alert(1)"),
            PreviewLink::Ignore
        );
    }

    #[gpui_kit::test]
    fn markdown_is_restored_rendered_and_the_setting_turns_it_off(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "README.md", "# Title\n"));
        click(cx, o.window, "files-row-proj-README.md");
        act(cx, &o, |s, _, cx| s.save_layout(cx));
        let proj = o.proj();
        let reopen = |cx: &mut TestAppContext| {
            let proj = proj.clone();
            act(cx, &o, move |s, w, cx| {
                s.open_workspace(Workspace::single(proj), w, cx)
            });
        };
        reopen(cx);
        assert!(present(cx, o.window, "markdown-preview"));
        // Off: the Explorer and a restored workspace show the text.
        settings(&proj, r#""markdown_preview": false"#);
        reopen(cx);
        assert!(!present(cx, o.window, "markdown-preview"));
        click(cx, o.window, "files-row-proj-README.md");
        assert!(!present(cx, o.window, "markdown-preview"));
    }

    #[gpui_kit::test]
    fn the_cursor_line_is_saved_and_restored(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "lines.txt", "a\nb\nc\nd\n"));
        open(cx, &o, "lines.txt");
        let ed = cx.update(|cx| editors(&o, cx));
        let state = cx.update(|cx| ed.read(cx).doc(DocId(1)).unwrap().state.clone());
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| {
                s.set_cursor_position(Position::new(2, 0), window, cx)
            })
        })
        .unwrap();
        act(cx, &o, |s, _, cx| s.save_layout(cx));
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        let line = cx.update(|cx| {
            let tabs = o.shell.read(cx).file_tabs(cx);
            editors(&o, cx).read(cx).cursor_line(tabs[0].id, cx)
        });
        assert_eq!(line, 2);
    }

    /// FR-015, SC-005: opening a file in a repository runs nothing.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn opening_a_file_runs_nothing(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        let marker = tempfile::tempdir().unwrap();
        let ran = marker.path().join("ran");
        let o = open_proj(cx, |proj| {
            let git = std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(proj)
                .status();
            assert!(git.is_ok_and(|s| s.success()), "git init");
            let hook = proj.join(".git/hooks/post-checkout");
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::write(&hook, format!("#!/bin/sh\necho ran >> {}\n", ran.display())).unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
            write(proj, "main.rs", "fn main() {}\n");
        });
        open(cx, &o, "main.rs");
        type_text(cx, &o, 1, "x");
        act(cx, &o, |s, _, cx| s.save_active(cx));
        assert!(!ran.exists(), "something from the repository was run");
    }
}
