//! Peek (`specs/078-peek-call-hierarchy` US1, US2): the code of a definition
//! or of the uses of a symbol, in a panel under the line it was asked from.
//! In a file the panel stands on blank rows the editor keeps below the line.
//! The places and the way back are `coris_project::references::Peek`.

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use coris_lsp::diagnostics::shift_ranges;
use coris_lsp::{Edit, Location};
use coris_project::doc::{language_for, read_text};
use coris_project::references::{Asked, AskedKind, Peek, Row};
use coris_workspace::editor_menu::diff_entries;
use coris_workspace::nav;
use futures::FutureExt as _;
use gpui_kit::base::input::{
    Enter, Escape, IndentInline, LineDecorationCollection, OutdentInline, Spacer, SpacerProvider,
    TextDecorationCollection,
};
use gpui_kit::component::input::{Editor, EditorState, Position, RopeExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, ClickEvent, ContentMask, Context,
    ElementId, Entity, EntityInputHandler as _, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, ListOffset, ParentElement as _,
    Pixels, Point, Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, TestSupportExt as _, UniformListScrollHandle, Window, actions,
    canvas, div, point, px, uniform_list,
};

use crate::diff_view::{CodePlace, DiffData, DiffId};
use crate::editor::{CurrentRow, DocId, changed_span, match_marks, offset_of, row_of};
use crate::icons::{self, Codicon};
use crate::lsp::{Show, asked_at};
use crate::search::{highlighted, trimmed};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell, sidebar};

actions!(peek, [NextPart, PreviousPart]);

pub const CONTEXT: &str = "Peek";
/// The panel shows at least so many lines of code, however low the view is.
const LEAST_LINES: f32 = 6.;
/// Said when a line of a diff is not in the file any more.
const NOT_NOW: &str = "Only the file as it is now can be looked up";

pub(crate) fn init(cx: &mut App) {
    // Before Tab of the whole window. The code has its own, taken there.
    cx.bind_keys([
        KeyBinding::new("tab", NextPart, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousPart, Some(CONTEXT)),
    ]);
}

/// The peek of a tab: one at a time.
pub(crate) struct OpenPeek {
    peek: Peek,
    host: Host,
    shown: Shown,
    /// The files lent to the servers while it is open.
    lent: Vec<PathBuf>,
    /// The list and the frame around the code; the buttons in their order.
    focus: FocusHandle,
    buttons: [FocusHandle; 4],
    list: UniformListScrollHandle,
    _reading: Option<Task<()>>,
}

/// The row of a diff that has the panel.
pub(crate) struct PeekRow {
    /// Its line.
    pub place: CodePlace,
    /// Of the panel.
    pub height: Pixels,
    /// The list goes below the code.
    pub narrow: bool,
}

/// The line the panel hangs from.
enum Host {
    File {
        id: DocId,
        state: Entity<EditorState>,
        /// The text as last seen, and the line in it.
        text: SharedString,
        line: Range<usize>,
        room: Rc<Room>,
        /// The scroll place before the panel opened.
        before: Point<Pixels>,
    },
    Diff {
        id: DiffId,
        /// Its line, in the diff as last seen.
        place: CodePlace,
        data: Arc<DiffData>,
        before: ListOffset,
    },
}

/// The blank rows of a file's editor that the panel stands on.
#[derive(Default)]
struct Room {
    line: Cell<usize>,
    rows: Cell<usize>,
    /// Bring the line and the panel into view once they are laid out.
    reveal: Cell<bool>,
    /// The first of the rows, as last laid out.
    at: Cell<usize>,
}

impl SpacerProvider for Room {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let line = Some(self.line.get()).filter(|line| lines.contains(line));
        line.map(|line| Spacer::below(line, self.rows.get()))
            .into_iter()
            .collect()
    }
}

/// What stands where the code goes.
enum Shown {
    Reading,
    Code(Code),
    /// Why the file cannot be shown.
    Refused(String),
}

struct Code {
    path: PathBuf,
    state: Entity<EditorState>,
    /// The place in the text.
    at: Range<usize>,
    hit: TextDecorationCollection,
    row: LineDecorationCollection,
    _changed: Subscription,
}

/// Where a peek was asked from: the tab, and the panel in it when it was
/// asked there.
struct From {
    tab: CenterTab,
    at: At,
    path: PathBuf,
    offset: usize,
    version: Option<i32>,
}

#[derive(Clone, PartialEq)]
enum At {
    /// The cursor of the file in front.
    Cursor,
    /// The cursor of the panel's code.
    Panel,
    /// A place in the diff in front.
    Diff(CodePlace),
}

impl OpenPeek {
    fn tab(&self) -> CenterTab {
        match &self.host {
            Host::File { id, .. } => CenterTab::File(*id),
            Host::Diff { id, .. } => CenterTab::Diff(*id),
        }
    }

    /// References always have their list, definitions when there are several.
    fn has_list(&self) -> bool {
        self.peek.asked.kind == AskedKind::References || self.peek.list().len() > 1
    }

    fn code(&self) -> Option<&Code> {
        match &self.shown {
            Shown::Code(code) => Some(code),
            _ => None,
        }
    }

    fn path(&self) -> PathBuf {
        let place = self.peek.place();
        place.root.join(&place.rel)
    }

    /// What Tab goes through.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let code = self.code().map(|c| c.state.focus_handle(cx));
        let list = (self.has_list() || code.is_none()).then(|| self.focus.clone());
        let [back, references, open, close] = self.buttons.clone();
        let back = self.peek.can_go_back().then_some(back);
        let references = (self.peek.asked.kind == AskedKind::References).then_some(references);
        let stops = [code, list, back, references, Some(open), Some(close)];
        stops.into_iter().flatten().collect()
    }

    /// Half of a view `height` high in whole rows, but never less than
    /// [`LEAST_LINES`] of code (R1).
    fn rows(&self, height: Pixels, line: Pixels, narrow: bool) -> usize {
        let list = match narrow && self.has_list() {
            true => theme::PEEK_LIST_BELOW,
            false => 0.,
        };
        let frame = theme::PEEK_TITLE_HEIGHT + theme::SPACE_10 + list;
        let least = (size(frame) / line + LEAST_LINES).ceil();
        (height / line / 2.).floor().max(least) as usize
    }
}

impl Shell {
    fn peek_of(&self, tab: CenterTab) -> Option<&OpenPeek> {
        self.peeks.iter().find(|p| p.tab() == tab)
    }

    fn peek_of_mut(&mut self, tab: CenterTab) -> Option<&mut OpenPeek> {
        self.peeks.iter_mut().find(|p| p.tab() == tab)
    }

    /// Peek Definition and Peek References: in the panel, at the name there;
    /// else at the cursor of the file in front (US1.1, US1.6, US2.1).
    pub(crate) fn peek(&mut self, kind: AskedKind, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((from, text)) = self.peek_from(window, cx) {
            let asked = asked_at(kind, &from.path, &text, from.offset);
            self.peek_ask(asked, from, window, cx);
        } else if let CenterTab::Diff(id) = self.center {
            self.ask_in_diff(id, kind, window, cx);
        }
    }

    /// Asks `kind` at the place clicked in diff `id`, or says why not
    /// (FR-001).
    pub(crate) fn ask_in_diff(
        &mut self,
        id: DiffId,
        kind: AskedKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = match kind {
            AskedKind::Definitions => "menu::PeekDefinition",
            AskedKind::References => "menu::PeekReferences",
            _ => "menu::ShowCallHierarchy",
        };
        let place = self.diff_menu_place(id, cx);
        let Some(tab) = self.diffs.read(cx).tab(id) else {
            return;
        };
        let Some(at) = tab.place.clone() else {
            let why = match place.current {
                true => "Click a name in the code first",
                false => NOT_NOW,
            };
            return self.note_at_cursor(why, cx);
        };
        let entries = diff_entries(&place).into_iter();
        let refused = entries
            .filter(|e| e.action == action)
            .find_map(|e| e.reason);
        if let Some(why) = refused {
            return self.note_at_cursor(why, cx);
        }
        let path = tab.key.root().join(&at.path);
        let data = tab.data.clone();
        let editors = self.editors.read(cx);
        let doc = editors.find(&path).and_then(|id| editors.doc(id));
        let open = doc.map(|d| d.state.read(cx).value());
        self.peek_asking = Some(cx.spawn_in(window, async move |this, cx| {
            let (file, place) = (path.clone(), at.clone());
            let found = cx.background_executor().spawn(async move {
                let text = match open {
                    Some(text) => text,
                    None => read_text(&file).ok()?.text.into(),
                };
                let line = place.line as usize - 1;
                let line = coris_git::line_now(data.text_of(&place)?, &text, line)?;
                let offset = offset_of(&text, line as u32, 0) + place.at;
                Some((text, offset))
            });
            let found = found.await;
            this.update_in(cx, |this, window, cx| {
                let still = this.diffs.read(cx).tab(id).and_then(|t| t.place.as_ref()) == Some(&at);
                if this.center != CenterTab::Diff(id) || !still {
                    return;
                }
                let Some((text, offset)) = found else {
                    return this.note_at_cursor(NOT_NOW, cx);
                };
                // Lent before the last one goes back, which may be the same.
                this.lsp
                    .update(cx, |lsp, _| lsp.registry.lend(&path, &text));
                if let Some(last) = this.diff_asked.take() {
                    this.lsp.update(cx, |lsp, _| lsp.registry.give_back(&last));
                }
                this.diff_asked = Some(path.clone());
                let asked = asked_at(kind, &path, &text, offset);
                if kind == AskedKind::Callers {
                    return this.lsp_ask(asked, offset, Show::List, window, cx);
                }
                let from = From {
                    tab: CenterTab::Diff(id),
                    at: At::Diff(at),
                    version: this.lsp.read(cx).registry.version(&path),
                    path,
                    offset,
                };
                this.peek_ask(asked, from, window, cx);
            })
            .ok();
        }));
    }

    /// Gives back the file lent for a question in a diff, when that was about
    /// `path` and has its answer, or, not `answered`, when one about `path`
    /// takes its place.
    pub(crate) fn end_diff_question(
        &mut self,
        path: &Path,
        answered: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.diff_asked.take_if(|p| (p == path) == answered) {
            self.lsp.update(cx, |lsp, _| lsp.registry.give_back(&path));
        }
    }

    fn peek_from(&self, window: &Window, cx: &App) -> Option<(From, SharedString)> {
        let inside = self.peek_of(self.center).and_then(|p| p.code());
        let inside = inside
            .filter(|c| c.state.focus_handle(cx).contains_focused(window, cx))
            .map(|c| (c.path.clone(), c.state.clone()));
        let is_inside = inside.is_some();
        let front = || {
            let doc = self.editors.read(cx).doc(self.active_doc()?)?;
            Some((doc.path.clone(), doc.state.clone()))
        };
        let (path, state) = inside.or_else(front)?;
        let state = state.read(cx);
        let from = From {
            tab: self.center,
            at: if is_inside { At::Panel } else { At::Cursor },
            version: self.lsp.read(cx).registry.version(&path),
            path,
            offset: state.cursor(),
        };
        Some((from, state.value()))
    }

    /// Opens the panel with `places`, which no server gave, at the cursor of
    /// the file in front or the place of the diff.
    #[cfg(feature = "visual-test")]
    pub(crate) fn open_peek_at_cursor(
        &mut self,
        asked: Asked,
        places: Vec<coris_project::references::Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = match self.center {
            CenterTab::Diff(id) => self.diffs.read(cx).tab(id).and_then(|t| t.place.clone()),
            _ => None,
        };
        let from = place.map(|place| From {
            tab: self.center,
            at: At::Diff(place),
            path: asked.path.clone(),
            offset: 0,
            version: None,
        });
        let in_file = || self.peek_from(window, cx).map(|(from, _)| from);
        if let Some(from) = from.or_else(in_file) {
            self.open_peek(asked, places, &from, window, cx);
        }
    }

    fn peek_ask(&mut self, asked: Asked, from: From, window: &mut Window, cx: &mut Context<Self>) {
        self.end_diff_question(&from.path, false, cx);
        let registry = &self.lsp.read(cx).registry;
        let (path, offset) = (&from.path, from.offset);
        let request = match asked.kind {
            AskedKind::References => registry.references(path, offset).map(|r| r.boxed()),
            _ => registry.definition(path, offset).map(|r| r.boxed()),
        };
        let Some(request) = request else {
            let why = registry
                .standing(path)
                .reason(&self.lsp_folder_name(path, cx));
            let why = why.unwrap_or_else(|| "The language server does not offer this".into());
            self.end_diff_question(&from.path, true, cx);
            return self.note_at_cursor(why, cx);
        };
        self.peek_asking = Some(cx.spawn_in(window, async move |this, cx| {
            let found = request.await.unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                // The user went on, or the text did (`019` FR-016).
                let awaited = this.peek_is_awaited(&from, cx);
                this.end_diff_question(&from.path, true, cx);
                if !awaited {
                    return;
                }
                if found.is_empty() {
                    return this.lsp_show_locations(asked, found, Show::List, window, cx);
                }
                let places = this.lsp_places(found, cx);
                this.open_peek(asked, places, &from, window, cx);
            })
            .ok();
        }));
    }

    fn peek_is_awaited(&self, from: &From, cx: &App) -> bool {
        let registry = &self.lsp.read(cx).registry;
        if self.center != from.tab || registry.version(&from.path) != from.version {
            return false;
        }
        let state = match &from.at {
            At::Diff(place) => {
                let CenterTab::Diff(id) = from.tab else {
                    return false;
                };
                let tab = self.diffs.read(cx).tab(id);
                return tab.and_then(|t| t.place.as_ref()) == Some(place);
            }
            At::Panel => {
                let code = self.peek_of(from.tab).and_then(|p| p.code());
                code.filter(|c| c.path == from.path).map(|c| &c.state)
            }
            At::Cursor => {
                let doc = self
                    .active_doc()
                    .and_then(|id| self.editors.read(cx).doc(id));
                doc.map(|d| &d.state)
            }
        };
        state.is_some_and(|state| state.read(cx).cursor() == from.offset)
    }

    fn open_peek(
        &mut self,
        asked: Asked,
        places: Vec<coris_project::references::Place>,
        from: &From,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from.at == At::Panel {
            if let Some(open) = self.peek_of_mut(from.tab) {
                open.peek.go_into(asked, places);
                window.focus(&open.focus, cx);
            }
            return self.peek_show(from.tab, window, cx);
        }
        // Another one in this tab gives its place to the new one, with the
        // scroll as it was before the first.
        let first = (self.close_peek(from.tab, true, window, cx)).map(|open| match open.host {
            Host::File { before, .. } => (before, ListOffset::default()),
            Host::Diff { before, .. } => (Point::default(), before),
        });
        let Some(peek) = Peek::new(asked, places) else {
            return;
        };
        let host = match (from.tab, &from.at) {
            (CenterTab::File(id), _) => {
                self.peek_host_file(id, from.offset, first.map(|f| f.0), cx)
            }
            (CenterTab::Diff(id), At::Diff(place)) => {
                self.diffs.read(cx).tab(id).map(|tab| Host::Diff {
                    id,
                    place: place.clone(),
                    data: tab.data.clone(),
                    before: first.map_or_else(|| tab.list().logical_scroll_top(), |f| f.1),
                })
            }
            _ => None,
        };
        let Some(host) = host else { return };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.peeks.push(OpenPeek {
            peek,
            host,
            shown: Shown::Reading,
            lent: Vec::new(),
            focus,
            buttons: std::array::from_fn(|_| cx.focus_handle()),
            list: UniformListScrollHandle::new(),
            _reading: None,
        });
        if let CenterTab::Diff(id) = from.tab {
            self.peek_reveal_in_diff(id, cx);
        }
        self.peek_show(from.tab, window, cx);
    }

    /// The blank rows under the line of `offset` in file `id`.
    fn peek_host_file(
        &self,
        id: DocId,
        offset: usize,
        before: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> Option<Host> {
        let state = self.editors.read(cx).doc(id)?.state.clone();
        Some(state.update(cx, |s, cx| {
            let row = s.text().offset_to_position(offset).line as usize;
            let line = s.text().line_start_offset(row)..s.text().line_end_offset(row);
            let room = Rc::new(Room::default());
            room.line.set(row);
            room.reveal.set(true);
            s.set_spacer_provider(Some(room.clone()), cx);
            Host::File {
                id,
                state: state.clone(),
                text: s.value(),
                line,
                room,
                before: before.unwrap_or_else(|| s.scroll_offset()),
            }
        }))
    }

    /// Scrolls diff `id` so that its panel is in view, or at least its line.
    fn peek_reveal_in_diff(&self, id: DiffId, cx: &App) {
        let diffs = self.diffs.read(cx);
        let Some((tab, panel)) = diffs.tab(id).zip(self.peek_under_line(id, cx)) else {
            return;
        };
        let Some(row) = tab.data.row_of(&panel.place, diffs.mode_of(tab)) else {
            return;
        };
        let list = tab.list();
        let view = list.viewport_bounds();
        // The rows are as high as before until the next frame.
        match list.bounds_for_item(row) {
            Some(at) if at.top() >= view.top() => {
                let over = at.bottom() + panel.height - view.bottom();
                list.scroll_by(over.min(at.top() - view.top()).max(px(0.)));
            }
            _ => list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            }),
        }
    }

    /// Shows the place the peek of `tab` is at. A file not shown before is
    /// read off the UI thread, unless it is open.
    fn peek_show(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(open) = self.peek_of(tab) else {
            return;
        };
        let path = open.path();
        if open.code().is_some_and(|c| c.path == path) {
            return self.peek_go(tab, window, cx);
        }
        let editors = self.editors.read(cx);
        let doc = editors.find(&path).and_then(|id| editors.doc(id));
        if let Some(text) = doc.map(|d| d.state.read(cx).value()) {
            return self.peek_put(tab, path, Ok(text), window, cx);
        }
        let reading = cx.spawn_in(window, async move |this, cx| {
            let file = path.clone();
            let read = cx.background_executor().spawn(async move {
                let read = read_text(&file).map(|loaded| SharedString::from(loaded.text));
                read.map_err(|e| e.to_string())
            });
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                this.peek_put(tab, path, read, window, cx)
            })
            .ok();
        });
        if let Some(open) = self.peek_of_mut(tab) {
            open._reading = Some(reading);
        }
    }

    /// `path` was read: it is lent to its servers, and its code shows.
    fn peek_put(
        &mut self,
        tab: CenterTab,
        path: PathBuf,
        read: Result<SharedString, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.peek_of(tab).filter(|p| p.path() == path) else {
            return;
        };
        let (from, read_only) = (open.peek.asked.path.clone(), open.peek.place().read_only);
        let shown = match read {
            Err(reason) => Shown::Refused(reason),
            Ok(text) => {
                if read_only {
                    self.lsp_adopt(&from, &path, cx);
                }
                self.lsp
                    .update(cx, |lsp, _| lsp.registry.lend(&path, &text));
                Shown::Code(self.peek_code(path.clone(), text, window, cx))
            }
        };
        let Some(open) = self.peek_of_mut(tab) else {
            return;
        };
        let has_code = matches!(shown, Shown::Code(_));
        open.shown = shown;
        let before = std::mem::take(&mut open.lent);
        open.lent.extend(has_code.then_some(path));
        self.lsp.update(cx, |lsp, _| {
            for path in before {
                lsp.registry.give_back(&path);
            }
        });
        self.sync_doc_watches(cx);
        self.peek_go(tab, window, cx);
        cx.notify();
    }

    fn peek_code(
        &self,
        path: PathBuf,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Code {
        let language = language_for(&path);
        let wrap = self.editors.read(cx).word_wrap();
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .soft_wrap(wrap)
                .searchable(false)
                .default_value(text)
        });
        let (hit, row) = state.update(cx, |state, cx| {
            state.lsp_mut().semantic_tokens_provider =
                Some(crate::syntax_tokens::provider(language));
            let row = Rc::new(CurrentRow(usize::MAX, theme::SELECTED));
            (
                state.create_decorations_collection(Vec::new(), cx),
                state.create_line_decorations_collection(row, cx),
            )
        });
        Code {
            path,
            _changed: cx.observe_in(&state, window, |_, state, window, cx| {
                // Laid out: the margin `put_in_the_middle` asked for is used.
                if state.read(cx).line_height().is_some() {
                    state.update(cx, |state, cx| {
                        state.set_cursor_surrounding_lines(None, window, cx)
                    });
                }
                cx.notify()
            }),
            state,
            at: 0..0,
            hit,
            row,
        }
    }

    /// Marks the place the peek is at in its code, with the cursor on it, and
    /// brings it into view there and in the list.
    fn peek_go(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.peek_of_mut(tab) else {
            return;
        };
        let list = open.peek.list();
        if let Some(at) = (list.rows().iter()).position(|r| Some(*r) == list.selected()) {
            open.list.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        // The keys stay where they are; without a list they are the code's.
        let to_code = open.focus.is_focused(window) && !open.has_list();
        let place = open.peek.place();
        let (line, column, length) = (place.line, place.column, place.hit.len());
        let Shown::Code(code) = &mut open.shown else {
            return;
        };
        let text = code.state.read(cx).value();
        let start = offset_of(&text, line, column);
        let line_end = text[start..].find('\n').map_or(text.len(), |at| start + at);
        let end = (start + length).min(line_end);
        code.at = start..end;
        while !text.is_char_boundary(code.at.end) {
            code.at.end -= 1;
        }
        code.mark(&text, cx);
        let focused = window.focused(cx).filter(|_| !to_code);
        crate::editor::put_in_the_middle(&code.state, &text, start, window, cx);
        if let Some(focused) = focused {
            window.focus(&focused, cx);
        }
    }

    /// Goes to the place below or above in the list.
    fn peek_step(
        &mut self,
        tab: CenterTab,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.peek_of_mut(tab) {
            open.peek.step(down);
            self.peek_show(tab, window, cx);
        }
    }

    fn peek_back(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.peek_of_mut(tab) else {
            return;
        };
        if open.peek.back() {
            window.focus(&open.focus, cx);
            self.peek_show(tab, window, cx);
        }
    }

    /// Opens the file shown at the place, or at the cursor in the code, and
    /// closes the panel (US1.4).
    fn peek_open_file(
        &mut self,
        tab: CenterTab,
        at_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.peek_of(tab) else {
            return;
        };
        let place = open.peek.place();
        let cursor = open.code().filter(|_| at_cursor);
        // A double click has selected the word.
        let at = cursor.map_or(Position::new(place.line, place.column), |c| {
            let code = c.state.read(cx);
            code.text().offset_to_position(code.selected_range().start)
        });
        let (from, to) = (
            open.peek.asked.path.clone(),
            Location {
                path: open.path(),
                range: 0..0,
                line: at.line + 1,
                column: at.character + 1,
                text: String::new(),
                read_only: place.read_only,
            },
        );
        self.close_peek(tab, true, window, cx);
        if let CenterTab::Diff(id) = tab {
            // Go Back returns to it.
            self.nav.visit(nav::Place::Diff(id.0));
        }
        self.open_location(&from, &to, window, cx);
    }

    /// Open in References (US2.2).
    fn peek_to_references(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.close_peek(tab, true, window, cx) {
            let (asked, places) = open.peek.into_list();
            self.lsp_show_list(&asked.clone(), Show::List, window, cx, |r, cx| {
                r.show(asked, places, cx)
            });
        }
    }

    /// Closes the panel of `tab`. The `user` gets back the scroll place from
    /// before it opened; a panel that closes by itself leaves the lines in
    /// view where they are.
    pub(crate) fn close_peek(
        &mut self,
        tab: CenterTab,
        user: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<OpenPeek> {
        let at = self.peeks.iter().position(|p| p.tab() == tab)?;
        let open = self.peeks.remove(at);
        self.lsp.update(cx, |lsp, _| {
            for path in &open.lent {
                lsp.registry.give_back(path);
            }
        });
        self.sync_doc_watches(cx);
        let had_focus = open
            .stops(cx)
            .iter()
            .any(|stop| stop.contains_focused(window, cx));
        match &open.host {
            Host::File {
                state,
                text,
                room,
                before,
                ..
            } => state.update(cx, |state, cx| {
                state.set_spacer_provider(None, cx);
                if user {
                    state.set_scroll_offset(*before, cx);
                } else if let Some(line) = state.line_height() {
                    let line = f64::from(line.as_f32());
                    let above = state.scroll_y_f64() + room.at.get() as f64 * line < 0.;
                    if above {
                        // Gone above the view: the panel, and its line.
                        let lines = |text: &str| text.matches('\n').count();
                        let cut = lines(text).saturating_sub(lines(&state.value()));
                        let rows = (room.rows.get() + cut) as f64 * line;
                        let y = (state.scroll_y_f64() + rows).min(0.);
                        state.set_scroll_y_f64(y, cx);
                    }
                }
                if had_focus {
                    state.focus(window, cx);
                }
            }),
            Host::Diff { id, before, .. } => {
                if let Some(tab) = self.diffs.read(cx).tab(*id) {
                    if user {
                        tab.list().scroll_to(*before);
                    }
                    if had_focus {
                        window.focus(&tab.focus.clone(), cx);
                    }
                }
            }
        }
        cx.notify();
        Some(open)
    }

    /// The diffs may have been read again: panels follow their line, out of
    /// a gap that took it (R2).
    pub(crate) fn peeks_follow_diffs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut gone = Vec::new();
        for open in &mut self.peeks {
            let Host::Diff {
                id, place, data, ..
            } = &mut open.host
            else {
                continue;
            };
            let here = |place: &CodePlace, cx: &App| {
                let diffs = self.diffs.read(cx);
                let tab = diffs.tab(*id)?;
                let row = tab.data.row_of(place, diffs.mode_of(tab));
                Some((tab.data.clone(), row.is_some()))
            };
            let Some((now, _)) = here(place, cx) else {
                gone.push(CenterTab::Diff(*id));
                continue;
            };
            let Some(moved) = data.follow(place, &now) else {
                gone.push(CenterTab::Diff(*id));
                continue;
            };
            let is_shown = here(&moved, cx).is_some_and(|(_, shown)| shown);
            // Folded by the user, or its change was kept or rejected.
            let is_done = moved.turn.is_some() || data.text_of(place) == now.text_of(&moved);
            if !is_shown && !is_done {
                (self.diffs).update(cx, |diffs, cx| diffs.uncover(*id, &moved, cx));
            }
            match here(&moved, cx) {
                Some((now, true)) => (*place, *data) = (moved, now),
                _ => gone.push(CenterTab::Diff(*id)),
            }
        }
        for tab in gone {
            self.close_peek(tab, false, window, cx);
        }
    }

    /// The panel of diff `id`, laid out for the size the view had last.
    pub(crate) fn peek_under_line(&self, id: DiffId, cx: &App) -> Option<PeekRow> {
        let open = self.peek_of(CenterTab::Diff(id))?;
        let Host::Diff { place, .. } = &open.host else {
            return None;
        };
        let view = self.diffs.read(cx).tab(id)?.list().viewport_bounds().size;
        let line = size(theme::LINE_HEIGHT_CODE);
        let narrow = view.width < size(theme::PEEK_LIST_BESIDE);
        let rows = open.rows(view.height, line, narrow);
        Some(PeekRow {
            place: place.clone(),
            height: line * rows as f32,
            narrow,
        })
    }

    pub(crate) fn peek_focus(&self, id: DiffId) -> Option<FocusHandle> {
        let open = self.peek_of(CenterTab::Diff(id))?;
        Some(open.focus.clone())
    }

    /// The panel in diff `id`, in the row of its line.
    pub(crate) fn peek_in_diff(
        &self,
        id: DiffId,
        row: &PeekRow,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.peek_of(CenterTab::Diff(id))?;
        let panel = div()
            .h(row.height)
            .w_full()
            .font_family(cx.global::<Fonts>().ui.clone())
            // The diff takes the focus of a press in it.
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(self.peek_panel(open, row.narrow, cx));
        Some(panel.into_any_element())
    }

    /// The text of the open files may have changed: panels follow their
    /// line, and show the text as it is now (R1, R11).
    pub(crate) fn peeks_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut gone = Vec::new();
        for n in 0..self.peeks.len() {
            let tab = self.peeks[n].tab();
            let open_still = match tab {
                CenterTab::File(id) => self.editors.read(cx).doc(id).is_some(),
                _ => true,
            };
            if !open_still || !self.peeks[n].host.follow(cx) {
                gone.push(tab);
                continue;
            }
            let editors = self.editors.read(cx);
            let Some(path) = self.peeks[n].code().map(|c| c.path.clone()) else {
                continue;
            };
            let doc = editors.find(&path).and_then(|id| editors.doc(id));
            if let Some(text) = doc.map(|d| d.state.read(cx).value())
                && let Shown::Code(code) = &mut self.peeks[n].shown
            {
                code.follow(&text, window, cx);
            }
        }
        for tab in gone {
            self.close_peek(tab, false, window, cx);
        }
    }

    /// Files in `dir` changed on disk: those shown and not open are read
    /// again.
    pub(crate) fn peeks_dir_changed(
        &mut self,
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for tab in self.peeks.iter().map(OpenPeek::tab).collect::<Vec<_>>() {
            let Some(path) = self.peek_of(tab).map(OpenPeek::path) else {
                continue;
            };
            if path.parent() != Some(dir) || self.editors.read(cx).find(&path).is_some() {
                continue;
            }
            let reading = cx.spawn_in(window, async move |this, cx| {
                let file = path.clone();
                let read = cx
                    .background_executor()
                    .spawn(async move { read_text(&file) });
                let read = read.await;
                this.update_in(cx, |this, window, cx| {
                    let Some(open) = this.peek_of_mut(tab).filter(|p| p.path() == path) else {
                        return;
                    };
                    match (&mut open.shown, read) {
                        (Shown::Code(code), Ok(loaded)) => {
                            code.follow(&loaded.text, window, cx);
                            this.lsp
                                .update(cx, |lsp, _| lsp.registry.sync(&path, &loaded.text));
                        }
                        (Shown::Code(_), Err(e)) => open.shown = Shown::Refused(e.to_string()),
                        (_, read) => {
                            let read = read.map(|l| l.text.into()).map_err(|e| e.to_string());
                            this.peek_put(tab, path, read, window, cx);
                        }
                    }
                    cx.notify();
                })
                .ok();
            });
            if let Some(open) = self.peek_of_mut(tab) {
                open._reading = Some(reading);
            }
        }
    }

    /// The folders of the files shown, to watch.
    pub(crate) fn peek_dirs(&self) -> impl Iterator<Item = PathBuf> {
        let files = self.peeks.iter().filter(|p| p.code().is_some());
        files.filter_map(|p| p.path().parent().map(Path::to_path_buf))
    }

    /// Escape in the file or diff `tab`: closes its panel, if it has one.
    pub(crate) fn peek_escape(
        &mut self,
        tab: CenterTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_peek(tab, true, window, cx).is_none() {
            cx.propagate();
        }
    }

    fn peek_turn_focus(
        &mut self,
        tab: CenterTab,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(stops) = self.peek_of(tab).map(|p| p.stops(cx)) else {
            return;
        };
        let at = stops.iter().position(|s| s.is_focused(window)).unwrap_or(0);
        let step = if forward { 1 } else { stops.len() - 1 };
        stops[(at + step) % stops.len()].focus(window, cx);
        cx.notify();
    }

    /// The panel of an open file, over the blank rows below its line. It is
    /// not in the element around the text, whose handlers take keys and the
    /// wheel for the file.
    pub(crate) fn peek_over_file(&self, id: DocId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = CenterTab::File(id);
        let open = self.peek_of(tab)?;
        let Host::File { state, room, .. } = &open.host else {
            return None;
        };
        let (state, room) = (state.clone(), room.clone());
        let frame = state.read(cx).input_bounds();
        let line = state.read(cx).line_height()?;
        let narrow = frame.size.width < size(theme::PEEK_LIST_BESIDE);
        let rows = open.rows(frame.size.height, line, narrow);
        if room.rows.replace(rows) != rows {
            state.update(cx, |state, cx| state.refresh_spacers(cx));
        }
        let mut panel = self.peek_panel(open, narrow, cx);
        let shell = cx.entity().downgrade();
        let layer = canvas(
            move |_, window, cx| {
                let s = state.read(cx);
                let now = s.input_bounds();
                let Some(line_rows) =
                    (s.display_map()).buffer_line_to_display_row_range(room.line.get())
                else {
                    // Folded away.
                    window.defer(cx, move |window, cx| {
                        shell
                            .update(cx, |shell, cx| shell.close_peek(tab, false, window, cx))
                            .ok();
                    });
                    return None;
                };
                room.at.set(line_rows.end);
                // Any laid-out line anchors the rows to the window.
                let anchor = s.visible_row_range().and_then(|mut rows| {
                    rows.find_map(|row| {
                        let at = s.display_map().buffer_line_to_display_row_range(row)?;
                        Some((at.start, s.row_bounds(row)?.top()))
                    })
                });
                let scroll = px(s.scroll_y_f64() as f32);
                let (row, at) = anchor.unwrap_or((0, now.top() + scroll));
                let top = at + line * (line_rows.end as f32 - row as f32);
                if now.size != frame.size {
                    // Sized for another view: draw again.
                    cx.defer(move |cx| {
                        shell.update(cx, |_, cx| cx.notify()).ok();
                    });
                } else if room.reveal.replace(false) {
                    let first = -(line * line_rows.start as f32);
                    let last = now.size.height - line * (line_rows.end + rows) as f32;
                    // `first` shows the line at the top, `last` the panel's
                    // end at the bottom. Scrolling down goes no further than
                    // `first`; a line above the view comes down to the top.
                    let to = scroll.min(last).max(first);
                    if to != scroll {
                        let state = state.clone();
                        cx.defer(move |cx| {
                            state.update(cx, |state, cx| {
                                state.set_scroll_y_f64(f64::from(to.as_f32()), cx)
                            })
                        });
                    }
                }
                let space = gpui_kit::size(
                    AvailableSpace::Definite(now.size.width),
                    AvailableSpace::Definite(line * rows as f32),
                );
                window.with_content_mask(Some(ContentMask { bounds: now }), |window| {
                    panel.prepaint_as_root(point(now.left(), top), space, window, cx);
                });
                Some((panel, now))
            },
            |_, drawn: Option<(AnyElement, Bounds<Pixels>)>, window, cx| {
                if let Some((mut panel, bounds)) = drawn {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        panel.paint(window, cx)
                    });
                }
            },
        );
        Some(layer.absolute().size_0().into_any_element())
    }

    /// The panel itself (`screens/PeekCalls.dc.html`, cards 1, 2 and 5).
    fn peek_panel(&self, open: &OpenPeek, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab = open.tab();
        let asked = &open.peek.asked;
        let place = open.peek.place();
        let file = place.rel.file_name().unwrap_or_default();
        let file = file.to_string_lossy().into_owned();
        let references = asked.kind == AskedKind::References;
        let label = match references {
            true => format!("References to {}", asked.name),
            false => format!(
                "Definition of {}, {file}, line {}",
                asked.name,
                place.line + 1
            ),
        };
        let (title, detail) = match references {
            true => {
                let list = open.peek.list();
                let files = list.files().len();
                let plural = if files == 1 { "" } else { "s" };
                let count = format!("{} in {files} file{plural}", list.len());
                (label.clone(), count)
            }
            false => {
                let dir = match place.read_only {
                    true => crate::settings_view::short_path(&place.root),
                    false => crate::git_panel::path_id(place.rel.parent().unwrap_or(Path::new(""))),
                };
                let what = format!("definition of {}", asked.name);
                let parts = [dir, what].into_iter().filter(|p| !p.is_empty());
                (file, parts.collect::<Vec<_>>().join(" \u{b7} "))
            }
        };
        let [back, to_references, open_file, close] = open.buttons.clone();
        let button = |id: &'static str, label: &'static str, icon, focus: &FocusHandle| {
            sidebar::action(id, label, icon)
                .track_focus(focus)
                .focus_visible(|s| s.bg(color(theme::BORDER_STRONG)))
        };
        let header = div()
            .h(size(theme::PEEK_TITLE_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .pl(size(theme::SPACE_12))
            .pr(size(theme::SPACE_6))
            .bg(color(theme::PANEL))
            .when(open.peek.can_go_back(), |bar| {
                bar.child(
                    button("peek-back", "Back", Codicon::ArrowLeft, &back)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.peek_back(tab, window, cx)
                        }))
                        .test_support(),
                )
            })
            .child(
                div()
                    .id("peek-title")
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(detail.clone()),
                    )
                    .aria_label(format!("{title}, {detail}"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.peek_open_file(tab, false, window, cx)
                    }))
                    .test_support(),
            )
            .when(place.read_only, |bar| {
                bar.child(
                    chip()
                        .id("peek-read-only")
                        .child("read only")
                        .test_support(),
                )
            })
            .when(references, |bar| {
                let (id, icon) = ("peek-to-references", Codicon::References);
                bar.child(
                    button(id, "Open in References", icon, &to_references)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.peek_to_references(tab, window, cx)
                        }))
                        .test_support(),
                )
            })
            .child(
                button(
                    "peek-open",
                    "Open File (Enter)",
                    Codicon::GoToFile,
                    &open_file,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.peek_open_file(tab, false, window, cx)
                }))
                .test_support(),
            )
            .child(
                button("peek-close", "Close (Esc)", Codicon::Close, &close)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_peek(tab, true, window, cx);
                    }))
                    .test_support(),
            );
        let list = open.has_list().then(|| self.peek_list(open, narrow, cx));
        div()
            .id("peek")
            .key_context(CONTEXT)
            .track_focus(&open.focus)
            .role(Role::Region)
            .aria_label(label)
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .border_y_1()
            .border_color(color(theme::PRIMARY))
            .bg(color(theme::BACKGROUND))
            .text_size(theme::text(theme::TEXT_BASE))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.peek_key(tab, event, window, cx)
            }))
            .on_action(cx.listener(move |this, _: &NextPart, window, cx| {
                this.peek_turn_focus(tab, true, window, cx)
            }))
            .on_action(cx.listener(move |this, _: &PreviousPart, window, cx| {
                this.peek_turn_focus(tab, false, window, cx)
            }))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(narrow, |body| body.flex_col())
                    .child(self.peek_code_view(open, cx))
                    .children(list),
            )
            .test_support()
            .into_any_element()
    }

    fn peek_code_view(&self, open: &OpenPeek, cx: &mut Context<Self>) -> AnyElement {
        let tab = open.tab();
        let area = div()
            .id("peek-code")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .py(size(theme::SPACE_4))
            .font_family(Fonts::mono(cx));
        let area = match &open.shown {
            Shown::Reading => area,
            Shown::Refused(reason) => area
                .px(size(theme::SPACE_12))
                .text_color(color(theme::MUTED))
                .aria_label(reason.clone())
                .child(reason.clone()),
            Shown::Code(code) => {
                let turn = |forward: bool| {
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.peek_turn_focus(tab, forward, window, cx);
                        cx.stop_propagation();
                    }
                };
                let (next, last) = (turn(true), turn(false));
                area.capture_action(cx.listener(move |this, _: &Escape, window, cx| {
                    this.close_peek(tab, true, window, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(move |this, _: &Enter, window, cx| {
                    this.peek_open_file(tab, true, window, cx);
                    cx.stop_propagation();
                }))
                .capture_action(
                    cx.listener(move |this, _: &IndentInline, window, cx| next(this, window, cx)),
                )
                .capture_action(
                    cx.listener(move |this, _: &OutdentInline, window, cx| last(this, window, cx)),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if event.click_count() == 2 {
                        this.peek_open_file(tab, true, window, cx);
                    }
                }))
                .child(
                    Editor::new(&code.state)
                        .bordered(false)
                        // Nothing in it could change this text.
                        .context_menu(|menu, _, _| menu)
                        .readonly(true)
                        .rounded_none()
                        .h(gpui_kit::relative(1.))
                        .text_size(px(self.editors.read(cx).font_size())),
                )
            }
        };
        area.test_support().into_any_element()
    }

    /// The places by file, beside the code or, in a `narrow` view, below it.
    fn peek_list(&self, open: &OpenPeek, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab = open.tab();
        let count = open.peek.list().rows().len();
        div()
            .id("peek-list")
            .role(Role::Tree)
            .aria_label("Places")
            .flex_shrink_0()
            .flex()
            .flex_col()
            .py(size(theme::SPACE_4))
            .bg(color(theme::PANEL))
            .border_color(color(theme::BORDER))
            .map(|list| match narrow {
                true => list.h(size(theme::PEEK_LIST_BELOW)).border_t_1(),
                false => list.w(size(theme::PEEK_LIST_WIDTH)).h_full().border_l_1(),
            })
            .child(
                uniform_list(
                    "peek-rows",
                    count,
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let Some(open) = this.peek_of(tab) else {
                            return Vec::new();
                        };
                        let rows = open.peek.list().rows();
                        range
                            .filter_map(|n| Some((n, *rows.get(n)?)))
                            .map(|(n, row)| this.peek_row(open, n, row, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&open.list)
                .flex_1()
                .min_h_0(),
            )
            .test_support()
            .into_any_element()
    }

    fn peek_row(&self, open: &OpenPeek, n: usize, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let tab = open.tab();
        let list = open.peek.list();
        let line = sidebar::tree_row(0)
            .id(ElementId::Name(format!("peek-row-{n}").into()))
            .role(Role::TreeItem);
        match row {
            Row::File(f) => {
                let file = &list.files()[f];
                let name = file.place().rel.file_name().unwrap_or_default();
                let name = name.to_string_lossy().into_owned();
                let count = file.references.len();
                line.aria_label(format!("{name}, {count}"))
                    .pl(size(theme::SPACE_8))
                    .child(icons::material(icons::file_icon(&name)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(name),
                    )
                    .child(sidebar::badge(count.to_string()))
            }
            Row::Reference(f, r) => {
                let place = &list.files()[f].references[r].place;
                let (text, hit) = trimmed(&place.text, std::slice::from_ref(&place.hit));
                let selected = list.selected() == Some(row);
                line.aria_label(text.clone())
                    .aria_selected(selected)
                    .pl(size(theme::PEEK_LINE_INSET))
                    .cursor_pointer()
                    .text_color(color(theme::FOREGROUND))
                    .map(|line| match selected {
                        true => line.bg(color(theme::SELECTED)),
                        false => line.hover(|s| s.bg(color(theme::ELEVATED))),
                    })
                    .child(div().min_w_0().truncate().child(highlighted(&text, &hit)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        let Some(open) = this.peek_of_mut(tab) else {
                            return;
                        };
                        open.peek.open(f, r);
                        window.focus(&open.focus, cx);
                        this.peek_show(tab, window, cx);
                        if event.click_count() == 2 {
                            this.peek_open_file(tab, false, window, cx);
                        }
                    }))
            }
        }
        .test_support()
        .into_any_element()
    }

    /// The keys of the list and the buttons; those of the code are actions.
    fn peek_key(
        &mut self,
        tab: CenterTab,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.peek_of(tab) else {
            return;
        };
        let modifiers = event.keystroke.modifiers;
        let on_list = open.focus.is_focused(window);
        match event.keystroke.key.as_str() {
            _ if modifiers.modified() => return,
            "escape" => {
                self.close_peek(tab, true, window, cx);
            }
            "enter" if on_list => self.peek_open_file(tab, false, window, cx),
            "down" if on_list => self.peek_step(tab, true, window, cx),
            "up" if on_list => self.peek_step(tab, false, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Host {
    /// Whether the line is still there after the text changed.
    fn follow(&mut self, cx: &mut App) -> bool {
        match self {
            Self::File {
                state,
                text,
                line,
                room,
                ..
            } => {
                let now = state.read(cx).value();
                if now == *text {
                    return true;
                }
                let Some(moved) = shifted(line.clone(), text, &now) else {
                    return false;
                };
                (*line, *text) = (moved, now);
                room.line.set(row_of(text, line.start));
                state.update(cx, |state, cx| state.refresh_spacers(cx));
                true
            }
            // Followed with the diffs.
            Self::Diff { .. } => true,
        }
    }
}

impl Code {
    fn mark(&self, text: &str, cx: &mut App) {
        self.hit.set(match_marks([self.at.clone()]), cx);
        let row = CurrentRow(row_of(text, self.at.start), theme::SELECTED);
        self.row.set_provider(Rc::new(row), cx);
    }

    /// Takes the file's new text, with the scroll place and the cursor kept.
    fn follow(&mut self, text: &str, window: &mut Window, cx: &mut App) {
        let old = self.state.read(cx).value();
        if &*old == text {
            return;
        }
        let (start, old_end, new_end) = changed_span(&old, text);
        let utf16 = |at: usize| old[..at].encode_utf16().count();
        let range = utf16(start)..utf16(old_end);
        self.state.update(cx, |state, cx| {
            let scroll = state.scroll_offset();
            let cursor = shifted(state.cursor()..state.cursor(), &old, text);
            // The element makes it read only again.
            state.set_readonly(false, cx);
            state.replace_text_in_range(Some(range), &text[start..new_end], window, cx);
            state.set_readonly(true, cx);
            let cursor = cursor.map_or(start, |c| c.start);
            state.set_selected_range(cursor..cursor, cx);
            state.set_scroll_offset(scroll, cx);
        });
        self.at = shifted(self.at.clone(), &old, text).unwrap_or(start..start);
        self.mark(text, cx);
    }
}

/// `range` of `old` in `new`; `None` when its text is gone.
fn shifted(range: Range<usize>, old: &str, new: &str) -> Option<Range<usize>> {
    let (start, old_end, new_end) = changed_span(old, new);
    let edit = Edit {
        range: start..old_end,
        text: new[start..new_end].to_owned(),
    };
    let mut ranges = [Some(range)];
    shift_ranges(&mut ranges, std::slice::from_ref(&edit));
    let [range] = ranges;
    range
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::base::input::FoldRange;
    use gpui_kit::component::input::Undo;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{
        Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::agent_sessions::window_tests as agent;
    use crate::diff_view::{DiffKey, DiffMode, DiffTab};
    use crate::edit_commands::tests::{commit, press, run, shown, type_in};
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{
        act, fake_only, here, keys, open, open_at, open_lsp, place, received, relaunch, wait,
    };

    const DEFINITION: &str = "textDocument/definition";

    /// 200 lines; `refund()` is called on the 100th, 150th and last.
    fn caller() -> String {
        let line = |n: usize| match n {
            100 | 150 | 200 => "    refund();\n".to_owned(),
            n => format!("line {n} of the file\n"),
        };
        (1..=200).map(line).collect()
    }

    /// 60 lines, with `refund` declared on the 41st and `cents` on the 6th.
    fn declared() -> String {
        let line = |n: usize| match n {
            6 => "fn cents() {}\n".to_owned(),
            41 => "fn refund() { cents() }\n".to_owned(),
            n => format!("// {n}\n"),
        };
        (1..=60).map(line).collect()
    }

    /// a.txt calls `refund` of b.txt; the cursor is on the call in line
    /// `line`, counted from 1. `answers` are what the server says in turn.
    fn open_peeks(
        cx: &mut TestAppContext,
        line: u32,
        answers: impl FnOnce(&Opened) -> Vec<Value>,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        write(&o.proj(), "a.txt", &caller());
        write(&o.proj(), "b.txt", &declared());
        let mut script = Script::default();
        script.calls.insert(DEFINITION.into(), answers(&o));
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(line - 1, 6));
        (o, script)
    }

    /// The definition of `refund`, answered `times` times.
    fn refund(o: &Opened, times: usize) -> Vec<Value> {
        vec![json!([place(&o.proj().join("b.txt"), 40, 3, 9)]); times]
    }

    fn state(cx: &mut TestAppContext, o: &Opened) -> Entity<EditorState> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.editors.read(cx).doc(shell.active_doc().unwrap());
            doc.unwrap().state.clone()
        })
    }

    /// The code in the panel of the tab in front.
    fn code(cx: &mut TestAppContext, o: &Opened) -> Entity<EditorState> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let open = shell.peek_of(shell.center).expect("a panel");
            open.code().expect("its code").state.clone()
        })
    }

    fn scroll(cx: &mut TestAppContext, o: &Opened) -> Point<Pixels> {
        let state = state(cx, o);
        cx.update(|cx| state.read(cx).scroll_offset())
    }

    fn bounds(cx: &mut TestAppContext, o: &Opened, id: &'static str) -> Bounds<Pixels> {
        with(cx, o.window, |w, _| w.find(id).bounds())
    }

    /// Presses the key and waits for the code.
    fn peek(cx: &mut TestAppContext, o: &Opened) {
        keys(cx, o, "alt-f12");
        wait_code(cx, o);
    }

    fn wait_code(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the code", |cx| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                let open = shell.peek_of(shell.center);
                open.is_some_and(|p| !matches!(p.shown, Shown::Reading))
            })
        });
        with(cx, o.window, |_, _| {});
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// The places visited.
    fn nav(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| format!("{:?}", o.shell.read(cx).nav))
    }

    fn open_now(cx: &mut TestAppContext, o: &Opened) -> bool {
        present(cx, o.window, "peek")
    }

    /// US1.1, US1.3, FR-002, SC-002, SC-005.
    #[gpui_kit::test]
    fn the_panel_opens_below_the_line_and_leaves_no_trace(cx: &mut TestAppContext) {
        for (line, wrap) in [(100, false), (200, false), (150, true)] {
            let (o, _) = open_peeks(cx, line, |o| refund(o, 1));
            if wrap {
                act(cx, &o, |s, w, cx| s.toggle_word_wrap(w, cx));
            }
            keys(cx, &o, "left");
            let before = (scroll(cx, &o), shown(cx, &o), here(cx, &o));
            let visited = nav(cx, &o);
            peek(cx, &o);
            assert_eq!(
                label(cx, o.window, "peek"),
                "Definition of refund, b.txt, line 41"
            );
            assert_eq!(
                label(cx, o.window, "peek-title"),
                "b.txt, definition of refund"
            );
            // The line, and all of the panel under it, in view.
            let host = state(cx, &o);
            let row = cx.update(|cx| host.read(cx).row_bounds(line as usize - 1).unwrap());
            let view = cx.update(|cx| host.read(cx).input_bounds());
            let panel = bounds(cx, &o, "peek");
            assert_eq!(panel.top(), row.bottom());
            assert!(row.top() >= view.top() && panel.bottom() <= view.bottom() + px(1.));
            assert!(panel.size.height <= view.size.height / 2.);
            if line < 200 {
                let next = cx.update(|cx| host.read(cx).row_bounds(line as usize));
                assert_eq!(next.unwrap().top(), panel.bottom());
            }
            // The place, in view, with the keys in the code.
            let code_state = code(cx, &o);
            with(cx, o.window, |w, cx| {
                assert!(code_state.focus_handle(cx).is_focused(w));
                let code = code_state.read(cx);
                assert_eq!(code.cursor_position(), Position::new(40, 3));
                let at = code.row_bounds(40).expect("the place is in view");
                assert!(at.top() >= panel.top() && at.bottom() <= panel.bottom());
            });
            assert_eq!(shown(cx, &o), before.1);

            // The view scrolls away; Escape brings it back.
            act(cx, &o, |_, _, cx| {
                host.update(cx, |s, cx| s.set_scroll_y_f64(0., cx))
            });
            keys(cx, &o, "escape");
            assert!(!open_now(cx, &o));
            let after = (scroll(cx, &o), shown(cx, &o), here(cx, &o));
            assert_eq!(after, before, "line {line}, wrap {wrap}");
            assert_eq!(nav(cx, &o), visited);
            with(cx, o.window, |w, cx| {
                assert!(host.focus_handle(cx).is_focused(w))
            });
            // Undo has nothing to undo.
            act(cx, &o, |_, w, cx| w.dispatch_action(Box::new(Undo), cx));
            assert_eq!(shown(cx, &o), before.1);
        }
    }

    /// FR-003, R1: the panel's keys, wheel and typing are its own, and it
    /// stays while its line is scrolled away.
    #[gpui_kit::test]
    fn the_panel_takes_the_wheel_and_the_keys_but_no_text(cx: &mut TestAppContext) {
        let (o, _) = open_peeks(cx, 100, |o| refund(o, 1));
        peek(cx, &o);
        let before = (scroll(cx, &o), shown(cx, &o));
        let code_state = code(cx, &o);
        let inside = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let code = code_state.read(cx);
                (code.scroll_offset(), code.cursor_position(), code.value())
            })
        };
        let first = inside(cx);
        type_in(cx, &o, "(");
        type_in(cx, &o, "x");
        keys(cx, &o, "backspace");
        assert_eq!(inside(cx), first);
        let at = bounds(cx, &o, "peek-code").center();
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(at, None, Modifiers::default());
        mouse.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(200.))),
            ..Default::default()
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        assert!(inside(cx).0.y > first.0.y, "its code scrolls");
        assert_eq!((scroll(cx, &o), shown(cx, &o)), before);

        // The line goes out at the top; half of the panel still shows.
        let host = state(cx, &o);
        let panel = bounds(cx, &o, "peek");
        let view = cx.update(|cx| host.read(cx).input_bounds());
        let down = panel.top() - view.top() + panel.size.height / 2.;
        act(cx, &o, |_, _, cx| {
            let y = host.read(cx).scroll_y_f64() - f64::from(down.as_f32());
            host.update(cx, |s, cx| s.set_scroll_y_f64(y, cx))
        });
        let moved = bounds(cx, &o, "peek");
        assert!((moved.top() - (panel.top() - down)).abs() < px(1.));
        // Out of view altogether, its keys still work.
        act(cx, &o, |_, _, cx| {
            host.update(cx, |s, cx| s.set_scroll_y_f64(0., cx))
        });
        keys(cx, &o, "down");
        assert_eq!(inside(cx).1.line, 41);
        assert_eq!(shown(cx, &o), before.1);
    }

    /// US1.4: Enter, a double click and the title, and Go Back.
    #[gpui_kit::test]
    fn the_file_opens_from_the_panel_and_go_back_returns(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| refund(o, 4));
        let ways: [&dyn Fn(&mut TestAppContext); 4] = [
            &|cx| keys(cx, &o, "enter"),
            &|cx| click(cx, o.window, "peek-title"),
            &|cx| click(cx, o.window, "peek-open"),
            &|cx| {
                let code = code(cx, &o);
                let at = cx.update(|cx| {
                    let code = code.read(cx);
                    let start = code.text().line_start_offset(40) + 3;
                    let at = code.range_to_bounds(&(start..start)).unwrap();
                    point(at.left(), at.center().y)
                });
                let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
                for count in [1, 2] {
                    mouse.simulate_event(gpui_kit::MouseDownEvent {
                        position: at,
                        button: MouseButton::Left,
                        click_count: count,
                        ..Default::default()
                    });
                    mouse.simulate_event(gpui_kit::MouseUpEvent {
                        position: at,
                        button: MouseButton::Left,
                        click_count: count,
                        ..Default::default()
                    });
                }
                cx.run_until_parked();
            },
        ];
        for (n, way) in ways.into_iter().enumerate() {
            peek(cx, &o);
            way(cx);
            assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(40, 3)), "{n}");
            assert!(!open_now(cx, &o));
            run(cx, &o, crate::palette::GoBack);
            // Places keep their line, not the column.
            assert_eq!(here(cx, &o), ("a.txt".into(), Position::new(99, 0)), "{n}");
            assert!(!open_now(cx, &o));
            open_at(cx, &o, &script, "a.txt", Position::new(99, 6));
        }
    }

    /// US1.5, US1.6: several definitions, one deeper, and Back.
    #[gpui_kit::test]
    fn several_definitions_and_one_inside_the_panel(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| {
            let b = o.proj().join("b.txt");
            let two = json!([place(&b, 5, 3, 8), place(&b, 40, 3, 9)]);
            vec![two, json!([place(&b, 5, 3, 8)]), json!([])]
        });
        peek(cx, &o);
        let title = |cx: &mut TestAppContext| label(cx, o.window, "peek");
        assert_eq!(title(cx), "Definition of refund, b.txt, line 6");
        assert_eq!(label(cx, o.window, "peek-row-0"), "b.txt, 2");
        let list = bounds(cx, &o, "peek-list");
        assert_eq!(list.left(), bounds(cx, &o, "peek-code").right());
        let first = code(cx, &o);
        keys(cx, &o, "down");
        assert_eq!(title(cx), "Definition of refund, b.txt, line 41");
        assert_eq!(code(cx, &o), first, "the same editor");
        keys(cx, &o, "down");
        assert_eq!(title(cx), "Definition of refund, b.txt, line 41");
        keys(cx, &o, "up");
        assert_eq!(title(cx), "Definition of refund, b.txt, line 6");
        click(cx, o.window, "peek-row-2");
        with(cx, o.window, |_, _| {});
        assert_eq!(title(cx), "Definition of refund, b.txt, line 41");

        // Shift Tab from the list is to the code; there, on `cents`.
        keys(cx, &o, "shift-tab");
        for _ in 0..13 {
            keys(cx, &o, "right");
        }
        keys(cx, &o, "alt-f12");
        wait(cx, "the one inside", |cx| {
            title(cx) == "Definition of cents, b.txt, line 6"
        });
        let asked = script.recorder.with(DEFINITION);
        assert_eq!(
            asked[1]["params"]["position"],
            json!({ "line": 40, "character": 16 })
        );
        assert!(!present(cx, o.window, "peek-list"));
        // Nothing found inside leaves the panel.
        keys(cx, &o, "alt-f12");
        wait(cx, "the message", |cx| {
            with(cx, o.window, |w, cx| {
                crate::toast::texts(w, cx).contains(&"No definition found for cents".to_owned())
            })
        });
        click(cx, o.window, "peek-back");
        with(cx, o.window, |_, _| {});
        assert_eq!(title(cx), "Definition of refund, b.txt, line 41");
        assert!(!present(cx, o.window, "peek-back"));
        keys(cx, &o, "up");
        assert_eq!(title(cx), "Definition of refund, b.txt, line 6");
        keys(cx, &o, "escape");
        assert!(!open_now(cx, &o));
        assert_eq!(here(cx, &o), ("a.txt".into(), Position::new(99, 6)));
    }

    /// FR-004: Tab goes around the panel, and its buttons take Enter.
    #[gpui_kit::test]
    fn tab_goes_around_the_panel(cx: &mut TestAppContext) {
        let (o, _) = open_peeks(cx, 100, |o| {
            let b = o.proj().join("b.txt");
            vec![json!([place(&b, 5, 3, 8), place(&b, 40, 3, 9)])]
        });
        peek(cx, &o);
        let at = |cx: &mut TestAppContext| {
            act(cx, &o, |s, w, cx| {
                let open = &s.peeks[0];
                let stops = open.stops(cx);
                (stops.iter().position(|f| f.is_focused(w)), stops.len())
            })
        };
        assert_eq!(at(cx), (Some(1), 4), "the list first");
        for next in [2, 3, 0, 1] {
            keys(cx, &o, "tab");
            assert_eq!(at(cx).0, Some(next));
        }
        keys(cx, &o, "shift-tab");
        keys(cx, &o, "shift-tab");
        assert_eq!(at(cx).0, Some(3));
        press(cx, &o, "enter");
        assert!(!open_now(cx, &o), "Close was focused");
    }

    /// The edge cases of an edit: above the line, on it, in the file shown.
    #[gpui_kit::test]
    fn the_panel_follows_edits(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| refund(o, 3));
        // b.txt is open with an edit that is not saved (FR-003).
        open(cx, &o, "b.txt");
        received(cx, &script, "textDocument/didOpen", 2);
        let edit = |cx: &mut TestAppContext, name: &str, range: Range<usize>, text: &str| {
            let path = o.proj().join(name);
            act(cx, &o, |s, w, cx| {
                let editors = s.editors.read(cx);
                let doc = editors.doc(editors.find(&path).unwrap()).unwrap();
                let state = doc.state.clone();
                state.update(cx, |s, cx| {
                    s.replace_text_in_range(Some(range), text, w, cx)
                });
            });
        };
        edit(cx, "b.txt", 0..0, "// new\n");
        open(cx, &o, "a.txt");
        let lent = script.recorder.with("textDocument/didOpen").len();
        peek(cx, &o);
        let shown_text = |cx: &mut TestAppContext| {
            let code = code(cx, &o);
            cx.update(|cx| code.read(cx).value().to_string())
        };
        assert!(shown_text(cx).starts_with("// new\n// 1\n"));
        edit(cx, "b.txt", 0..0, "// newer\n");
        assert!(shown_text(cx).starts_with("// newer\n// new\n"));
        assert_eq!(script.recorder.with("textDocument/didOpen").len(), lent);

        // Two lines more above: the panel goes down with its line.
        let host = state(cx, &o);
        let scroll_to = |cx: &mut TestAppContext, line: usize| {
            act(cx, &o, |_, _, cx| {
                host.update(cx, |s, cx| {
                    let height = f64::from(s.line_height().unwrap().as_f32());
                    let start = s.text().line_start_offset(line);
                    let row = s.display_map().offset_to_display_row(start, false);
                    s.set_scroll_y_f64(-(row as f64) * height, cx)
                })
            })
        };
        edit(cx, "a.txt", 0..0, "one\ntwo\n");
        scroll_to(cx, 95);
        let row = cx.update(|cx| host.read(cx).row_bounds(101).unwrap());
        assert_eq!(bounds(cx, &o, "peek").top(), row.bottom());

        // Scrolled below it, its line goes: the lines in view stay.
        scroll_to(cx, 150);
        let last = cx.update(|cx| host.read(cx).row_bounds(155).unwrap().top());
        let range = cx.update(|cx| {
            let text = host.read(cx).text();
            text.line_start_offset(101)..text.line_start_offset(102)
        });
        edit(cx, "a.txt", range, "");
        assert!(!open_now(cx, &o));
        let now = cx.update(|cx| host.read(cx).row_bounds(154).unwrap().top());
        assert_eq!(now, last);
        with(cx, o.window, |w, cx| {
            assert!(host.focus_handle(cx).is_focused(w))
        });
    }

    /// Folding the line away closes the panel; the view stays.
    #[gpui_kit::test]
    fn folding_the_line_away_closes_the_panel(cx: &mut TestAppContext) {
        let (o, _) = open_peeks(cx, 100, |o| refund(o, 1));
        let host = state(cx, &o);
        act(cx, &o, |_, _, cx| {
            host.update(cx, |s, cx| {
                s.apply_highlighter_fold_candidates(
                    vec![FoldRange::new(9, 19), FoldRange::new(90, 110)],
                    cx,
                );
                assert!(s.set_folded(9, true, cx));
            })
        });
        peek(cx, &o);
        let row = cx.update(|cx| host.read(cx).row_bounds(99).unwrap());
        assert_eq!(bounds(cx, &o, "peek").top(), row.bottom(), "a fold above");
        act(cx, &o, |_, _, cx| {
            host.update(cx, |s, cx| assert!(s.set_folded(90, true, cx)))
        });
        cx.run_until_parked();
        assert!(!open_now(cx, &o));
        assert_eq!(here(cx, &o).0, "a.txt");
    }

    /// One outside the folders, one refused, and a file changed on disk.
    #[gpui_kit::test]
    fn what_is_outside_refused_or_changed_on_disk(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| {
            let out = o.proj().parent().unwrap().join("lib");
            write(&out, "std.txt", "fn refund() {}\n");
            std::fs::write(out.join("bin.txt"), [0u8, 1, 2]).unwrap();
            let outside = json!([place(&out.join("std.txt"), 0, 3, 9)]);
            let refused = json!([place(&out.join("bin.txt"), 0, 0, 1)]);
            vec![outside, refused, refund(o, 1).remove(0)]
        });
        peek(cx, &o);
        assert!(present(cx, o.window, "peek-read-only"));
        received(cx, &script, "textDocument/didOpen", 2);
        keys(cx, &o, "escape");
        received(cx, &script, "textDocument/didClose", 1);

        peek(cx, &o);
        let refused = label(cx, o.window, "peek-code");
        assert!(refused.contains("bin.txt"), "{refused}");
        keys(cx, &o, "escape");
        assert!(!open_now(cx, &o));

        peek(cx, &o);
        assert!(!present(cx, o.window, "peek-read-only"));
        write(&o.proj(), "b.txt", &format!("// top\n{}", declared()));
        let code_state = code(cx, &o);
        let dir = o.proj();
        crate::tests::deliver(
            cx,
            o.window,
            &o.shell,
            coris_project::FsEvent::DirChanged(dir),
        );
        wait(cx, "the new text", |cx| {
            cx.update(|cx| code_state.read(cx).value().starts_with("// top\n"))
        });
        let at = cx.update(|cx| {
            let code = o.shell.read(cx).peeks[0].code().unwrap();
            row_of(&code.state.read(cx).value(), code.at.start)
        });
        assert_eq!(at, 41, "the mark goes with its line");
    }

    /// Another tab keeps its own; a second one here replaces the first.
    #[gpui_kit::test]
    fn each_tab_has_its_own(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| {
            [
                refund(o, 1),
                vec![json!([place(&o.proj().join("b.txt"), 5, 3, 8)])],
                refund(o, 1),
            ]
            .concat()
        });
        let before = scroll(cx, &o);
        peek(cx, &o);
        open_at(cx, &o, &script, "b.txt", Position::new(40, 17));
        assert!(!open_now(cx, &o));
        peek(cx, &o);
        assert_eq!(
            label(cx, o.window, "peek"),
            "Definition of cents, b.txt, line 6"
        );
        open(cx, &o, "a.txt");
        assert_eq!(
            label(cx, o.window, "peek"),
            "Definition of refund, b.txt, line 41"
        );
        // From the text of the file: Escape closes it too.
        let host = state(cx, &o);
        with(cx, o.window, |w, cx| {
            host.update(cx, |s, cx| s.focus(w, cx))
        });
        let first = code(cx, &o);
        keys(cx, &o, "alt-f12");
        // The first panel stays until the answer is here.
        wait(cx, "the second panel", |cx| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                let code = shell.peek_of(shell.center).and_then(|p| p.code());
                code.is_some_and(|c| c.state != first)
            })
        });
        wait_code(cx, &o);
        assert_eq!(script.recorder.with(DEFINITION).len(), 3);
        assert_eq!(cx.update(|cx| o.shell.read(cx).peeks.len()), 2);
        with(cx, o.window, |w, cx| {
            host.update(cx, |s, cx| s.focus(w, cx))
        });
        keys(cx, &o, "escape");
        assert!(!open_now(cx, &o));
        assert_eq!(scroll(cx, &o), before);
        // Closing the tab drops the other.
        let path = o.proj().join("b.txt");
        act(cx, &o, |s, _, cx| {
            let id = s.editors.read(cx).find(&path).unwrap();
            s.close_doc(id, cx);
        });
        assert_eq!(cx.update(|cx| o.shell.read(cx).peeks.len()), 0);
    }

    /// US1.7, FR-009: what opens no panel, and says why.
    #[gpui_kit::test]
    fn without_an_answer_no_panel_opens(cx: &mut TestAppContext) {
        let (o, script) = open_peeks(cx, 100, |o| [vec![json!([])], refund(o, 1)].concat());
        keys(cx, &o, "alt-f12");
        wait(cx, "the message", |cx| {
            with(cx, o.window, |w, cx| {
                crate::toast::texts(w, cx).contains(&"No definition found for refund".to_owned())
            })
        });
        assert!(!open_now(cx, &o));
        // The cursor went on before the answer came.
        with(cx, o.window, |w, cx| w.press("alt-f12", cx));
        with(cx, o.window, |w, cx| w.press("down", cx));
        received(cx, &script, DEFINITION, 2);
        wait(cx, "the late answer", |cx| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                (shell.peek_asking.as_ref()).is_some_and(|asking| asking.is_ready())
            })
        });
        assert!(!open_now(cx, &o));

        let note = |cx: &mut TestAppContext, o: &Opened| {
            keys(cx, o, "alt-f12");
            wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
            label(cx, o.window, "code-note")
        };
        let off = Script::default();
        let o = crate::lsp::tests::open_off(cx, json!({}), &off);
        open(cx, &o, "a.txt");
        assert_eq!(note(cx, &o), "Language servers are off for proj");
        assert!(off.recorder.messages().is_empty(), "none starts");
        let hidden = Script {
            capabilities: Some(json!({ "textDocumentSync": 2 })),
            ..Script::default()
        };
        let o = open_lsp(cx, fake_only(), true, &hidden);
        open_at(cx, &o, &hidden, "a.txt", Position::new(0, 1));
        assert_eq!(note(cx, &o), "The language server does not offer this");
    }

    /// The list goes below the code in a narrow view, which keeps 6 lines.
    #[gpui_kit::test]
    fn a_small_view_keeps_six_lines_and_has_the_list_below(cx: &mut TestAppContext) {
        let (o, _) = open_peeks(cx, 100, |o| {
            let b = o.proj().join("b.txt");
            vec![json!([place(&b, 5, 3, 8), place(&b, 40, 3, 9)])]
        });
        let size = gpui_kit::size(px(620.), px(420.));
        cx.simulate_window_resize(o.window.into(), size);
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        peek(cx, &o);
        let host = state(cx, &o);
        let view = cx.update(|cx| host.read(cx).input_bounds());
        assert!(view.size.width < px(480.), "{view:?}");
        let (code, list) = (bounds(cx, &o, "peek-code"), bounds(cx, &o, "peek-list"));
        assert_eq!(code.bottom(), list.top());
        let line = cx.update(|cx| host.read(cx).line_height().unwrap());
        assert!(code.size.height >= line * 6., "{code:?}");
    }

    /// a.txt with `before()` committed where `refund()` is called now, on the
    /// 100th line, and one more line changed, the 20th.
    fn changed_repo(proj: &Path) {
        write(proj, "b.txt", &declared());
        let old = caller().replacen("    refund();", "    before();", 1);
        write(proj, "a.txt", &old.replace("line 20 of", "line twenty of"));
        commit(proj);
        write(proj, "a.txt", &caller());
    }

    /// The diff of a.txt in front, in Unified or in Split. A server runs:
    /// b.txt is open.
    fn open_diffs(
        cx: &mut TestAppContext,
        split: bool,
        answers: impl FnOnce(&Opened) -> Script,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        changed_repo(&o.proj());
        let script = answers(&o);
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "b.txt", Position::new(0, 0));
        let width = if split { 2400. } else { 1200. };
        cx.simulate_window_resize(o.window.into(), gpui_kit::size(px(width), px(900.)));
        click(cx, o.window, "right-tab-Changes");
        act(cx, &o, |s, w, cx| s.sync_git(w, cx));
        show_change(cx, &o, "changes");
        (o, script)
    }

    fn show_change(cx: &mut TestAppContext, o: &Opened, group: &str) {
        let row = format!("file-proj-{group}-a.txt");
        wait(cx, "the change", |cx| present(cx, o.window, &row));
        click(cx, o.window, &row);
        wait(cx, "the diff", |cx| {
            !front(cx, o, |tab, _| tab.data.diffs.is_empty())
        });
        with(cx, o.window, |_, _| {});
    }

    fn refunds(o: &Opened) -> Script {
        let mut script = Script::default();
        script.calls.insert(DEFINITION.into(), refund(o, 6));
        script
    }

    /// Reads the diff in front, with the mode it is drawn in.
    fn front<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        read: impl FnOnce(&DiffTab, DiffMode) -> R,
    ) -> R {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let CenterTab::Diff(id) = shell.center else {
                panic!("a diff in front")
            };
            let diffs = shell.diffs.read(cx);
            let tab = diffs.tab(id).unwrap();
            read(tab, diffs.mode_of(tab))
        })
    }

    /// The element of the code of `line`, from 1, brought into view.
    fn code_id(cx: &mut TestAppContext, o: &Opened, old_side: bool, line: u32) -> String {
        let id = front(cx, o, |tab, mode| {
            let data = &tab.data;
            let place = CodePlace {
                turn: tab.review.iter().map(|item| item.at.turn).min(),
                path: "a.txt".into(),
                old_side,
                line,
                at: 0,
                under: Point::default(),
            };
            let at = data.row_of(&place, mode).expect("the line is drawn");
            let (list, view) = (tab.list(), tab.list().viewport_bounds());
            let shown = list.bounds_for_item(at);
            if shown.is_none_or(|b| b.top() < view.top() || b.bottom() > view.bottom()) {
                list.scroll_to(ListOffset {
                    item_ix: at.saturating_sub(8),
                    offset_in_item: px(0.),
                });
            }
            let right = mode == DiffMode::Split && !old_side;
            let count = if right { data.rows(mode).len() } else { 0 };
            format!("diff-code-{}", count + at)
        });
        act(cx, o, |_, _, cx| cx.notify());
        with(cx, o.window, |_, _| {});
        id
    }

    /// Where the character at byte `at` of a line of code is.
    fn char_at(cx: &mut TestAppContext, o: &Opened, id: &str, text: &str) -> Point<Pixels> {
        let (id, text) = (id.to_owned(), SharedString::from(text.to_owned()));
        with(cx, o.window, move |w, cx| {
            let run = gpui_kit::TextRun {
                len: text.len(),
                font: gpui_kit::font(Fonts::mono(cx)),
                ..Default::default()
            };
            let font = size(theme::TEXT_BASE);
            let before = w.text_system().shape_line(text, font, &[run], None);
            let line = w.find(id).bounds();
            line.origin + point(before.width() + px(2.), size(theme::LINE_HEIGHT_CODE) / 2.)
        })
    }

    fn press_at(cx: &mut TestAppContext, o: &Opened, at: Point<Pixels>, button: MouseButton) {
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(at, None, Modifiers::default());
        mouse.simulate_mouse_down(at, button, Modifiers::default());
        mouse.simulate_mouse_up(at, button, Modifiers::default());
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// Clicks `refund`, after four spaces, in `line` of the new side.
    fn click_name(cx: &mut TestAppContext, o: &Opened, line: u32) {
        let id = code_id(cx, o, false, line);
        let at = char_at(cx, o, &id, "      ");
        press_at(cx, o, at, MouseButton::Left);
    }

    fn toggle_gap(cx: &mut TestAppContext, o: &Opened, gap: usize) {
        let id = front(cx, o, |tab, _| tab.id);
        let diffs = cx.update(|cx| o.shell.read(cx).diffs.clone());
        cx.update(|cx| diffs.update(cx, |diffs, cx| diffs.toggle_gap(id, 0, gap, cx)));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn list_top(cx: &mut TestAppContext, o: &Opened) -> (usize, Pixels) {
        let top = front(cx, o, |tab, _| tab.list().logical_scroll_top());
        (top.item_ix, top.offset_in_item)
    }

    fn note_of(cx: &mut TestAppContext, o: &Opened) -> String {
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        label(cx, o.window, "code-note")
    }

    /// US1.2, SC-002: under the line, across both sides, and gone without a
    /// trace.
    #[gpui_kit::test]
    fn a_diff_has_the_panel_under_the_line(cx: &mut TestAppContext) {
        for split in [false, true] {
            let (o, script) = open_diffs(cx, split, refunds);
            let mode = front(cx, &o, |_, mode| mode);
            assert_eq!(mode == DiffMode::Split, split);
            // The lines between the two changes, so that the view scrolls.
            toggle_gap(cx, &o, 1);
            click_name(cx, &o, 100);
            let before = list_top(cx, &o);
            let place = front(cx, &o, |tab, _| tab.place.clone());
            let visited = nav(cx, &o);
            peek(cx, &o);
            let asked = script.recorder.with(DEFINITION);
            let want = json!({ "line": 99, "character": 6 });
            assert_eq!(asked[0]["params"]["position"], want);
            let lent = script.recorder.with("textDocument/didOpen");
            let text = &lent[1]["params"]["textDocument"]["text"];
            assert_eq!(*text, json!(caller()));
            assert_eq!(
                label(cx, o.window, "peek"),
                "Definition of refund, b.txt, line 41"
            );
            let id = code_id(cx, &o, false, 100);
            let panel = bounds(cx, &o, "peek");
            let view = front(cx, &o, |tab, _| tab.list().viewport_bounds());
            let line = with(cx, o.window, |w, _| w.find(id).bounds());
            assert!((panel.top() - line.bottom()).abs() <= px(1.), "{split}");
            assert!(
                panel.bottom() <= view.bottom() + px(1.),
                "{panel:?} {view:?}"
            );
            assert_eq!((panel.left(), panel.right()), (view.left(), view.right()));
            // The wheel over it and its keys are its own.
            let held = list_top(cx, &o);
            keys(cx, &o, "down");
            let at = bounds(cx, &o, "peek-code").center();
            let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
            mouse.simulate_mouse_move(at, None, Modifiers::default());
            mouse.simulate_event(ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(200.))),
                ..Default::default()
            });
            press_at(cx, &o, at, MouseButton::Left);
            assert_eq!(list_top(cx, &o), held);
            let code = code(cx, &o);
            with(cx, o.window, |w, cx| {
                assert!(code.focus_handle(cx).is_focused(w))
            });
            // Scrolled away, its keys still work.
            front(cx, &o, |tab, _| tab.list().scroll_to(ListOffset::default()));
            act(cx, &o, |_, _, cx| cx.notify());
            let away = bounds(cx, &o, "peek");
            assert!(away.intersect(&view).is_empty(), "{away:?} {view:?}");
            keys(cx, &o, "escape");
            assert_eq!(cx.update(|cx| o.shell.read(cx).peeks.len()), 0);
            assert_eq!(list_top(cx, &o), before);
            assert_eq!(front(cx, &o, |tab, _| tab.place.clone()), place);
            assert_eq!(nav(cx, &o), visited);
            assert!(act(cx, &o, |s, w, cx| {
                let CenterTab::Diff(id) = s.center else {
                    return false;
                };
                s.diffs.read(cx).tab(id).unwrap().focus.is_focused(w)
            }));
            received(cx, &script, "textDocument/didClose", 1);

            // Enter opens the file, and Go Back returns to the diff.
            peek(cx, &o);
            keys(cx, &o, "enter");
            assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(40, 3)));
            run(cx, &o, crate::palette::GoBack);
            front(cx, &o, |tab, _| assert!(tab.place.is_some()));
            assert!(!open_now(cx, &o));
        }
    }

    /// Writes a.txt, as another program does.
    fn change(cx: &mut TestAppContext, o: &Opened, text: &str) {
        write(&o.proj(), "a.txt", text);
        let changed = coris_project::FsEvent::DirChanged(o.proj());
        crate::tests::deliver(cx, o.window, &o.shell, changed);
        let text = text.to_owned();
        wait(cx, "the diff read again", |cx| {
            front(cx, o, |tab, _| {
                tab.data.diffs[0].new_text.as_deref() == Some(&text)
            })
        });
        with(cx, o.window, |_, _| {});
        with(cx, o.window, |_, _| {});
    }

    /// Whether the panel is right under `line` of the new side.
    fn is_under(cx: &mut TestAppContext, o: &Opened, line: u32) -> bool {
        let id = code_id(cx, o, false, line);
        let line = with(cx, o.window, |w, _| w.find(id).bounds());
        (bounds(cx, o, "peek").top() - line.bottom()).abs() <= px(1.)
    }

    /// R2: the file changes on disk under an open panel.
    #[gpui_kit::test]
    fn the_panel_in_a_diff_follows_its_line(cx: &mut TestAppContext) {
        for split in [false, true] {
            let (o, _) = open_diffs(cx, split, refunds);
            click_name(cx, &o, 100);
            peek(cx, &o);
            change(cx, &o, &format!("one\ntwo\n{}", caller()));
            assert!(is_under(cx, &o, 102), "{split}");
            // The change is taken back: the line is gone.
            let old = caller().replacen("    refund();", "    before();", 1);
            change(cx, &o, &old);
            assert!(!open_now(cx, &o));

            // A line that a gap takes is brought out of it.
            change(cx, &o, &caller());
            click_name(cx, &o, 99);
            peek(cx, &o);
            change(cx, &o, &old);
            assert!(is_under(cx, &o, 99), "{split}");
            // Folded by the user, it closes.
            toggle_gap(cx, &o, 1);
            assert_eq!(cx.update(|cx| o.shell.read(cx).peeks.len()), 0);
        }
    }

    /// FR-010: what an open tab holds is asked about, saved or not.
    #[gpui_kit::test]
    fn unsaved_edits_move_the_line_asked_about(cx: &mut TestAppContext) {
        let (o, script) = open_diffs(cx, false, refunds);
        let diff = cx.update(|cx| o.shell.read(cx).center);
        open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 2);
        let edit = |cx: &mut TestAppContext, range: Range<usize>, text: &str| {
            let state = state(cx, &o);
            act(cx, &o, |_, w, cx| {
                state.update(cx, |s, cx| {
                    s.replace_text_in_range(Some(range), text, w, cx)
                })
            });
        };
        let to_diff = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| s.select_center(diff, cx));
            with(cx, o.window, |_, _| {});
        };
        edit(cx, 0..0, "one\ntwo\n");
        to_diff(cx);
        click_name(cx, &o, 100);
        peek(cx, &o);
        let asked = script.recorder.with(DEFINITION);
        assert_eq!(
            asked[0]["params"]["position"],
            json!({ "line": 101, "character": 6 })
        );
        keys(cx, &o, "escape");

        open(cx, &o, "a.txt");
        let at = caller().find("refund").unwrap() + "one\ntwo\n".len();
        edit(cx, at..at, "un");
        to_diff(cx);
        click_name(cx, &o, 100);
        keys(cx, &o, "alt-f12");
        assert_eq!(note_of(cx, &o), NOT_NOW);
        assert_eq!(script.recorder.with(DEFINITION).len(), 1);
    }

    /// The items of the menu, with why each is off.
    fn menu_items(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, _| {
            let items = w.find_all_by_role(Role::MenuItem);
            items
                .iter()
                .map(|i| i.label().unwrap_or_default().to_string())
                .collect()
        })
    }

    /// Right-clicks the name in `line`, and leaves the menu open.
    fn menu_at(cx: &mut TestAppContext, o: &Opened, old_side: bool, line: u32) -> Vec<String> {
        let id = code_id(cx, o, old_side, line);
        let at = char_at(cx, o, &id, "      ");
        press_at(cx, o, at, MouseButton::Right);
        menu_items(cx, o)
    }

    const ITEMS: [&str; 3] = ["Peek Definition", "Peek References", "Show Call Hierarchy"];

    fn off(why: &str) -> Vec<String> {
        ITEMS
            .map(|item| format!("{item}, not available: {why}"))
            .to_vec()
    }

    /// FR-001, FR-013: the menu and the keys give the same reasons.
    #[gpui_kit::test]
    fn a_diff_says_why_it_cannot_look_up(cx: &mut TestAppContext) {
        let calls = |o: &Opened| {
            let mut script = refunds(o);
            let mut capabilities = Script::default_capabilities();
            capabilities["callHierarchyProvider"] = json!(true);
            script.capabilities = Some(capabilities);
            script
        };
        for split in [false, true] {
            let (o, script) = open_diffs(cx, split, calls);
            // Without a place.
            assert!(crate::edit_commands::tests::can(
                cx,
                &o,
                &crate::menus::PeekReferences
            ));
            click(cx, o.window, "diff-header");
            for key in ["alt-f12", "shift-alt-h"] {
                keys(cx, &o, key);
                assert_eq!(note_of(cx, &o), "Click a name in the code first");
            }
            assert_eq!(menu_at(cx, &o, false, 100), ITEMS);
            keys(cx, &o, "escape");
            assert_eq!(menu_at(cx, &o, true, 100), off(NOT_NOW));
            keys(cx, &o, "escape");
            for key in ["alt-f12", "shift-alt-h"] {
                keys(cx, &o, key);
                assert_eq!(note_of(cx, &o), NOT_NOW);
            }
            assert!(script.recorder.with(DEFINITION).is_empty());

            // Staged, it is the file as it is until that changes again.
            crate::edit_commands::tests::git(&o.proj(), &["add", "a.txt"]);
            act(cx, &o, |s, w, cx| s.sync_git(w, cx));
            show_change(cx, &o, "staged");
            assert_eq!(menu_at(cx, &o, false, 100), ITEMS);
            keys(cx, &o, "escape");
            write(&o.proj(), "a.txt", &format!("one\n{}", caller()));
            act(cx, &o, |s, w, cx| s.sync_git(w, cx));
            wait(cx, "the second change", |cx| {
                present(cx, o.window, "file-proj-changes-a.txt")
            });
            assert_eq!(menu_at(cx, &o, false, 100), off(NOT_NOW));
            keys(cx, &o, "escape");
        }

        // A server without callers, one that starts, and none.
        let (o, _) = open_diffs(cx, false, refunds);
        let some = menu_at(cx, &o, false, 100);
        assert_eq!(some[..2], ITEMS[..2]);
        let no_calls = "Show Call Hierarchy, not available: fake cannot list callers";
        assert_eq!(some[2], no_calls);
        keys(cx, &o, "escape");
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note_of(cx, &o), "fake cannot list callers");

        let silent = Script {
            hang: vec!["initialize".into()],
            ..Script::default()
        };
        relaunch(cx, &o, &silent);
        let starts = "fake is not ready";
        assert_eq!(menu_at(cx, &o, false, 100), off(starts));
        keys(cx, &o, "escape");
        keys(cx, &o, "alt-f12");
        assert_eq!(note_of(cx, &o), starts);

        let o = crate::lsp::tests::open_off(cx, json!({}), &Script::default());
        changed_repo(&o.proj());
        click(cx, o.window, "right-tab-Changes");
        act(cx, &o, |s, w, cx| s.sync_git(w, cx));
        show_change(cx, &o, "changes");
        let disabled = "Language servers are off for proj";
        assert_eq!(menu_at(cx, &o, false, 100), off(disabled));
        keys(cx, &o, "escape");
        keys(cx, &o, "alt-f12");
        assert_eq!(note_of(cx, &o), disabled);
    }

    /// FR-001: a commit, a comparison and the Timeline show older texts.
    #[gpui_kit::test]
    fn older_versions_are_not_looked_up(cx: &mut TestAppContext) {
        let (o, script) = open_diffs(cx, false, refunds);
        let key = DiffKey::Texts {
            root: o.proj().canonicalize().unwrap(),
            path: "a.txt".into(),
            title: "older".into(),
            old: Some(caller().replacen("    refund();", "    before();", 1)),
            new: Some(caller()),
        };
        act(cx, &o, |s, _, cx| {
            let id = s.diffs.update(cx, |d, cx| d.open_texts(key, cx));
            s.select_center(CenterTab::Diff(id), cx);
        });
        wait(cx, "the diff", |cx| {
            !front(cx, &o, |tab, _| tab.data.diffs.is_empty())
        });
        with(cx, o.window, |_, _| {});
        run(cx, &o, crate::menus::PeekDefinition);
        assert_eq!(note_of(cx, &o), NOT_NOW, "before any click");
        click_name(cx, &o, 100);
        for action in [
            Box::new(crate::menus::PeekDefinition) as Box<dyn gpui_kit::Action>,
            Box::new(crate::menus::PeekReferences),
            Box::new(crate::menus::ShowCallHierarchy),
        ] {
            with(cx, o.window, |w, cx| w.dispatch_action(action, cx));
            cx.run_until_parked();
            assert_eq!(note_of(cx, &o), NOT_NOW);
        }
        assert!(script.recorder.with(DEFINITION).is_empty());
        assert!(!open_now(cx, &o));
    }

    /// The Review of a session that changed a.txt in two turns: `refund()` on
    /// the 100th line and the 20th line in the first, a line at the top in
    /// the second.
    fn open_review(cx: &mut TestAppContext) -> (Opened, Script) {
        use coris_agent::testing::{Script as Agent, Step};
        let mut settings = fake_only();
        let agents = format!("{{ {} }}", agent::FAKE);
        let agents: Value = serde_json::from_str(&agents).unwrap();
        settings["agents"] = agents["agents"].clone();
        let o = open_lsp(cx, settings, true, &Script::default());
        write(&o.proj(), "b.txt", &declared());
        let old = caller().replacen("    refund();", "    before();", 1);
        write(
            &o.proj(),
            "a.txt",
            &old.replace("line 20 of", "line twenty of"),
        );
        let script = refunds(&o);
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "b.txt", Position::new(0, 0));
        let edit = |text: String| {
            vec![Step::Write {
                path: o.proj().join("a.txt"),
                text,
            }]
        };
        let turns = Agent::new()
            .on_prompt("first", edit(caller()))
            .on_prompt("second", edit(format!("top\n{}", caller())));
        agent::fake_agent(cx, &o, turns);
        let size = gpui_kit::size(px(1200.), px(560.));
        cx.simulate_window_resize(o.window.into(), size);
        let id = agent::start(cx, &o, "first");
        agent::wait_idle(cx, &o, &id);
        agent::send(cx, &o, &id, "second");
        agent::wait_idle(cx, &o, &id);
        act(cx, &o, |s, w, cx| s.open_review(&id, w, cx));
        with(cx, o.window, |_, _| {});
        assert_eq!(label(cx, o.window, "review-count"), "3 changes in 1 file");
        (o, script)
    }

    /// FR-001, R2: a session's review, where a file has one diff per turn.
    #[gpui_kit::test]
    fn a_review_has_the_panel_until_its_change_is_decided(cx: &mut TestAppContext) {
        for decide in ["keep", "reject"] {
            let (o, script) = open_review(cx);
            click_name(cx, &o, 100);
            peek(cx, &o);
            // The second turn moved it.
            let asked = script.recorder.with(DEFINITION);
            assert_eq!(
                asked[0]["params"]["position"],
                json!({ "line": 100, "character": 6 })
            );
            assert!(is_under(cx, &o, 100));

            // A comment on the line shares its row.
            let id = code_id(cx, &o, false, 100);
            let row = id.trim_start_matches("diff-code-").to_owned();
            click(cx, o.window, &format!("comment-add-0-{row}"));
            agent::type_task(cx, o.window, "Why?");
            click(cx, o.window, "comment-save");
            let comment = bounds(cx, &o, "comment-1");
            let panel = bounds(cx, &o, "peek");
            assert!(panel.top() >= comment.bottom(), "{panel:?} {comment:?}");

            // Another change is decided: the panel stays, and what is in
            // view.
            let place = front(cx, &o, |tab, _| tab.place.clone());
            let decide_at = |cx: &mut TestAppContext, ix: usize| {
                act(cx, &o, |s, w, cx| {
                    let CenterTab::Diff(id) = s.center else {
                        panic!("the review")
                    };
                    s.review_decide(id, ix, decide == "keep", w, cx)
                });
                with(cx, o.window, |_, _| {});
                with(cx, o.window, |_, _| {});
            };
            // Of the second turn, above the view.
            assert!(list_top(cx, &o).0 > 5);
            let before = bounds(cx, &o, "peek").top();
            decide_at(cx, 0);
            assert!(open_now(cx, &o), "{decide}");
            assert_eq!(bounds(cx, &o, "peek").top(), before, "{decide}");
            assert_eq!(front(cx, &o, |tab, _| tab.place.clone()), place);
            // Its own closes it.
            decide_at(cx, 2);
            assert!(!open_now(cx, &o), "{decide}");
            assert_eq!(cx.update(|cx| o.shell.read(cx).peeks.len()), 0);
        }
    }

    /// FR-009: a linked worktree that is no folder of the workspace.
    #[gpui_kit::test]
    fn a_worktree_outside_the_folders_has_no_server(cx: &mut TestAppContext) {
        let (o, script) = open_diffs(cx, false, refunds);
        let tree = o.proj().parent().unwrap().join("tree");
        let args = ["worktree", "add", "-q", tree.to_str().unwrap()];
        crate::edit_commands::tests::git(&o.proj(), &args);
        write(&tree, "a.txt", &caller());
        act(cx, &o, |s, w, cx| s.sync_git(w, cx));
        let diff = crate::git_panel::OpenDiff {
            repo: 1,
            path: Some("a.txt".into()),
            side: coris_git::DiffSide::Unstaged,
        };
        act(cx, &o, |s, _, cx| s.open_diff(diff, cx));
        wait(cx, "the diff", |cx| {
            front(cx, &o, |tab, _| {
                !tab.data.diffs.is_empty() && tab.key.root().ends_with("tree")
            })
        });
        with(cx, o.window, |_, _| {});
        let why = "Language servers are off for tree";
        assert_eq!(menu_at(cx, &o, false, 100), off(why));
        keys(cx, &o, "escape");
        keys(cx, &o, "alt-f12");
        assert_eq!(note_of(cx, &o), why);
        assert!(script.recorder.with(DEFINITION).is_empty());
    }

    /// US3.5: callers from a diff; its file is lent until the function is
    /// known.
    #[gpui_kit::test]
    fn callers_from_a_diff(cx: &mut TestAppContext) {
        const PREPARE: &str = "textDocument/prepareCallHierarchy";
        let (o, script) = open_diffs(cx, true, |o| {
            let range = json!({ "start": { "line": 40, "character": 3 },
                "end": { "line": 40, "character": 9 } });
            let uri = format!("file://{}", o.proj().join("b.txt").display());
            let item = json!({ "name": "refund", "kind": 12, "uri": uri,
                "range": range, "selectionRange": range });
            let mut capabilities = Script::default_capabilities();
            capabilities["callHierarchyProvider"] = json!(true);
            Script {
                capabilities: Some(capabilities),
                ..Script::default()
            }
            .reply(PREPARE, json!([item]))
            .reply("callHierarchy/incomingCalls", json!([]))
        });
        assert!(crate::edit_commands::tests::can(
            cx,
            &o,
            &crate::menus::ShowCallHierarchy
        ));
        click_name(cx, &o, 100);
        keys(cx, &o, "shift-alt-h");
        wait(cx, "the callers", |cx| {
            present(cx, o.window, "references-tree")
                && label(cx, o.window, "references-tree") == "Callers of refund"
        });
        let asked = script.recorder.with(PREPARE);
        assert_eq!(
            asked[0]["params"]["position"],
            json!({ "line": 99, "character": 6 })
        );
        let closed = received(cx, &script, "textDocument/didClose", 1);
        let uri = closed[0]["params"]["textDocument"]["uri"].to_string();
        assert!(uri.contains("a.txt"), "{uri}");
        assert_eq!(cx.update(|cx| o.shell.read(cx).diff_asked.clone()), None);
    }

    const REFERENCES: &str = "textDocument/references";

    /// `refund` is used three times in a.txt, once in b.txt and in c.txt.
    fn uses(o: &Opened) -> Value {
        let at = |name: &str, line, start| place(&o.proj().join(name), line, start, start + 6);
        json!([
            at("a.txt", 99, 4),
            at("a.txt", 149, 4),
            at("a.txt", 199, 4),
            at("b.txt", 40, 3),
            at("c.txt", 0, 0)
        ])
    }

    /// US2.1, US2.2 for the front, at `refund` in it.
    fn references_of_refund(cx: &mut TestAppContext, o: &Opened) {
        write(&o.proj(), "c.txt", "refund();\n");
        run(cx, o, crate::menus::PeekReferences);
        wait_code(cx, o);
        let title = "References to refund";
        assert_eq!(label(cx, o.window, "peek"), title);
        let bar = label(cx, o.window, "peek-title");
        assert_eq!(bar, format!("{title}, 5 in 3 files"));
        assert_eq!(label(cx, o.window, "peek-row-0"), "a.txt, 3");
        assert_eq!(label(cx, o.window, "peek-row-1"), "refund();");
        let line = |cx: &mut TestAppContext| {
            let code = code(cx, o);
            cx.update(|cx| code.read(cx).cursor_position().line)
        };
        assert_eq!(line(cx), 99);
        let first = code(cx, o);
        keys(cx, o, "down");
        assert_eq!((line(cx), code(cx, o)), (149, first), "one editor");
        keys(cx, o, "down");
        keys(cx, o, "down");
        wait_code(cx, o);
        assert_eq!(line(cx), 40);
        keys(cx, o, "up");
        wait_code(cx, o);
        assert_eq!(line(cx), 199);
        click(cx, o.window, "peek-row-7");
        wait_code(cx, o);
        assert_eq!(line(cx), 0);

        // The list of Shift F12, where F4 goes on.
        click(cx, o.window, "peek-to-references");
        assert!(!open_now(cx, o));
        let summary = label(cx, o.window, "references-summary");
        assert_eq!(summary, "5 results in 3 files for refund");
        keys(cx, o, "f4");
        assert_eq!(here(cx, o), ("a.txt".into(), Position::new(99, 4)));
    }

    #[gpui_kit::test]
    fn references_beside_the_code(cx: &mut TestAppContext) {
        let give = |o: &Opened| {
            let mut script = Script::default();
            let all = vec![uses(o), json!([])];
            script.calls.insert(REFERENCES.into(), all);
            script
        };
        let (o, _) = open_diffs(cx, false, give);
        click_name(cx, &o, 100);
        references_of_refund(cx, &o);

        let (o, _) = open_peeks(cx, 100, |_| Vec::new());
        let script = give(&o);
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(99, 6));
        references_of_refund(cx, &o);
        // None: the message, and no panel.
        open_at(cx, &o, &script, "a.txt", Position::new(99, 6));
        run(cx, &o, crate::menus::PeekReferences);
        wait(cx, "the message", |cx| {
            with(cx, o.window, |w, cx| {
                crate::toast::texts(w, cx).contains(&"No references found for refund".to_owned())
            })
        });
        assert!(!open_now(cx, &o));
    }

    /// SC-003: from the answer to the panel drawn with its code, in a file
    /// and a diff, both of 5 MiB, on the code of another as large. Plain
    /// text: the app colors code beside the window, but a test would run that
    /// in turn with it.
    #[gpui_kit::test]
    #[ignore = "timing; run with --release -- --ignored --nocapture"]
    fn five_mebibytes(cx: &mut TestAppContext) {
        const LINE: &str = "pub fn total(cents: u64) -> u64 { cents * 2 }\n";
        const LINES: usize = 5 * 1024 * 1024 / LINE.len();
        let at = LINES / 2;
        let text = |changed: &str| -> String {
            let line = |n| if n == at { changed } else { LINE };
            (0..LINES).map(line).collect()
        };
        let o = crate::files::tests::open_proj(cx, |proj| {
            write(proj, "a.txt", LINE.repeat(LINES).as_str());
            write(proj, "b.txt", LINE.repeat(LINES).as_str());
            commit(proj);
            write(proj, "a.txt", &text("pub fn more() -> u64 { total(1) }\n"));
        });
        let root = o.proj().canonicalize().unwrap();
        let measure = |cx: &mut TestAppContext, what: &str, at: At, offset: usize| {
            let mut times = Vec::new();
            for _ in 0..5 {
                let at = at.clone();
                let asked = Asked {
                    kind: AskedKind::Definitions,
                    name: "total".into(),
                    path: root.join("a.txt"),
                    line: 0,
                    column: 0,
                };
                let found = Location {
                    path: root.join("b.txt"),
                    range: 0..0,
                    line: LINES as u32 / 3,
                    column: 8,
                    text: LINE.trim_end().into(),
                    read_only: false,
                };
                let begun = std::time::Instant::now();
                act(cx, &o, |s, w, cx| {
                    let from = From {
                        tab: s.center,
                        at,
                        path: root.join("a.txt"),
                        offset,
                        version: None,
                    };
                    let places = s.lsp_places(vec![found], cx);
                    s.open_peek(asked, places, &from, w, cx);
                });
                wait_code(cx, &o);
                let code = code(cx, &o);
                cx.update(|cx| assert!(code.read(cx).row_bounds(LINES / 3 - 1).is_some()));
                times.push(begun.elapsed().as_millis());
                act(cx, &o, |s, w, cx| {
                    s.close_peek(s.center, true, w, cx).is_some()
                });
            }
            times.sort_unstable();
            println!("{what}: {times:?} ms");
            assert!(times[2] <= 100, "{what}: {times:?} ms");
        };
        open(cx, &o, "a.txt");
        measure(cx, "file", At::Cursor, at * LINE.len());

        click(cx, o.window, "right-tab-Changes");
        let row = "file-proj-changes-a.txt";
        wait(cx, "the change", |cx| present(cx, o.window, row));
        click(cx, o.window, row);
        wait(cx, "the diff", |cx| {
            !front(cx, &o, |tab, _| tab.data.diffs.is_empty())
        });
        let place = CodePlace {
            turn: None,
            path: "a.txt".into(),
            old_side: false,
            line: at as u32 + 1,
            at: 23,
            under: Point::default(),
        };
        measure(cx, "diff", At::Diff(place), 0);
    }
}
