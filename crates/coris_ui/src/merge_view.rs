//! The merge editor tab (`032-merge-editor`, `MergeEditor.dc.html`):
//! Incoming and Current over the Result, one conflict box per conflict with
//! its actions, and Complete Merge.
//!
//! The model is `coris_git::MergeDoc`; this view shows it. Every pane is the
//! editor's own text view (research R6): the panes are padded with blank
//! rows so each conflict takes the same rows everywhere, so they scroll in
//! step by sharing one offset, and the boxes and their action rows are
//! drawn over the blank rows by [`Overlay`], which reads where the editor
//! laid its rows out in the same frame.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{Blame, Decision, MergeDoc, MergeFile, MergeLayout, Pane, Side};
use coris_project::doc::language_for;
use coris_workspace::palette::binding_label;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::input::FoldRange;
use gpui_kit::component::input::{
    Editor, EditorState, InputEditsEvent, OverviewRulerDecoration,
    OverviewRulerDecorationCollection, Redo, Spacer, SpacerProvider, Undo,
};
use gpui_kit::component::resizable::resize_handle;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Axis, BorderStyle, Bounds, ClickEvent,
    ContentMask, Context, DragMoveEvent, Element, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, Hsla, InspectorElementId, InteractiveElement as _, IntoElement,
    KeyBinding, LayoutId, MouseButton, ParentElement as _, Pixels, Point, Render, Role,
    SharedString, StatefulInteractiveElement as _, Style, Styled as _, Subscription,
    TestSupportExt as _, WeakEntity, Window, anchored, deferred, div, fill, outline, point, px,
    relative,
};

use crate::git_panel::RepoId;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

gpui_kit::actions!(merge, [UndoMerge, RedoMerge]);

const CONTEXT: &str = "MergeEditor";

pub fn init(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let (undo, redo) = ("cmd-z", "cmd-shift-z");
    #[cfg(not(target_os = "macos"))]
    let (undo, redo) = ("ctrl-z", "ctrl-shift-z");
    cx.bind_keys([
        KeyBinding::new(undo, UndoMerge, Some(CONTEXT)),
        KeyBinding::new(redo, RedoMerge, Some(CONTEXT)),
    ]);
}

/// A merge tab's id, unique in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MergeId(pub usize);

/// What the tab asks of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeEvent {
    /// The Result was written for Complete Merge: stage the file.
    Stage {
        repo: RepoId,
        path: PathBuf,
    },
    /// Writing the file failed.
    Failed(String),
    /// Open file (US3.6): the working file in a file tab.
    OpenFile(PathBuf),
    /// Compare … with base (US4.2).
    Compare(Side),
    /// Resolve with the session's agent (US5.1).
    AskAgent,
    /// The resolver was stopped before it answered.
    StopAgent,
    /// Show the commit of this line (US6.5).
    LineCommit {
        side: Side,
        line: usize,
    },
    /// Open changes with the previous revision of a side (US6.5).
    PreviousRevision(Side),
    /// Toggle File Blame turned on: read both sides' blame (US6.6).
    ReadBlame,
    /// Split Editor Right, Close All and Close Saved (US6.4).
    SplitRight,
    CloseTabs {
        saved_only: bool,
    },
}

/// A drag of the border between Incoming and Current (0) or between them
/// and the Result (1).
pub(crate) struct MergeDrag(usize);

/// Where the borders sit, as fractions of the panes' room, before any drag.
const EVEN: (f32, f32) = (0.5, 0.5);

/// A pane's editor and its warning ticks.
struct PaneView {
    pane: Pane,
    state: Entity<EditorState>,
    ticks: Option<OverviewRulerDecorationCollection>,
    /// The offset this pane last reported, so a pane only leads the others
    /// when it moves itself.
    seen_y: f64,
    _subscriptions: Vec<Subscription>,
}

impl PaneView {
    /// Moves the pane to `y` at once, so what it reports next is its real
    /// offset, not one that would pull the others back.
    fn follow(&mut self, y: f64, cx: &mut App) {
        self.seen_y = self.state.update(cx, |state, cx| {
            state.scroll_by_y_f64(y - state.scroll_y_f64(), cx);
            state.scroll_y_f64()
        });
    }
}

/// Where Show Base puts the Base pane (US6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasePlace {
    Top,
    Center,
}

/// The menus of the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    More,
    Annotations,
}

/// What the spacer providers and the overlay read.
#[derive(Default)]
struct Shared {
    layout: MergeLayout,
}

pub struct MergeView {
    pub id: MergeId,
    pub repo: RepoId,
    pub root: PathBuf,
    pub file: MergeFile,
    doc: MergeDoc,
    shared: Rc<RefCell<Shared>>,
    panes: Vec<PaneView>,
    /// The focused conflict.
    focused: usize,
    /// What Save wrote last (or the file at open): the dot shows while the
    /// Result would write something else.
    saved: String,
    /// The file left the conflicted state outside this tab (Edge Cases).
    pub stale: bool,
    /// Complete Merge wrote the file and the stage is running.
    pub completing: bool,
    /// The scroll offset every pane shares.
    scroll_y: f64,
    /// "Toggle Collapse Unchanged Regions" is on.
    pub collapsed: bool,
    /// "Show Non-Conflicting Changes" is on (US4.3).
    pub show_clean: bool,
    /// The session's agent is resolving the conflicts (US5.1).
    pub resolving: bool,
    /// Incoming's share of the top row and the top row's share of the height.
    split: (f32, f32),
    /// Column Layout: Incoming, Result and Current side by side (US6.2).
    pub column: bool,
    pub base: Option<BasePlace>,
    /// The open toolbar menu and where it was opened.
    menu: Option<(Menu, Point<Pixels>)>,
    /// Toggle File Blame is on: each side's blame once read (US6.6).
    pub blame: Option<[Option<Arc<Blame>>; 2]>,
    focus: FocusHandle,
}

impl EventEmitter<MergeEvent> for MergeView {}

impl Focusable for MergeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Pads a pane so its lines sit on the shared rows.
struct Padding {
    shared: Rc<RefCell<Shared>>,
    pane: Pane,
}

impl SpacerProvider for Padding {
    fn spacers(&self, lines: std::ops::Range<usize>, _: &App) -> Vec<Spacer> {
        self.shared
            .borrow()
            .layout
            .padding(self.pane)
            .into_iter()
            .filter(|p| lines.contains(&p.line))
            .map(|p| {
                if p.above {
                    Spacer::above(p.line, p.rows)
                } else {
                    Spacer::below(p.line, p.rows)
                }
            })
            .collect()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn hsla(token: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = color(token).into();
    c.a = alpha;
    c
}

/// The byte range where two texts differ, and what replaces it.
fn changed_span(old: &str, new: &str) -> Option<(std::ops::Range<usize>, String)> {
    if old == new {
        return None;
    }
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    Some((
        start..old.len() - end,
        new[start..new.len() - end].to_owned(),
    ))
}

impl MergeView {
    pub fn new(
        id: MergeId,
        repo: RepoId,
        root: PathBuf,
        file: MergeFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let doc = MergeDoc::open(&file);
        let shared = Rc::new(RefCell::new(Shared::default()));
        let panes: Vec<PaneView> = [Pane::Incoming, Pane::Current, Pane::Result]
            .into_iter()
            .map(|pane| Self::pane_view(&doc, &shared, &file, pane, window, cx))
            .collect();
        let saved = doc.file_text();
        let mut view = Self {
            id,
            repo,
            root,
            file,
            doc,
            shared,
            panes,
            focused: 0,
            saved,
            stale: false,
            completing: false,
            scroll_y: 0.,
            collapsed: false,
            show_clean: false,
            resolving: false,
            split: EVEN,
            column: false,
            base: None,
            menu: None,
            blame: None,
            focus: cx.focus_handle(),
        };
        view.relayout(cx);
        view
    }

    /// A pane's editor: read only but for the Result, padded to the shared
    /// rows, scrolling the others with it.
    fn pane_view(
        doc: &MergeDoc,
        shared: &Rc<RefCell<Shared>>,
        file: &MergeFile,
        pane: Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneView {
        let text: SharedString = match pane {
            Pane::Incoming => doc.incoming(),
            Pane::Current => doc.current(),
            Pane::Result => doc.result(),
            Pane::Base => doc.base(),
        }
        .to_owned()
        .into();
        let provider = Rc::new(Padding {
            shared: shared.clone(),
            pane,
        });
        let language = language_for(&file.path);
        let state = cx.new(|cx| {
            // Folding a single pane would break the shared rows; only
            // Collapse Unchanged Regions folds, in every pane.
            let mut state = EditorState::new(window, cx)
                .folding(false)
                // The panes scroll as one; a stretch past the end would
                // move only the one under the pointer.
                .scroll_bounce(false)
                .language(language)
                .soft_wrap(false)
                .default_value(text);
            state.set_readonly(pane != Pane::Result, cx);
            state.set_spacer_provider(Some(provider), cx);
            state
        });
        let mut subscriptions =
            vec![cx.observe(&state, move |this, state, cx| this.pane_changed(state, cx))];
        if pane == Pane::Result {
            subscriptions.push(cx.subscribe_in(
                &state,
                window,
                |this, state, event: &InputEditsEvent, window, cx| {
                    this.typed(state.clone(), event, window, cx)
                },
            ));
        }
        PaneView {
            pane,
            state,
            ticks: None,
            seen_y: 0.,
            _subscriptions: subscriptions,
        }
    }

    /// Show Base Top or Center (US6.3); the place already shown hides it.
    fn toggle_base(&mut self, place: BasePlace, window: &mut Window, cx: &mut Context<Self>) {
        if self.base == Some(place) {
            self.base = None;
            self.panes.retain(|p| p.pane != Pane::Base);
        } else {
            if self.base.is_none() {
                let view =
                    Self::pane_view(&self.doc, &self.shared, &self.file, Pane::Base, window, cx);
                let y = self.scroll_y;
                view.state
                    .update(cx, |state, cx| state.set_scroll_y_f64(y, cx));
                self.panes.push(view);
            }
            self.base = Some(place);
        }
        self.relayout(cx);
        if self.collapsed {
            self.apply_folds(window, cx);
        }
    }

    /// One of the panes has the keyboard focus.
    pub(crate) fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.panes
            .iter()
            .any(|p| p.state.read(cx).focus_handle(cx).is_focused(window))
    }

    pub fn doc(&self) -> &MergeDoc {
        &self.doc
    }

    /// The file's name, for the tab and the dialogs.
    pub fn name(&self) -> String {
        self.file.path.file_name().map_or_else(
            || self.file.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// The Result would write something other than the file has.
    pub fn dirty(&self) -> bool {
        self.doc.file_text() != self.saved
    }

    /// "Merging main into agent/refund".
    pub fn operation(&self) -> String {
        self.file
            .operation
            .describe(&self.file.current_name, &self.file.incoming_name)
    }

    fn pane(&self, pane: Pane) -> Option<&Entity<EditorState>> {
        self.panes.iter().find(|p| p.pane == pane).map(|p| &p.state)
    }

    /// The shared rows and the warning ticks after any change.
    fn relayout(&mut self, cx: &mut Context<Self>) {
        let panes: Vec<Pane> = self.panes.iter().map(|p| p.pane).collect();
        self.shared.borrow_mut().layout = self.doc.layout(&panes);
        for view in &mut self.panes {
            let ranges = ticks(&self.doc, view.pane);
            if let Some(ticks) = view.ticks.take() {
                ticks.dispose(cx);
            }
            view.ticks = Some(view.state.update(cx, |state, cx| {
                state.refresh_spacers(cx);
                state.create_overview_ruler_decorations_collection(
                    ranges
                        .into_iter()
                        .map(|r| {
                            OverviewRulerDecoration::new(r).with_color(color(theme::WARNING).into())
                        })
                        .collect(),
                    cx,
                )
            }));
        }
        cx.notify();
    }

    /// A pane scrolled or changed: the others follow its offset.
    fn pane_changed(&mut self, state: Entity<EditorState>, cx: &mut Context<Self>) {
        let y = state.read(cx).scroll_y_f64();
        let Some(view) = self.panes.iter_mut().find(|p| p.state == state) else {
            return;
        };
        // Only a change of the pane's own offset leads: a pane given a
        // deferred offset reads its old one until it lays out.
        if (y - view.seen_y).abs() < 0.5 {
            return;
        }
        view.seen_y = y;
        // A deferred offset landing: the pane caught up with the others.
        if (y - self.scroll_y).abs() < 0.5 {
            return;
        }
        self.scroll_y = y;
        for view in &mut self.panes {
            if view.state != state {
                view.follow(y, cx);
            }
        }
        cx.notify();
    }

    /// Typing in the Result (R3).
    fn typed(
        &mut self,
        state: Entity<EditorState>,
        event: &InputEditsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Events arrive after the update that caused them, so a Result
        // already equal to the model is our own `sync_result`.
        if state.read(cx).value().as_ref() == self.doc.result() {
            return;
        }
        let at = now_ms();
        for (edit, rope) in event.edits() {
            let text = rope.slice(edit.start_byte..edit.new_end_byte).to_string();
            self.doc.edit(edit.start_byte..edit.old_end_byte, &text, at);
        }
        self.relayout(cx);
        if self.collapsed {
            self.apply_folds(window, cx);
        }
    }

    /// Brings the Result editor to the model's text, replacing only what
    /// differs so the caret and scroll stay.
    fn sync_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.pane(Pane::Result).cloned() else {
            return;
        };
        let shown = state.read(cx).value().to_string();
        if let Some((range, text)) = changed_span(&shown, self.doc.result()) {
            state.update(cx, |state, cx| {
                state.set_selected_range(range, cx);
                state.replace(text, window, cx);
            });
        }
        self.relayout(cx);
        if self.collapsed {
            self.apply_folds(window, cx);
        }
    }

    /// Folds the unchanged runs in every pane while collapsed, else none
    /// (US3.4): each pane hides as many lines at each place, so the
    /// conflicts stay level.
    fn apply_folds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A fold keeps its first line shown: the run starts one line later
        // at the top of the file.
        let runs: Vec<[std::ops::Range<usize>; 4]> = if self.collapsed {
            self.doc
                .hidden()
                .into_iter()
                .map(|r| r.map(|l| l.start.max(1)..l.end))
                .filter(|r| r.iter().all(|l| !l.is_empty()))
                .collect()
        } else {
            Vec::new()
        };
        let this = cx.entity().downgrade();
        for view in &self.panes {
            let p = view.pane.ix();
            let folds: Vec<(usize, usize)> =
                runs.iter().map(|r| (r[p].start - 1, r[p].end)).collect();
            let this = this.clone();
            view.state.update(cx, |state, cx| {
                if folds.is_empty() {
                    state.set_folding(false, window, cx);
                    return;
                }
                state.set_folding(true, window, cx);
                state.apply_highlighter_fold_candidates(
                    folds.iter().map(|(a, b)| FoldRange::new(*a, *b)).collect(),
                    cx,
                );
                for (start, _) in &folds {
                    state.set_folded(*start, true, cx);
                }
                let hidden: Vec<(usize, usize)> =
                    folds.iter().map(|(a, b)| (*a, b - a - 1)).collect();
                state.set_fold_placeholder_renderer(
                    Some(Rc::new(move |row| {
                        let n = hidden
                            .iter()
                            .find(|(a, _)| *a == row)
                            .map_or(0, |(_, n)| *n);
                        hidden_row(row, n, this.clone())
                    })),
                    cx,
                );
            });
        }
        cx.notify();
    }

    /// The agent's answer goes into the Result (US5.2); returns how many
    /// unhandled conflicts it left (US5.4).
    pub fn apply_agent_reply(
        &mut self,
        reply: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        self.resolving = false;
        let mut left = 0;
        self.change(window, cx, |doc| left = doc.apply_agent_reply(reply));
        left
    }

    /// The blame painted beside `pane`, while Toggle File Blame is on.
    fn blame_of(&self, pane: Pane) -> Option<Option<Arc<Blame>>> {
        let blame = self.blame.as_ref()?;
        match pane {
            Pane::Incoming => Some(blame[0].clone()),
            Pane::Current => Some(blame[1].clone()),
            _ => None,
        }
    }

    /// The side whose editor holds the focus, Current when neither does,
    /// and the caret's line in it.
    fn caret(&self, window: &Window, cx: &App) -> (Side, usize) {
        let focused = |pane| {
            self.pane(pane)
                .filter(|s| s.read(cx).focus_handle(cx).contains_focused(window, cx))
        };
        let (side, state) = match focused(Pane::Incoming) {
            Some(state) => (Side::Incoming, Some(state)),
            None => (Side::Current, self.pane(Pane::Current)),
        };
        let line = state.map_or(0, |s| s.read(cx).cursor_position().line as usize);
        (side, line)
    }

    fn open_menu(&mut self, menu: Menu, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = if self.menu.map(|(m, _)| m) == Some(menu) {
            None
        } else {
            Some((menu, at))
        };
        cx.notify();
    }

    /// More actions and File annotations (US6.1, US6.6), under the button.
    fn render_menu(&self, menu: Menu, at: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let item = |id: &'static str, label: &'static str, checked: bool, keys: &str| {
            crate::graph_view::menu_item(id.to_owned(), String::new(), false)
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .w(size(theme::ICON_SIZE_SMALL))
                        .when(checked, |d| d.child("\u{2713}")),
                )
                .child(label)
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(keys.to_owned()),
                )
                .aria_label(label)
                .aria_selected(checked)
        };
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.menu = None;
            cx.notify();
        };
        let line = || {
            div()
                .h(px(1.))
                .my(size(theme::SPACE_4))
                .bg(color(theme::BORDER_STRONG))
        };
        let disabled = |id: &'static str, label: &'static str| {
            crate::graph_view::menu_item(id.to_owned(), label.to_owned(), false)
                .pl(size(
                    theme::SPACE_10 + theme::SPACE_8 + theme::ICON_SIZE_SMALL,
                ))
                .cursor_default()
                .text_color(color(theme::SUBTLE))
                .aria_label(label)
                .tooltip(|window, cx| Tooltip::new("Not available yet").build(window, cx))
                .test_support()
        };
        let mut list = div()
            .id("merge-menu")
            .w(size(theme::TAB_MENU_WIDTH))
            .py(size(theme::SPACE_4))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(size(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND));
        match menu {
            Menu::More => {
                let base = self.base;
                list = list
                    .child(
                        item(
                            "merge-menu-split-right",
                            "Split Editor Right",
                            false,
                            &binding_label(crate::split::SPLIT_KEY),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            close(this, cx);
                            cx.emit(MergeEvent::SplitRight);
                        }))
                        .test_support(),
                    )
                    .child(line())
                    .child(
                        item("merge-menu-mixed", "Mixed Layout", !self.column, "")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.column = false;
                                close(this, cx);
                            }))
                            .test_support(),
                    )
                    .child(
                        item("merge-menu-column", "Column Layout", self.column, "")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.column = true;
                                close(this, cx);
                            }))
                            .test_support(),
                    )
                    .child(line())
                    .child(
                        item(
                            "merge-menu-base-top",
                            "Show Base Top",
                            base == Some(BasePlace::Top),
                            "",
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.toggle_base(BasePlace::Top, window, cx);
                            close(this, cx);
                        }))
                        .test_support(),
                    )
                    .child(
                        item(
                            "merge-menu-base-center",
                            "Show Base Center",
                            base == Some(BasePlace::Center),
                            "",
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.toggle_base(BasePlace::Center, window, cx);
                            close(this, cx);
                        }))
                        .test_support(),
                    )
                    .child(line())
                    .child(
                        item(
                            "merge-menu-non-conflicting",
                            "Show Non-Conflicting Changes",
                            self.show_clean,
                            "",
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.show_clean = !this.show_clean;
                            close(this, cx);
                        }))
                        .test_support(),
                    )
                    .child(line())
                    .child(
                        item("merge-menu-close-all", "Close All", false, "Ctrl K W")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                close(this, cx);
                                cx.emit(MergeEvent::CloseTabs { saved_only: false });
                            }))
                            .test_support(),
                    )
                    .child(
                        item("merge-menu-close-saved", "Close Saved", false, "Ctrl K U")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                close(this, cx);
                                cx.emit(MergeEvent::CloseTabs { saved_only: true });
                            }))
                            .test_support(),
                    );
            }
            Menu::Annotations => {
                list = list
                    .child(
                        item(
                            "merge-menu-blame",
                            "Toggle File Blame",
                            self.blame.is_some(),
                            "",
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            close(this, cx);
                            if this.blame.take().is_none() {
                                this.blame = Some([None, None]);
                                cx.emit(MergeEvent::ReadBlame);
                            }
                        }))
                        .test_support(),
                    )
                    .child(disabled("merge-menu-heatmap", "Toggle File Heatmap"))
                    .child(disabled("merge-menu-changes", "Toggle File Changes"))
                    .child(line())
                    .child(disabled(
                        "merge-menu-annotation-settings",
                        "Open File Annotation Settings",
                    ));
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("merge-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)))
                    .test_support(),
            )
            .child(deferred(anchored().position(at).child(list.test_support())))
            .into_any_element()
    }

    /// Toggle Collapse Unchanged Regions; a click on a hidden row turns it
    /// off (US3.4, US3.5).
    pub fn set_collapsed(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.collapsed = on;
        self.apply_folds(window, cx);
        self.scroll_to(self.focused, cx);
    }

    /// Previous or Next conflict, wrapping (US3.2).
    pub fn go_to(&mut self, step: isize, cx: &mut Context<Self>) {
        let n = self.doc.conflicts().len();
        if n == 0 {
            return;
        }
        self.focused = (self.focused as isize + step).rem_euclid(n as isize) as usize;
        self.scroll_to(self.focused, cx);
    }

    /// Scrolls every pane so the conflict's action row is two rows down.
    fn scroll_to(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(rows) = self.shared.borrow().layout.conflict_rows(ix) else {
            return;
        };
        let Some(state) = self.pane(Pane::Result) else {
            return;
        };
        let line_height = state
            .read(cx)
            .line_height()
            .map_or(f64::from(theme::MERGE_LINE_HEIGHT), |h| {
                f64::from(f32::from(h))
            });
        // Folded lines above it take no rows.
        let start = self.doc.conflicts()[ix].result.start;
        let line = self.doc.result()[..start].matches('\n').count();
        let hidden: usize = if self.collapsed {
            self.doc
                .hidden()
                .iter()
                .map(|r| r[Pane::Result.ix()].start.max(1)..r[Pane::Result.ix()].end)
                .filter(|r| r.end <= line)
                .map(|r| r.len())
                .sum()
        } else {
            0
        };
        let row = rows.start.saturating_sub(hidden).saturating_sub(2);
        let y = -(row as f64) * line_height;
        self.scroll_y = y;
        for view in &mut self.panes {
            view.follow(y, cx);
            // Again once laid out: folding may have changed the height.
            view.state
                .update(cx, |state, cx| state.set_scroll_y_f64(y, cx));
        }
        cx.notify();
    }

    /// A border is dragged (US3.7): the panes take the pointer's share.
    fn drag(&mut self, event: &DragMoveEvent<MergeDrag>, ix: usize, cx: &mut Context<Self>) {
        if event.drag(cx).0 != ix {
            return;
        }
        let (bounds, at) = (event.bounds, event.event.position);
        let share = match ix {
            0 => (at.x - bounds.left()) / bounds.size.width,
            _ => (at.y - bounds.top()) / bounds.size.height,
        };
        let share = share.clamp(0.15, 0.85);
        match event.drag(cx).0 {
            0 => self.split.0 = share,
            _ => self.split.1 = share,
        }
        cx.notify();
    }

    /// Runs a change on the model and shows it.
    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut MergeDoc),
    ) {
        f(&mut self.doc);
        self.sync_result(window, cx);
    }

    pub fn accept(&mut self, ix: usize, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = ix;
        if self.doc.conflicts()[ix].decision.has(side) {
            self.change(window, cx, |doc| doc.remove(ix, side));
        } else {
            self.change(window, cx, |doc| doc.accept(ix, side));
        }
    }

    pub fn combine(&mut self, ix: usize, first: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = ix;
        self.change(window, cx, |doc| doc.combine(ix, first));
    }

    pub fn ignore(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = ix;
        self.change(window, cx, |doc| doc.ignore(ix));
    }

    pub fn reset(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = ix;
        self.change(window, cx, |doc| doc.reset(ix));
    }

    pub fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, MergeDoc::reset_all);
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |doc| {
            doc.undo();
        });
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |doc| {
            doc.redo();
        });
    }

    fn absolute(&self) -> PathBuf {
        self.root.join(&self.file.path)
    }

    /// Save and Save with Conflicts: markers where nothing was decided,
    /// nothing staged (US2.3).
    pub fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.doc.file_text();
        match std::fs::write(self.absolute(), &text) {
            Ok(()) => {
                self.saved = text;
                cx.notify();
                true
            }
            Err(e) => {
                cx.emit(MergeEvent::Failed(format!(
                    "Could not save {}: {e}",
                    self.name()
                )));
                false
            }
        }
    }

    /// Complete Merge once asked or when every conflict is handled: writes
    /// the Result, base text where undecided, and asks the shell to stage.
    pub fn complete(&mut self, cx: &mut Context<Self>) {
        let text = self.doc.complete_text();
        if let Err(e) = std::fs::write(self.absolute(), &text) {
            cx.emit(MergeEvent::Failed(format!(
                "Could not write {}: {e}",
                self.name()
            )));
            return;
        }
        self.saved = self.doc.file_text();
        self.completing = true;
        cx.emit(MergeEvent::Stage {
            repo: self.repo,
            path: self.file.path.clone(),
        });
        cx.notify();
    }
}

/// The byte ranges of a pane's conflicts, for the warning ticks.
fn ticks(doc: &MergeDoc, pane: Pane) -> Vec<std::ops::Range<usize>> {
    let text = match pane {
        Pane::Incoming => doc.incoming(),
        Pane::Current => doc.current(),
        Pane::Base => doc.base(),
        Pane::Result => {
            return doc.conflicts().iter().map(|c| c.result.clone()).collect();
        }
    };
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .chain(std::iter::once(text.len()))
        .collect();
    let at = |line: usize| starts[line.min(starts.len() - 1)];
    doc.conflicts()
        .iter()
        .map(|c| {
            let lines = match pane {
                Pane::Incoming => &c.incoming,
                Pane::Current => &c.current,
                _ => &c.base,
            };
            at(lines.start)..at(lines.end)
        })
        .collect()
}

impl Render for MergeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fonts = cx.global::<Fonts>().clone();
        let remaining = self.doc.remaining();
        let path = self.file.path.clone();
        let crumbs: Vec<String> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let short = |id: &Option<coris_git::CommitId>| {
            id.as_ref()
                .map(|id| id.0.get(..7).unwrap_or(&id.0).to_owned())
        };
        let incoming = self.pane_column(
            Pane::Incoming,
            "Incoming",
            short(&self.file.incoming_id),
            self.file.incoming_name.clone(),
            cx,
        );
        let current = self.pane_column(
            Pane::Current,
            "Current",
            short(&self.file.current_id),
            self.file.current_name.clone(),
            cx,
        );
        let result = self.result_column(remaining, cx);
        let base = self
            .base
            .map(|_| self.pane_column(Pane::Base, "Base", None, "Common ancestor".to_owned(), cx));
        let (base_top, base_center) = match self.base {
            Some(BasePlace::Top) => (
                base.map(|b| {
                    div()
                        .h(relative(0.3))
                        .flex_shrink_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(b)
                        .child(rule(false))
                }),
                None,
            ),
            Some(BasePlace::Center) => (None, base),
            None => (None, None),
        };
        div()
            .id("merge-editor")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(color(theme::BACKGROUND))
            .on_action(cx.listener(|this, _: &UndoMerge, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &RedoMerge, window, cx| this.redo(window, cx)))
            // The Result editor's own Undo would forget decisions (R4).
            .capture_action(cx.listener(|this, _: &Undo, window, cx| {
                cx.stop_propagation();
                this.undo(window, cx);
            }))
            .capture_action(cx.listener(|this, _: &Redo, window, cx| {
                cx.stop_propagation();
                this.redo(window, cx);
            }))
            .child(
                div()
                    .id("merge-path")
                    .h(size(theme::MERGE_PATH_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_4))
                    .px(size(theme::SPACE_12))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .children(crumbs.iter().enumerate().flat_map(|(ix, part)| {
                        let last = ix + 1 == crumbs.len();
                        let sep = (ix > 0).then(|| div().child("\u{203a}").into_any_element());
                        sep.into_iter().chain(std::iter::once(
                            div()
                                .when(last, |d| d.text_color(color(theme::FOREGROUND_BRIGHT)))
                                .child(part.clone())
                                .into_any_element(),
                        ))
                    }))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("merge-operation")
                            .child(self.operation())
                            .test_support(),
                    )
                    .test_support(),
            )
            .when(self.stale, |el| {
                el.child(
                    div()
                        .id("merge-stale")
                        .h(size(theme::MERGE_PATH_HEIGHT))
                        .flex()
                        .items_center()
                        .px(size(theme::SPACE_12))
                        .bg(color(theme::BANNER_WARNING))
                        .text_color(color(theme::WARNING))
                        .child("This file is no longer in conflict")
                        .test_support(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .font_family(fonts.mono.clone())
                    .children(base_top)
                    .map(|body| {
                        if self.column {
                            // Incoming, (Base,) Result and Current (US6.2).
                            body.child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .child(incoming)
                                    .child(rule(true))
                                    .children(
                                        base_center.map(|b| {
                                            div().flex_1().min_w_0().h_full().flex().child(b)
                                        }),
                                    )
                                    .when(self.base == Some(BasePlace::Center), |row| {
                                        row.child(rule(true))
                                    })
                                    .child(result)
                                    .child(rule(true))
                                    .child(current),
                            )
                        } else {
                            body.on_drag_move(
                                cx.listener(|this, event, _, cx| this.drag(event, 1, cx)),
                            )
                            .child(
                                div()
                                    .h(relative(self.split.1))
                                    .flex_shrink_0()
                                    .min_h_0()
                                    .flex()
                                    .on_drag_move(
                                        cx.listener(|this, event, _, cx| this.drag(event, 0, cx)),
                                    )
                                    .child(
                                        div()
                                            .w(relative(self.split.0))
                                            .flex_shrink_0()
                                            .h_full()
                                            .flex()
                                            .child(incoming),
                                    )
                                    .child(border(0, Axis::Horizontal, cx))
                                    .children(base_center.map(|b| {
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .flex()
                                            .child(b)
                                            .child(rule(true))
                                    }))
                                    .child(current),
                            )
                            .child(border(1, Axis::Vertical, cx))
                            .child(result)
                        }
                    }),
            )
            .children(self.menu.map(|(menu, at)| self.render_menu(menu, at, cx)))
            .test_support()
    }
}

/// A 1 px line between panes that are not resized by dragging.
fn rule(vertical: bool) -> gpui_kit::Div {
    let line = div().flex_shrink_0().bg(color(theme::BORDER));
    if vertical {
        line.w(px(1.)).h_full()
    } else {
        line.h(px(1.)).w_full()
    }
}

/// A border between panes, dragged to resize them; a double click evens
/// them out again (US3.7).
fn border(ix: usize, axis: Axis, cx: &mut Context<MergeView>) -> impl IntoElement {
    resize_handle::<MergeDrag, crate::panels::NoGhost>(format!("merge-border-{ix}"), axis)
        .on_drag(MergeDrag(ix), |_, _, _, cx| {
            cx.new(|_| crate::panels::NoGhost)
        })
        .on_double_click(cx.listener(|this, _, _, cx| {
            this.split = EVEN;
            cx.notify();
        }))
}

/// The row a fold leaves: "N hidden lines"; a click shows them again (US3.5).
fn hidden_row(row: usize, n: usize, view: WeakEntity<MergeView>) -> AnyElement {
    div()
        .id(ElementId::Name(format!("merge-hidden-{row}").into()))
        .ml(size(theme::SPACE_12))
        .px(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::ELEVATED))
        .text_color(color(theme::MUTED))
        .cursor_pointer()
        .child(codicon(
            Codicon::Unfold,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .child(format!("{n} hidden lines"))
        .aria_label(format!("{n} hidden lines"))
        // The editor unfolds this one line on the press, before any click
        // could finish: the press turns the whole collapse off.
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            view.update(cx, |view, cx| view.set_collapsed(false, window, cx))
                .ok();
        })
        .test_support()
        .into_any_element()
}

/// A 26-square toolbar button (`MergeEditor.dc.html` `.tb`).
fn tool(
    id: &str,
    label: &'static str,
    name: Codicon,
    token: u32,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    tool_with(id, label, name, token)
        .cursor_pointer()
        .hover(|s| s.bg(color(theme::BORDER_STRONG)))
}

/// [`tool`] without the pointer and hover: a disabled one.
fn tool_with(
    id: &str,
    label: &'static str,
    name: Codicon,
    token: u32,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(ElementId::Name(id.to_owned().into()))
        .size(size(theme::MERGE_TOOL_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .role(Role::Button)
        .aria_label(label)
        .child(codicon(name, theme::ICON_SIZE_SMALL, token))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

fn tool_separator() -> gpui_kit::Div {
    div()
        .w(px(1.))
        .h(size(theme::MERGE_TOOL_SEPARATOR))
        .mx(size(theme::SPACE_4))
        .bg(color(theme::BORDER))
}

/// A clickable text action of an action row (`MergeEditor.dc.html` `.lz`).
fn link(id: String, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(ElementId::Name(id.into()))
        .cursor_pointer()
        .text_color(color(theme::MUTED))
        .hover(|s| s.text_color(color(theme::PRIMARY)).underline())
        .child(label.into())
}

fn separator() -> gpui_kit::Div {
    div().text_color(color(theme::SUBTLE)).child("|")
}

impl MergeView {
    /// The toolbar at the right of the tab row (US3.1).
    /// `agent` is whether a session can resolve this file, or why not.
    pub(crate) fn toolbar(
        &self,
        agent: Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_button = match agent {
            _ if self.resolving => tool(
                "merge-toolbar-agent",
                "Resolving with the session\u{2019}s agent \u{b7} click to stop",
                Codicon::Loading,
                theme::AGENT,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                cx.emit(MergeEvent::StopAgent);
                this.resolving = false;
                cx.notify();
            })),
            Ok(()) => tool(
                "merge-toolbar-agent",
                "Resolve with the session\u{2019}s agent",
                Codicon::Sparkle,
                theme::AGENT,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.doc.remaining() > 0 {
                    cx.emit(MergeEvent::AskAgent);
                }
            })),
            // Disabled, with why (US5.3).
            Err(why) => tool_with("merge-toolbar-agent", why, Codicon::Sparkle, theme::SUBTLE),
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_2))
            .px(size(theme::SPACE_8))
            .child(agent_button.test_support())
            .child(
                tool("merge-toolbar-open-file", "Open file", Codicon::GoToFile, theme::MUTED)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        cx.emit(MergeEvent::OpenFile(this.root.join(&this.file.path)))
                    }))
                    .test_support(),
            )
            .child(tool_separator())
            .child(
                tool("merge-toolbar-prev", "Previous conflict", Codicon::ArrowUp, theme::MUTED)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to(-1, cx)))
                    .test_support(),
            )
            .child(
                tool("merge-toolbar-next", "Next conflict", Codicon::ArrowDown, theme::MUTED)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_to(1, cx)))
                    .test_support(),
            )
            .child(tool_separator())
            .child(
                tool(
                    "merge-toolbar-prev-revision",
                    "Open changes with the previous revision",
                    Codicon::ArrowLeft,
                    theme::MUTED,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let (side, _) = this.caret(window, cx);
                    cx.emit(MergeEvent::PreviousRevision(side))
                }))
                .test_support(),
            )
            .child(
                tool(
                    "merge-toolbar-line-commit",
                    "Show the commit of this line",
                    Codicon::GitCommit,
                    theme::MUTED,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let (side, line) = this.caret(window, cx);
                    cx.emit(MergeEvent::LineCommit { side, line })
                }))
                .test_support(),
            )
            // Each side is its branch's newest commit: nothing comes after.
            .child(
                tool_with(
                    "merge-toolbar-next-revision",
                    "Open changes with the next revision \u{b7} this side is its branch\u{2019}s newest",
                    Codicon::ArrowRight,
                    theme::SUBTLE,
                )
                .test_support(),
            )
            .child(tool_separator())
            .child(
                tool(
                    "merge-toolbar-collapse",
                    "Toggle Collapse Unchanged Regions",
                    if self.collapsed {
                        Codicon::MapFilled
                    } else {
                        Codicon::Map
                    },
                    if self.collapsed {
                        theme::PRIMARY
                    } else {
                        theme::MUTED
                    },
                )
                .when(self.collapsed, |b| b.bg(color(theme::ELEVATED)))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.set_collapsed(!this.collapsed, window, cx)
                }))
                .test_support(),
            )
            .child(
                tool(
                    "merge-toolbar-annotations",
                    "File annotations",
                    Codicon::ListSelection,
                    theme::MUTED,
                )
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.open_menu(Menu::Annotations, event.position(), cx)
                }))
                .test_support(),
            )
            .child(
                tool("merge-toolbar-more", "More actions", Codicon::Ellipsis, theme::MUTED)
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        this.open_menu(Menu::More, event.position(), cx)
                    }))
                    .test_support(),
            )
            .into_any_element()
    }

    fn header(&self, title: &'static str, detail: Vec<AnyElement>) -> gpui_kit::Div {
        div()
            .h(size(theme::MERGE_PANE_HEADER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .pl(size(theme::SPACE_10))
            .pr(size(theme::SPACE_8))
            .bg(color(theme::PANEL))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .text_size(size(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(title),
            )
            .children(detail)
    }

    fn pane_column(
        &self,
        pane: Pane,
        title: &'static str,
        id: Option<String>,
        branch: String,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let side = if pane == Pane::Incoming {
            Side::Incoming
        } else {
            Side::Current
        };
        // Base is shown only: no actions (US6.3).
        let shown_only = pane == Pane::Base;
        let mut detail = vec![
            div()
                .child(match id {
                    Some(id) => format!("{id} \u{b7} {branch}"),
                    None => branch,
                })
                .into_any_element(),
            div().flex_1().into_any_element(),
            tool(
                &format!("merge-accept-all-{}", title.to_lowercase()),
                if side == Side::Incoming {
                    "Accept all changes from Incoming"
                } else {
                    "Accept all changes from Current"
                },
                Codicon::CheckAll,
                theme::MUTED,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.change(window, cx, |doc| doc.accept_all(side))
            }))
            .test_support()
            .into_any_element(),
            tool(
                &format!("merge-compare-{}", title.to_lowercase()),
                if side == Side::Incoming {
                    "Compare Incoming with base"
                } else {
                    "Compare Current with base"
                },
                Codicon::GitCompare,
                theme::MUTED,
            )
            .on_click(
                cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MergeEvent::Compare(side))),
            )
            .test_support()
            .into_any_element(),
        ];
        if shown_only {
            detail.truncate(1);
        }
        let actions = self
            .doc
            .conflicts()
            .iter()
            .enumerate()
            .filter(|_| !shown_only)
            .map(|(ix, conflict)| (ix, self.side_actions(ix, conflict, side, cx)))
            .collect();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.header(title, detail))
            .child(self.pane_body(pane, actions))
    }

    fn side_actions(
        &self,
        ix: usize,
        conflict: &coris_git::Conflict,
        side: Side,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, other) = match side {
            Side::Incoming => ("incoming", "Incoming"),
            Side::Current => ("current", "Current"),
        };
        let has = conflict.decision.has(side);
        let label = if has {
            format!("Remove {other}")
        } else {
            format!("Accept {other}")
        };
        let combine = conflict.adds_only && conflict.decision == Decision::None;
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_5))
            .text_size(size(theme::TEXT_MERGE_ACTION))
            .child(
                link(format!("merge-accept-{name}-{ix}"), label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.accept(ix, side, window, cx)
                    }))
                    .test_support(),
            )
            .when(combine, |row| {
                row.child(separator()).child(
                    link(
                        format!("merge-combine-{name}-{ix}"),
                        format!("Accept Combination ({other} First)"),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.combine(ix, side, window, cx)
                    }))
                    .test_support(),
                )
            })
            .child(separator())
            .child(
                link(format!("merge-ignore-{name}-{ix}"), "Ignore")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.ignore(ix, window, cx)
                    }))
                    .test_support(),
            )
            .into_any_element()
    }

    fn result_column(&self, remaining: usize, cx: &mut Context<Self>) -> gpui_kit::Div {
        let (text, token) = match remaining {
            0 => ("All conflicts handled".to_owned(), theme::SUCCESS),
            1 => ("1 Conflict Remaining".to_owned(), theme::MUTED),
            n => (format!("{n} Conflicts Remaining"), theme::MUTED),
        };
        let detail = vec![
            div()
                .font_family(cx.global::<Fonts>().mono.clone())
                .child(self.file.path.display().to_string())
                .into_any_element(),
            div().flex_1().into_any_element(),
            div()
                .id("merge-remaining")
                .text_color(color(token))
                .aria_label(text.clone())
                .child(text)
                .test_support()
                .into_any_element(),
            div()
                .id("merge-reset-all")
                .cursor_pointer()
                .px(size(theme::SPACE_4))
                .rounded(size(theme::RADIUS_CHIP))
                .hover(|s| s.bg(color(theme::BORDER_STRONG)))
                .child("Reset to base")
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.reset_all(window, cx)),
                )
                .test_support()
                .into_any_element(),
        ];
        let labels = self
            .doc
            .conflicts()
            .iter()
            .enumerate()
            .map(|(ix, conflict)| {
                let decision = conflict.decision;
                let token = if decision.handled() {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                };
                let row = div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_5))
                    .text_size(size(theme::TEXT_MERGE_ACTION))
                    .child(
                        div()
                            .id(ElementId::Name(format!("merge-label-{ix}").into()))
                            .aria_label(decision.label())
                            .text_color(color(token))
                            .child(decision.label())
                            .test_support(),
                    )
                    .when(decision.handled(), |row| {
                        row.child(separator()).child(
                            link(format!("merge-reset-{ix}"), "Reset to base")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.reset(ix, window, cx)
                                }))
                                .test_support(),
                        )
                    })
                    .into_any_element();
                (ix, row)
            })
            .collect();
        let all_done = remaining == 0;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .relative()
            .child(self.header("Result", detail))
            .child(self.pane_body(Pane::Result, labels))
            .child(
                div()
                    .id("merge-complete")
                    .absolute()
                    .right(size(theme::SPACE_16))
                    .bottom(size(theme::SPACE_14))
                    .h(size(theme::CONTROL_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .cursor_pointer()
                    .font_family(cx.global::<Fonts>().ui.clone())
                    .text_size(size(theme::TEXT_SM))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .shadow_lg()
                    .map(|b| {
                        if all_done {
                            b.bg(color(theme::PRIMARY))
                                .border_color(color(theme::PRIMARY))
                                .text_color(color(theme::PANEL))
                                .child(codicon(
                                    Codicon::Check,
                                    theme::ICON_SIZE_SMALL - 1.,
                                    theme::PANEL,
                                ))
                        } else {
                            b.bg(color(theme::ELEVATED))
                                .border_color(color(theme::BORDER_STRONG))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                        }
                    })
                    .child("Complete Merge")
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.ask_complete(window, cx)
                        }),
                    )
                    .test_support(),
            )
    }

    fn pane_body(&self, pane: Pane, rows: Vec<(usize, AnyElement)>) -> AnyElement {
        let Some(state) = self.pane(pane).cloned() else {
            return div().into_any_element();
        };
        let id = match pane {
            Pane::Incoming => "merge-pane-incoming",
            Pane::Current => "merge-pane-current",
            Pane::Result => "merge-pane-result",
            Pane::Base => "merge-pane-base",
        };
        div()
            .id(id)
            .flex_1()
            .min_h_0()
            .relative()
            .text_size(size(theme::TEXT_MERGE_CODE))
            .flex()
            .children(self.blame_of(pane).map(|blame| {
                div()
                    .id(ElementId::Name(format!("{id}-blame").into()))
                    .w(size(crate::blame_view::GUTTER_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(color(theme::BORDER))
                    .child(crate::blame_view::painted_rows(state.clone(), blame))
                    .test_support()
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(Editor::new(&state).h(relative(1.))),
            )
            .child(Overlay {
                state,
                shared: self.shared.clone(),
                doc: Rc::new(OverlayDoc::of(self, pane)),
                pane,
                rows,
            })
            .test_support()
            .into_any_element()
    }

    /// Complete Merge: at once when all is handled, else after the dialog
    /// (US1.14–15).
    pub fn ask_complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let remaining = self.doc.remaining();
        if remaining == 0 {
            self.complete(cx);
            return;
        }
        let this = cx.entity().downgrade();
        let conflicts = if remaining == 1 {
            "1 conflict has".to_owned()
        } else {
            format!("{remaining} conflicts have")
        };
        crate::dialog::destructive(
            crate::dialog::Destructive {
                title: format!(
                    "Complete the merge of {} with unhandled conflicts?",
                    self.name()
                )
                .into(),
                names: Vec::new(),
                consequence: format!(
                    "{conflicts} no decision yet. The base text is kept there and the file is \
                     staged as resolved."
                )
                .into(),
                confirm: "Complete with Conflicts".into(),
                on_confirm: Rc::new(move |_, cx| {
                    this.update(cx, |this, cx| this.complete(cx)).ok();
                }),
            },
            window,
            cx,
        );
    }
}

/// What the overlay draws for each conflict of one pane.
struct OverlayDoc {
    conflicts: Vec<OverlayConflict>,
    /// This pane's folded lines while collapsed: where each run starts on
    /// the shared rows, and how many lines it hides.
    folds: Vec<(usize, usize)>,
    /// This pane's clean changes while they are shown (US4.3).
    clean: Vec<std::ops::Range<usize>>,
}

struct OverlayConflict {
    decision: Decision,
    focused: bool,
    /// The pane shows this side's lines (Incoming or Current panes).
    side: Option<Side>,
    /// Lines of the Result text in the conflict, for the accepted tint.
    result_lines: usize,
}

impl OverlayDoc {
    fn of(view: &MergeView, pane: Pane) -> Self {
        let (doc, focused) = (&view.doc, view.focused);
        let layout = &view.shared.borrow().layout;
        let folds = if view.collapsed {
            doc.hidden()
                .into_iter()
                .map(|r| r[pane.ix()].start.max(1)..r[pane.ix()].end)
                .filter(|r| !r.is_empty())
                .map(|r| (layout.row_of(pane, r.start), r.len()))
                .collect()
        } else {
            Vec::new()
        };
        let clean = if view.show_clean {
            doc.clean()
                .into_iter()
                .map(|r| r[pane.ix()].clone())
                .filter(|r| !r.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        let side = match pane {
            Pane::Incoming => Some(Side::Incoming),
            Pane::Current => Some(Side::Current),
            _ => None,
        };
        let conflicts = doc
            .conflicts()
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let text = &doc.result()[c.result.clone()];
                OverlayConflict {
                    decision: c.decision,
                    focused: ix == focused,
                    side,
                    result_lines: text.lines().count(),
                }
            })
            .collect();
        Self {
            conflicts,
            folds,
            clean,
        }
    }

    /// The row a shared row is drawn on, once the folds above it are gone.
    fn shown(&self, row: usize) -> usize {
        row - self
            .folds
            .iter()
            .filter(|(start, n)| start + n <= row)
            .map(|(_, n)| n)
            .sum::<usize>()
    }
}

/// Draws the conflict boxes of one pane and the action or label row at the
/// top of each, over the blank rows the editor left for them.
struct Overlay {
    state: Entity<EditorState>,
    shared: Rc<RefCell<Shared>>,
    doc: Rc<OverlayDoc>,
    pane: Pane,
    /// The row content of each conflict, by index.
    rows: Vec<(usize, AnyElement)>,
}

/// A box to paint: its bounds, fill, accepted tint and border.
struct BoxPaint {
    bounds: Bounds<Pixels>,
    fill: Option<Hsla>,
    accepted: Option<Bounds<Pixels>>,
    border: Hsla,
}

impl Element for Overlay {
    type RequestLayoutState = ();
    type PrepaintState = Vec<BoxPaint>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<BoxPaint> {
        let shared = self.shared.borrow();
        let layout = &shared.layout;
        let state = self.state.read(cx);
        let Some(line_height) = state.line_height() else {
            return Vec::new();
        };
        // Any laid-out line anchors the shared rows to the window.
        let top_row = (-state.scroll_y_f64() / f64::from(f32::from(line_height))).max(0.) as usize;
        let anchor = layout.units.iter().find_map(|unit| {
            let lines = &unit.lines[self.pane as usize];
            lines.clone().find_map(|line| {
                if self.doc.shown(layout.row_of(self.pane, line)) + 2 < top_row {
                    return None;
                }
                state
                    .row_bounds(line)
                    .map(|b| (self.doc.shown(layout.row_of(self.pane, line)), b.origin.y))
            })
        });
        let Some((anchor_row, anchor_y)) = anchor else {
            return Vec::new();
        };
        let y_of =
            |row: usize| anchor_y + line_height * (self.doc.shown(row) as f32 - anchor_row as f32);
        let left = state.text_bounds().map_or(bounds.origin.x, |b| b.origin.x)
            + state.line_number_width()
            + px(theme::MERGE_BOX_INSET);
        let right = bounds.origin.x + bounds.size.width - px(theme::MERGE_BOX_RIGHT);
        let mut boxes = Vec::new();
        for lines in &self.doc.clean {
            let top = y_of(layout.row_of(self.pane, lines.start));
            let bottom = y_of(layout.row_of(self.pane, lines.end - 1)) + line_height;
            boxes.push(BoxPaint {
                bounds: Bounds::from_corners(point(left, top), point(right, bottom)),
                fill: Some(hsla(theme::PRIMARY, theme::MERGE_ACCEPTED_ALPHA)),
                accepted: None,
                border: Hsla::transparent_black(),
            });
        }
        let rows = std::mem::take(&mut self.rows);
        let mut kept = Vec::new();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (ix, mut element) in rows {
                let (Some(conflict), Some(span)) =
                    (self.doc.conflicts.get(ix), layout.conflict_rows(ix))
                else {
                    continue;
                };
                let top = y_of(span.start);
                let bottom = y_of(span.end);
                if bottom < bounds.origin.y || top > bounds.origin.y + bounds.size.height {
                    continue;
                }
                let box_bounds = Bounds::from_corners(point(left, top), point(right, bottom));
                let handled = conflict.decision.handled();
                let border = match (handled, conflict.focused) {
                    (false, true) => hsla(theme::WARNING, 1.),
                    (false, false) => hsla(theme::WARNING, theme::MERGE_BORDER_ALPHA),
                    (true, true) => hsla(theme::SUBTLE, 1.),
                    (true, false) => hsla(theme::BORDER_STRONG, 1.),
                };
                let (fill_color, accepted) = match conflict.side {
                    Some(side) if conflict.decision.has(side) => (
                        Some(hsla(theme::SUCCESS, theme::MERGE_ACCEPTED_ALPHA)),
                        None,
                    ),
                    Some(_) if !handled => (
                        Some(hsla(theme::WARNING, theme::MERGE_UNHANDLED_ALPHA)),
                        None,
                    ),
                    Some(_) => (None, None),
                    None if !handled => {
                        (Some(hsla(theme::WARNING, theme::MERGE_RESULT_ALPHA)), None)
                    }
                    None if conflict.decision.accepted() => (
                        None,
                        Some(Bounds::from_corners(
                            point(left, y_of(span.start + 1)),
                            point(right, y_of(span.start + 1 + conflict.result_lines)),
                        )),
                    ),
                    None => (None, None),
                };
                boxes.push(BoxPaint {
                    bounds: box_bounds,
                    fill: fill_color,
                    accepted,
                    border,
                });
                let origin = point(left + px(theme::SPACE_5), top);
                element.prepaint_as_root(
                    origin,
                    gpui_kit::size(
                        AvailableSpace::Definite(right - left),
                        AvailableSpace::Definite(line_height),
                    ),
                    window,
                    cx,
                );
                kept.push((ix, element));
            }
        });
        self.rows = kept;
        boxes
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        boxes: &mut Vec<BoxPaint>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for b in boxes.iter() {
                if let Some(color) = b.fill {
                    window.paint_quad(fill(b.bounds, color));
                }
                if let Some(accepted) = b.accepted {
                    window.paint_quad(fill(
                        accepted,
                        hsla(theme::SUCCESS, theme::MERGE_ACCEPTED_ALPHA),
                    ));
                }
                window.paint_quad(outline(b.bounds, b.border, BorderStyle::Solid));
            }
            for (_, element) in &mut self.rows {
                element.paint(window, cx);
            }
        });
    }
}

/// A merge tab in the tab bar.
pub struct MergeTabInfo {
    pub id: MergeId,
    pub name: String,
    pub dirty: bool,
}

impl crate::Shell {
    pub(crate) fn merge(&self, id: MergeId) -> Option<&Entity<MergeView>> {
        self.merges
            .iter()
            .find(|(m, _)| *m == id)
            .map(|(_, view)| view)
    }

    pub(crate) fn merge_tabs(&self, cx: &App) -> Vec<MergeTabInfo> {
        self.merges
            .iter()
            .map(|(_, m)| {
                let m = m.read(cx);
                MergeTabInfo {
                    id: m.id,
                    name: m.name(),
                    dirty: m.dirty(),
                }
            })
            .collect()
    }

    /// The status bar while a merge tab is active (US1.16): the repository's
    /// conflicted files and "Merging main into agent/refund · mod.rs".
    pub(crate) fn merge_status(&self, cx: &App) -> Option<(usize, String)> {
        let crate::CenterTab::Merge(id) = self.center else {
            return None;
        };
        let merge = self.merge(id)?.read(cx);
        let conflicts = self
            .git
            .read(cx)
            .repos
            .get(merge.repo)
            .and_then(|b| b.status.as_ref())
            .map_or(0, |s| {
                s.changes
                    .iter()
                    .filter(|c| coris_git::group(c) == coris_git::Group::Merge)
                    .count()
            });
        Some((
            conflicts,
            format!("{} \u{b7} {}", merge.operation(), merge.name()),
        ))
    }

    /// Resolve, or a click on a Merge Changes row (R9): selects the file's
    /// tab, or reads the file and opens one.
    pub(crate) fn open_merge(
        &mut self,
        open: crate::git_panel::OpenMerge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((repo, root)) = self
            .git
            .read(cx)
            .repos
            .get(open.repo)
            .map(|b| (b.repo.clone(), b.root.clone()))
        else {
            return;
        };
        if let Some(id) = self
            .merges
            .iter()
            .find(|(_, m)| {
                let m = m.read(cx);
                m.root == root && m.file.path == open.path
            })
            .map(|(id, _)| *id)
        {
            self.select_center(crate::CenterTab::Merge(id), cx);
            return;
        }
        let path = open.path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { repo.merge_file(&path) });
        cx.spawn_in(window, async move |this, cx| {
            let read = task.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok(file) => {
                    let id = MergeId(this.next_merge);
                    this.next_merge += 1;
                    let view = cx.new(|cx| MergeView::new(id, open.repo, root, file, window, cx));
                    cx.subscribe_in(
                        &view,
                        window,
                        |this, view, event: &MergeEvent, window, cx| {
                            this.on_merge_event(view.clone(), event, window, cx)
                        },
                    )
                    .detach();
                    this.merges.push((id, view));
                    this.select_center(crate::CenterTab::Merge(id), cx);
                }
                Err(error) => {
                    use gpui_kit::component::WindowExt as _;
                    window.push_notification(
                        gpui_kit::component::notification::Notification::warning(error.to_string()),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_merge_event(
        &mut self,
        view: Entity<MergeView>,
        event: &MergeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MergeEvent::Stage { repo, path } => {
                let (repo, path) = (*repo, path.clone());
                self.git
                    .update(cx, |git, cx| git.run_stage(repo, path, window, cx));
            }
            MergeEvent::OpenFile(path) => self.open_file(path.clone(), window, cx),
            MergeEvent::AskAgent => {
                let (id, file, prompt) = {
                    let m = view.read(cx);
                    (
                        m.id,
                        m.root.join(&m.file.path),
                        m.doc().agent_prompt(&m.file.path),
                    )
                };
                let asked = self.agents.update(cx, |agents, cx| {
                    agents.resolve_with_agent(&file, prompt, id.0 as u64, cx)
                });
                match asked {
                    Ok(()) => view.update(cx, |m, cx| {
                        m.resolving = true;
                        cx.notify();
                    }),
                    Err(why) => {
                        use gpui_kit::component::WindowExt as _;
                        window.push_notification(
                            gpui_kit::component::notification::Notification::warning(why),
                            cx,
                        );
                    }
                }
            }
            MergeEvent::SplitRight => {
                let tab = crate::CenterTab::Merge(view.read(cx).id);
                self.split_tab(tab, coris_workspace::groups::Side::Right, window, cx);
            }
            MergeEvent::CloseTabs { saved_only } => {
                let tab = crate::CenterTab::Merge(view.read(cx).id);
                self.close_group_tabs(self.groups.owner(&tab), *saved_only, window, cx);
            }
            MergeEvent::ReadBlame => self.read_merge_blame(view, cx),
            MergeEvent::LineCommit { side, line } => {
                let Some((source, at, path, repo)) = self.merge_side(&view, *side, cx) else {
                    return;
                };
                let line = *line;
                cx.spawn_in(window, async move |this, cx| {
                    let found = cx
                        .background_executor()
                        .spawn(async move { source.line_commit(&path, &at, line) })
                        .await;
                    this.update_in(cx, |this, window, cx| match found {
                        Ok(Some(id)) => {
                            this.open_graph(repo, cx);
                            let name = id.0.chars().take(7).collect();
                            this.graph_reveal(id, name, window, cx);
                        }
                        Ok(None) => {}
                        Err(e) => {
                            use gpui_kit::component::WindowExt as _;
                            window.push_notification(
                                gpui_kit::component::notification::Notification::warning(
                                    e.to_string(),
                                ),
                                cx,
                            );
                        }
                    })
                    .ok();
                })
                .detach();
            }
            MergeEvent::PreviousRevision(side) => {
                let Some((source, at, path, repo)) = self.merge_side(&view, *side, cx) else {
                    return;
                };
                let Some(root) = self.git.read(cx).repos.get(repo).map(|b| b.root.clone()) else {
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let read = source.clone();
                    let rel = path.clone();
                    let found = cx
                        .background_executor()
                        .spawn(async move { read.last_change(&rel, &at) })
                        .await;
                    this.update(cx, |this, cx| {
                        if let Ok(Some(id)) = found {
                            let key = crate::diff_view::DiffKey::CommitFile { root, id, path };
                            let tab = this
                                .diffs
                                .update(cx, |diffs, cx| diffs.open(key, source, cx));
                            this.select_center(crate::CenterTab::Diff(tab), cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            MergeEvent::StopAgent => {
                let tag = view.read(cx).id.0 as u64;
                self.agents
                    .update(cx, |agents, cx| agents.cancel_resolve(tag, cx));
            }
            MergeEvent::Compare(side) => {
                let Some(repo) = self.git.read(cx).repos.get(view.read(cx).repo) else {
                    return;
                };
                let (source, root) = (repo.repo.clone(), repo.root.clone());
                let m = view.read(cx);
                let key = crate::diff_view::DiffKey::Compare {
                    root,
                    path: m.file.path.clone(),
                    side: *side,
                    base: m.doc().base().to_owned(),
                    other: match side {
                        Side::Incoming => m.doc().incoming(),
                        Side::Current => m.doc().current(),
                    }
                    .to_owned(),
                };
                let tab = self
                    .diffs
                    .update(cx, |diffs, cx| diffs.open(key, source, cx));
                self.select_center(crate::CenterTab::Diff(tab), cx);
            }
            MergeEvent::Failed(message) => {
                use gpui_kit::component::WindowExt as _;
                window.push_notification(
                    gpui_kit::component::notification::Notification::error(message.clone()),
                    cx,
                );
                view.update(cx, |view, _| view.completing = false);
            }
        }
    }

    /// A side of a merge tab: its repository, commit and path.
    fn merge_side(
        &self,
        view: &Entity<MergeView>,
        side: Side,
        cx: &App,
    ) -> Option<(
        Arc<dyn coris_git::Repository>,
        coris_git::CommitId,
        PathBuf,
        RepoId,
    )> {
        let m = view.read(cx);
        let at = match side {
            Side::Incoming => m.file.incoming_id.clone(),
            Side::Current => m.file.current_id.clone(),
        }?;
        let source = self.git.read(cx).repos.get(m.repo)?.repo.clone();
        Some((source, at, m.file.path.clone(), m.repo))
    }

    /// Toggle File Blame: each side's blame at its own commit (US6.6).
    fn read_merge_blame(&mut self, view: Entity<MergeView>, cx: &mut Context<Self>) {
        let sides = [Side::Incoming, Side::Current].map(|s| self.merge_side(&view, s, cx));
        cx.spawn(async move |_, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    sides.map(|side| {
                        side.and_then(|(source, at, path, _)| source.blame_at(&path, &at).ok())
                            .map(Arc::new)
                    })
                })
                .await;
            view.update(cx, |m, cx| {
                if m.blame.is_some() {
                    m.blame = Some(read);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Close All or Close Saved from a merge tab's menu (US6.4): the group's
    /// file and merge tabs, asking about changed ones first.
    fn close_group_tabs(
        &mut self,
        group: usize,
        saved_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let docs: Vec<crate::editor::DocId> = {
            let editors = self.editors.read(cx);
            editors
                .docs()
                .iter()
                .filter(|d| self.group_owns(group, crate::CenterTab::File(d.id)))
                .filter(|d| {
                    if saved_only {
                        !editors.is_modified(d.id)
                    } else {
                        !d.pinned
                    }
                })
                .map(|d| d.id)
                .collect()
        };
        let merges: Vec<MergeId> = self
            .merge_tabs(cx)
            .into_iter()
            .filter(|m| self.group_owns(group, crate::CenterTab::Merge(m.id)))
            .filter(|m| !saved_only || !m.dirty)
            .map(|m| m.id)
            .collect();
        self.resolve_unsaved(
            docs.clone(),
            Rc::new(move |this, window, cx| {
                for doc in &docs {
                    this.close_doc(*doc, cx);
                }
                this.request_close_merges(merges.clone(), window, cx);
            }),
            window,
            cx,
        );
    }

    /// The session's agent answered for the merge tab `tag` (US5.2, US5.4).
    pub(crate) fn merge_resolved(
        &mut self,
        tag: u64,
        reply: &Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        use gpui_kit::component::notification::Notification;
        let Some(view) = self.merge(MergeId(tag as usize)).cloned() else {
            return;
        };
        let notice = match reply {
            Ok(text) => match view.update(cx, |m, cx| m.apply_agent_reply(text, window, cx)) {
                0 => None,
                1 => Some("The agent left 1 conflict unanswered.".to_owned()),
                n => Some(format!("The agent left {n} conflicts unanswered.")),
            },
            Err(why) => {
                view.update(cx, |m, cx| {
                    m.resolving = false;
                    cx.notify();
                });
                Some(why.clone())
            }
        };
        if let Some(notice) = notice {
            window.push_notification(Notification::warning(notice), cx);
        }
    }

    /// After a status read: a completed file closes its tab; one that left
    /// the conflicted state elsewhere says so (Edge Cases).
    pub(crate) fn merges_status_changed(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        let conflicted: Option<Vec<PathBuf>> = self.git.read(cx).repos.get(repo).and_then(|b| {
            b.status.as_ref().map(|s| {
                s.changes
                    .iter()
                    .filter(|c| c.kind == coris_git::ChangeKind::Conflicted)
                    .map(|c| c.path.clone())
                    .collect()
            })
        });
        let Some(conflicted) = conflicted else {
            return;
        };
        let mut done = Vec::new();
        for (_, merge) in &self.merges {
            merge.update(cx, |m, cx| {
                if m.repo != repo {
                    return;
                }
                // A refresh may land between the write and the stage, so
                // `completing` stays until the file leaves the conflicts.
                let still = conflicted.contains(&m.file.path);
                if m.completing && !still {
                    done.push(m.id);
                } else {
                    m.stale = !still;
                }
                cx.notify();
            });
        }
        for id in done {
            self.close_merge(id, cx);
        }
    }

    pub(crate) fn close_merge(&mut self, id: MergeId, cx: &mut Context<Self>) {
        let was_active = self.center == crate::CenterTab::Merge(id);
        self.merges.retain(|(m, _)| *m != id);
        if was_active {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// Closes the merge tabs in turn, asking first about each one with
    /// changes (US2.1–2.4).
    pub(crate) fn request_close_merges(
        &mut self,
        mut ids: Vec<MergeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let id = ids.remove(0);
        let Some(merge) = self.merge(id).cloned() else {
            return self.request_close_merges(ids, window, cx);
        };
        let (dirty, name, remaining) = {
            let m = merge.read(cx);
            (m.dirty(), m.name(), m.doc().remaining())
        };
        if !dirty || !self.editor_settings().confirm_close_unsaved {
            self.close_merge(id, cx);
            return self.request_close_merges(ids, window, cx);
        }
        let this = cx.entity().downgrade();
        let (discard, rest) = (this.clone(), ids.clone());
        let body = if remaining > 0 {
            "The file contains unhandled conflicts. Your changes will be lost if you don\u{2019}t \
             save them."
        } else {
            "Your changes will be lost if you don\u{2019}t save them."
        };
        crate::dialog::save_changes(
            crate::dialog::SaveChanges {
                title: format!("Do you want to save the changes you made to {name}?").into(),
                body: body.into(),
                save: if remaining > 0 {
                    "Save with Conflicts".into()
                } else {
                    "Save".into()
                },
                on_save: Rc::new(move |window, cx| {
                    let saved = merge.update(cx, |m, cx| m.save(cx));
                    if saved {
                        let ids = ids.clone();
                        this.update(cx, |shell, cx| {
                            shell.close_merge(id, cx);
                            shell.request_close_merges(ids, window, cx);
                        })
                        .ok();
                    }
                }),
                on_discard: Rc::new(move |window, cx| {
                    let ids = rest.clone();
                    discard
                        .update(cx, |shell, cx| {
                            shell.close_merge(id, cx);
                            shell.request_close_merges(ids, window, cx);
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::process::Command;

    use coris_workspace::Workspace;
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle};

    use super::*;
    use crate::git_panel::OpenMerge;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::Boot;
    use crate::tests::open_boot;
    use crate::{CenterTab, Shell};

    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=Coris",
                "-c",
                "user.email=coris@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("git runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    pub(crate) const BASE: &str =
        "fn a() {}\n\nfn b() { 1 }\n\nfn c() {}\n\nfn e() {}\n\nfn d() {}\n";

    /// A repository stopped in `git merge main` with two conflicts in
    /// `src/mod.rs`, opened and trusted.
    pub(crate) struct Opened {
        pub window: WindowHandle<Root>,
        pub shell: Entity<Shell>,
        pub root: PathBuf,
        _dir: tempfile::TempDir,
    }

    pub(crate) fn conflicted(cx: &mut TestAppContext) -> Opened {
        conflicted_with(
            cx,
            BASE,
            &BASE
                .replace("{ 1 }", "{ 2 }")
                .replace("d() {}", "d() { refund() }"),
            &BASE
                .replace("{ 1 }", "{ 3 }")
                .replace("d() {}", "d() { charge() }"),
        )
    }

    /// Makes `root` a repository stopped in `git merge main` on
    /// `src/mod.rs`: `base`, then `current` on `agent/refund` and `incoming`
    /// on `main`.
    pub(crate) fn stop_in_a_merge(root: &Path, base: &str, current: &str, incoming: &str) {
        std::fs::create_dir_all(root.join("src")).unwrap();
        let file = root.join("src/mod.rs");
        git(root, &["init", "-q"]);
        std::fs::write(&file, base).unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "base"]);
        git(root, &["switch", "-qc", "agent/refund"]);
        std::fs::write(&file, current).unwrap();
        git(root, &["commit", "-qam", "refund"]);
        git(root, &["switch", "-q", "main"]);
        std::fs::write(&file, incoming).unwrap();
        git(root, &["commit", "-qam", "charge"]);
        git(root, &["switch", "-q", "agent/refund"]);
        git(root, &["merge", "main"]);
    }

    /// `src/mod.rs` from `base`, changed to `current` on `agent/refund` and
    /// to `incoming` on `main`, stopped in `git merge main`.
    pub(crate) fn conflicted_with(
        cx: &mut TestAppContext,
        base: &str,
        current: &str,
        incoming: &str,
    ) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("proj");
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        stop_in_a_merge(&root, base, current, incoming);
        let boot = Boot::for_test(Workspace::single(root.clone()), &dir.path().join("user"));
        boot.state.set_trusted(&root, true).unwrap();
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        Opened {
            window,
            shell,
            root,
            _dir: dir,
        }
    }

    /// Resolve on `src/mod.rs`, as the git panel sends it.
    pub(crate) fn resolve(cx: &mut TestAppContext, o: &Opened) {
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_merge(
                    OpenMerge {
                        repo: 0,
                        path: "src/mod.rs".into(),
                    },
                    window,
                    cx,
                )
            })
        })
        .unwrap();
        cx.run_until_parked();
    }

    pub(crate) fn merge_of(cx: &mut TestAppContext, o: &Opened) -> Entity<MergeView> {
        cx.update(|cx| o.shell.read(cx).merges[0].1.clone())
    }

    #[gpui_kit::test]
    fn resolve_opens_the_tab_with_its_names_and_conflicts(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        let center = cx.update(|cx| o.shell.read(cx).center);
        assert_eq!(center, CenterTab::Merge(MergeId(0)));
        assert!(present(cx, o.window, "center-tab-merge-0"));
        assert!(present(cx, o.window, "merge-pane-incoming"));
        assert!(present(cx, o.window, "merge-pane-current"));
        assert!(present(cx, o.window, "merge-pane-result"));
        assert!(present(cx, o.window, "merge-border-0"));
        assert!(present(cx, o.window, "merge-border-1"));
        // No session works in the folder: the agent button says why (US5.3).
        assert_eq!(
            label(cx, o.window, "merge-toolbar-agent"),
            "No agent session works in this folder"
        );
        assert_eq!(
            label(cx, o.window, "merge-remaining"),
            "2 Conflicts Remaining"
        );
        let operation = with(cx, o.window, |window, _| {
            window.find("merge-operation".to_owned()).bounds()
        });
        assert!(operation.size.width > px(0.));
        // The action rows sit on the blank rows the panes left for them.
        assert!(present(cx, o.window, "merge-accept-incoming-0"));
        assert!(present(cx, o.window, "merge-accept-current-1"));
        assert_eq!(label(cx, o.window, "merge-label-0"), "No Changes Accepted");
        assert_eq!(label(cx, o.window, "status-conflicts"), "1 conflict");
        assert_eq!(
            label(cx, o.window, "status-merging"),
            "Merging main into agent/refund \u{b7} mod.rs"
        );
        // Resolve again selects the same tab.
        resolve(cx, &o);
        assert_eq!(cx.update(|cx| o.shell.read(cx).merges.len()), 1);
    }

    #[gpui_kit::test]
    fn accepting_ignoring_and_undo_follow_the_scenarios(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-0");
        assert_eq!(label(cx, o.window, "merge-label-0"), "Incoming Accepted");
        assert_eq!(
            label(cx, o.window, "merge-remaining"),
            "1 Conflict Remaining"
        );
        let merge = merge_of(cx, &o);
        let result = cx.update(|cx| merge.read(cx).doc().result().to_owned());
        assert!(result.contains("{ 3 }"));
        // The Result editor shows the model's text.
        let shown = cx.update(|cx| {
            merge
                .read(cx)
                .pane(Pane::Result)
                .unwrap()
                .read(cx)
                .value()
                .to_string()
        });
        assert_eq!(shown, result);
        click(cx, o.window, "merge-ignore-current-1");
        assert_eq!(
            label(cx, o.window, "merge-label-1"),
            "Ignored \u{b7} base kept"
        );
        assert_eq!(
            label(cx, o.window, "merge-remaining"),
            "All conflicts handled"
        );
        assert!(cx.update(|cx| merge.read(cx).dirty()));
        click(cx, o.window, "merge-reset-1");
        assert_eq!(label(cx, o.window, "merge-label-1"), "No Changes Accepted");
        cx.update_window(o.window.into(), |_, window, cx| {
            merge.update(cx, |m, cx| m.undo(window, cx))
        })
        .unwrap();
        assert_eq!(
            label(cx, o.window, "merge-label-1"),
            "Ignored \u{b7} base kept"
        );
        click(cx, o.window, "merge-reset-all");
        assert_eq!(
            label(cx, o.window, "merge-remaining"),
            "2 Conflicts Remaining"
        );
        assert!(!cx.update(|cx| merge.read(cx).dirty()));
    }

    #[gpui_kit::test]
    fn removing_and_typing_in_the_result(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-current-0");
        // Both sides changed the same line: the other side replaces it.
        click(cx, o.window, "merge-accept-incoming-0");
        assert_eq!(label(cx, o.window, "merge-label-0"), "Incoming Accepted");
        // A second click on an accepted side removes it.
        click(cx, o.window, "merge-accept-incoming-0");
        assert_eq!(label(cx, o.window, "merge-label-0"), "No Changes Accepted");
        click(cx, o.window, "merge-accept-incoming-0");
        let merge = merge_of(cx, &o);
        let state = cx.update(|cx| merge.read(cx).pane(Pane::Result).unwrap().clone());
        let at = cx.update(|cx| merge.read(cx).doc().result().find("{ 3 }").unwrap());
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |state, cx| {
                state.set_selected_range(at + 2..at + 3, cx);
                state.replace("4", window, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "merge-label-0"), "Manually Edited");
        assert!(cx.update(|cx| merge.read(cx).doc().result().contains("{ 4 }")));
        // Typing outside a conflict leaves the labels alone.
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.replace("// x\n", window, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "merge-label-1"), "No Changes Accepted");
        assert!(cx.update(|cx| merge.read(cx).doc().result().starts_with("// x\n")));
    }

    fn unmerged(o: &Opened) -> String {
        git(&o.root, &["diff", "--name-only", "--diff-filter=U"])
    }

    #[gpui_kit::test]
    fn closing_a_changed_merge_asks_and_each_answer_acts(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        let before = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-0");
        // Cancel keeps the tab and its decisions.
        click(cx, o.window, "close-merge-0");
        assert!(present(cx, o.window, "dialog"));
        assert_eq!(label(cx, o.window, "dialog-confirm"), "Save with Conflicts");
        click(cx, o.window, "dialog-cancel");
        assert_eq!(label(cx, o.window, "merge-label-0"), "Incoming Accepted");
        // Don't Save closes it and writes nothing.
        click(cx, o.window, "close-merge-0");
        click(cx, o.window, "dialog-discard");
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
        let after = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        assert_eq!(after, before);
        // Save with Conflicts writes the decision and the markers left,
        // without staging.
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-1");
        click(cx, o.window, "close-merge-1");
        click(cx, o.window, "dialog-confirm");
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
        let saved = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        assert!(saved.contains("charge()") && !saved.contains("refund()"));
        assert!(saved.contains("<<<<<<< agent/refund") && saved.contains(">>>>>>> main"));
        assert_eq!(unmerged(&o).trim(), "src/mod.rs");
        // Reopening shows the earlier decision as Manually Edited, unchanged.
        resolve(cx, &o);
        assert_eq!(label(cx, o.window, "merge-label-0"), "No Changes Accepted");
        assert_eq!(label(cx, o.window, "merge-label-1"), "Manually Edited");
        assert_eq!(
            label(cx, o.window, "merge-remaining"),
            "1 Conflict Remaining"
        );
        let merge = merge_of(cx, &o);
        assert!(!cx.update(|cx| merge.read(cx).dirty()));
    }

    #[gpui_kit::test]
    fn save_writes_without_staging(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-0");
        click(cx, o.window, "merge-accept-current-1");
        let merge = merge_of(cx, &o);
        assert!(cx.update(|cx| merge.read(cx).dirty()));
        with(cx, o.window, |w, cx| w.press(crate::editing::SAVE_KEY, cx));
        cx.run_until_parked();
        assert!(!cx.update(|cx| merge.read(cx).dirty()));
        let saved = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        assert!(saved.contains("{ 3 }") && saved.contains("refund()"));
        assert!(!saved.contains("<<<<<<<"));
        assert_eq!(unmerged(&o).trim(), "src/mod.rs");
        // Nothing left to ask about: close goes straight away.
        click(cx, o.window, "close-merge-0");
        assert!(!present(cx, o.window, "dialog"));
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
    }

    #[gpui_kit::test]
    fn a_file_resolved_elsewhere_marks_the_tab_stale(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        assert!(!present(cx, o.window, "merge-stale"));
        git(&o.root, &["checkout", "--theirs", "src/mod.rs"]);
        git(&o.root, &["add", "src/mod.rs"]);
        cx.update_window(o.window.into(), |_, window, cx| {
            let git = o.shell.read(cx).git.clone();
            git.update(cx, |git, cx| git.reload_all_status(window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert!(present(cx, o.window, "merge-stale"));
        assert!(cx.update(|cx| !o.shell.read(cx).merges.is_empty()));
    }

    #[gpui_kit::test]
    fn close_saved_takes_the_unchanged_merge_tabs(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        let path = o.root.join("src/mod.rs");
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| s.open_file(path, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        let doc = cx.update(|cx| o.shell.read(cx).active_doc().unwrap());
        let tab = format!("center-tab-file-{}", doc.0);
        with(cx, o.window, |w, cx| w.right_click(tab.clone(), cx));
        cx.run_until_parked();
        click(cx, o.window, "tab-menu-close-saved");
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
        assert!(!present(cx, o.window, &tab));
    }

    /// Sixty lines with conflicts on lines 10 and 50.
    fn long(cx: &mut TestAppContext) -> Opened {
        let text = |side: &str| -> String {
            (0..60)
                .map(|i| match i {
                    10 | 50 if !side.is_empty() => format!("{side}{i}\n"),
                    _ => format!("l{i}\n"),
                })
                .collect()
        };
        conflicted_with(cx, &text(""), &text("C"), &text("I"))
    }

    #[gpui_kit::test]
    fn next_and_previous_conflict_wrap_and_scroll_every_pane(cx: &mut TestAppContext) {
        let o = long(cx);
        resolve(cx, &o);
        let merge = merge_of(cx, &o);
        let focused = |cx: &mut TestAppContext| cx.update(|cx| merge.read(cx).focused);
        let scrolls = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                merge
                    .read(cx)
                    .panes
                    .iter()
                    .map(|p| p.state.read(cx).scroll_y_f64())
                    .collect::<Vec<_>>()
            })
        };
        click(cx, o.window, "merge-toolbar-next");
        assert_eq!(focused(cx), 1);
        let at = scrolls(cx);
        assert!(at[0] < 0. && at.iter().all(|y| *y == at[0]), "{at:?}");
        click(cx, o.window, "merge-toolbar-next");
        assert_eq!(focused(cx), 0);
        click(cx, o.window, "merge-toolbar-prev");
        assert_eq!(focused(cx), 1);
    }

    #[gpui_kit::test]
    fn scrolling_one_pane_moves_the_others_and_settles(cx: &mut TestAppContext) {
        let o = long(cx);
        resolve(cx, &o);
        let merge = merge_of(cx, &o);
        let panes = cx.update(|cx| {
            merge
                .read(cx)
                .panes
                .iter()
                .map(|p| p.state.clone())
                .collect::<Vec<_>>()
        });
        let scrolls = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                panes
                    .iter()
                    .map(|p| p.read(cx).scroll_y_f64())
                    .collect::<Vec<_>>()
            })
        };
        // An immediate scroll, as the wheel does: the others follow and
        // nothing bounces it back.
        let first = panes[0].clone();
        cx.update(|cx| first.update(cx, |state, cx| state.scroll_by_y_f64(-400., cx)));
        cx.run_until_parked();
        assert!(scrolls(cx).iter().all(|y| *y == -400.), "{:?}", scrolls(cx));
        // A pane that follows and then repaints does not pull the leader.
        cx.update(|cx| first.update(cx, |state, cx| state.scroll_by_y_f64(-100., cx)));
        let second = panes[1].clone();
        cx.update(|cx| second.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert!(scrolls(cx).iter().all(|y| *y == -500.), "{:?}", scrolls(cx));
    }

    /// ⌘W closes the merge tab even when a file it covers kept the focus.
    #[gpui_kit::test]
    fn close_tab_closes_a_merge_opened_over_a_focused_file(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        let (shell, path) = (o.shell.clone(), o.root.join("src/mod.rs"));
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
        resolve(cx, &o);
        cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
    }

    #[gpui_kit::test]
    fn collapsing_folds_every_pane_and_a_hidden_row_unfolds(cx: &mut TestAppContext) {
        let o = long(cx);
        resolve(cx, &o);
        let merge = merge_of(cx, &o);
        click(cx, o.window, "merge-toolbar-collapse");
        assert!(cx.update(|cx| merge.read(cx).collapsed));
        // Lines 14 to 46 fold behind line 13 in every pane.
        let rows = with(cx, o.window, |w, _| {
            w.find_all("merge-hidden-13")
                .iter()
                .map(|r| r.label().map(str::to_owned))
                .collect::<Vec<_>>()
        });
        assert_eq!(rows, vec![Some("33 hidden lines".to_owned()); 3]);
        let hidden = cx.update(|cx| {
            merge
                .read(cx)
                .panes
                .iter()
                .map(|p| p.state.read(cx).row_bounds(20).is_none())
                .collect::<Vec<_>>()
        });
        assert_eq!(hidden, [true; 3]);
        with(cx, o.window, |w, cx| {
            w.within("merge-pane-result").click("merge-hidden-13", cx)
        });
        cx.run_until_parked();
        assert!(!cx.update(|cx| merge.read(cx).collapsed));
        let rows = with(cx, o.window, |w, _| w.find_all("merge-hidden-13").len());
        assert_eq!(rows, 0);
    }

    #[gpui_kit::test]
    fn open_file_opens_the_working_file_in_a_tab(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-toolbar-open-file");
        cx.run_until_parked();
        let path = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.active_doc()?;
            shell.editors.read(cx).doc(doc).map(|d| d.path.clone())
        });
        assert_eq!(path, Some(o.root.join("src/mod.rs")));
    }

    #[gpui_kit::test]
    fn accept_all_keeps_the_other_sides_lone_decisions(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-current-0");
        click(cx, o.window, "merge-accept-all-incoming");
        assert_eq!(label(cx, o.window, "merge-label-0"), "Current Accepted");
        assert_eq!(label(cx, o.window, "merge-label-1"), "Incoming Accepted");
    }

    #[gpui_kit::test]
    fn compare_with_base_opens_a_diff_tab(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-compare-incoming");
        let label = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let CenterTab::Diff(id) = shell.center else {
                return None;
            };
            shell.diffs.read(cx).tab(id).map(|t| t.label())
        });
        assert_eq!(label.as_deref(), Some("mod.rs (Base \u{2194} Incoming)"));
        // The merge tab stays open beside it.
        assert!(present(cx, o.window, "center-tab-merge-0"));
    }

    fn left(cx: &mut TestAppContext, o: &Opened, id: &str) -> f32 {
        let id = id.to_owned();
        with(cx, o.window, |w, _| f32::from(w.find(id).bounds().origin.x))
    }

    fn top(cx: &mut TestAppContext, o: &Opened, id: &str) -> f32 {
        let id = id.to_owned();
        with(cx, o.window, |w, _| f32::from(w.find(id).bounds().origin.y))
    }

    fn more(cx: &mut TestAppContext, o: &Opened, item: &str) {
        click(cx, o.window, "merge-toolbar-more");
        assert!(present(cx, o.window, "merge-menu"));
        click(cx, o.window, item);
        assert!(!present(cx, o.window, "merge-menu"));
    }

    #[gpui_kit::test]
    fn layouts_and_the_base_pane_follow_the_menu(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        // Mixed: Incoming and Current over the Result.
        assert!(top(cx, &o, "merge-pane-result") > top(cx, &o, "merge-pane-incoming"));
        more(cx, &o, "merge-menu-column");
        let x = |cx: &mut TestAppContext, id| left(cx, &o, id);
        assert!(x(cx, "merge-pane-incoming") < x(cx, "merge-pane-result"));
        assert!(x(cx, "merge-pane-result") < x(cx, "merge-pane-current"));
        // Base in the center sits between Incoming and the Result.
        more(cx, &o, "merge-menu-base-center");
        assert!(x(cx, "merge-pane-incoming") < x(cx, "merge-pane-base"));
        assert!(x(cx, "merge-pane-base") < x(cx, "merge-pane-result"));
        // Base on top sits above the others; picked again, it hides.
        more(cx, &o, "merge-menu-mixed");
        more(cx, &o, "merge-menu-base-top");
        assert!(top(cx, &o, "merge-pane-base") < top(cx, &o, "merge-pane-incoming"));
        more(cx, &o, "merge-menu-base-top");
        assert!(!present(cx, o.window, "merge-pane-base"));
        more(cx, &o, "merge-menu-non-conflicting");
        let merge = merge_of(cx, &o);
        assert!(cx.update(|cx| merge.read(cx).show_clean));
        // Split Editor Right moves the tab into a new group on the right.
        more(cx, &o, "merge-menu-split-right");
        assert_eq!(cx.update(|cx| o.shell.read(cx).groups.len()), 2);
        assert!(present(cx, o.window, "center-tab-merge-0"));
    }

    #[gpui_kit::test]
    fn blame_history_and_close_all_from_the_toolbar(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-toolbar-annotations");
        assert!(present(cx, o.window, "merge-menu-heatmap"));
        click(cx, o.window, "merge-menu-blame");
        let merge = merge_of(cx, &o);
        crate::agent_sessions::window_tests::wait_until(cx, "the blame", |cx| {
            cx.update(|cx| {
                merge
                    .read(cx)
                    .blame
                    .as_ref()
                    .is_some_and(|b| b.iter().all(Option::is_some))
            })
        });
        assert!(present(cx, o.window, "merge-pane-incoming-blame"));
        assert!(present(cx, o.window, "merge-pane-current-blame"));
        // The line under the caret: Current's first line, from the base commit.
        click(cx, o.window, "merge-toolbar-line-commit");
        crate::agent_sessions::window_tests::wait_until(cx, "the graph", |cx| {
            cx.update(|cx| o.shell.read(cx).center == CenterTab::Graph)
        });
        resolve(cx, &o);
        click(cx, o.window, "merge-toolbar-prev-revision");
        crate::agent_sessions::window_tests::wait_until(cx, "the diff tab", |cx| {
            cx.update(|cx| matches!(o.shell.read(cx).center, CenterTab::Diff(_)))
        });
        resolve(cx, &o);
        more(cx, &o, "merge-menu-close-all");
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
    }

    #[gpui_kit::test]
    fn complete_merge_writes_stages_and_closes_the_tab(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-0");
        click(cx, o.window, "merge-accept-current-1");
        click(cx, o.window, "merge-complete");
        cx.run_until_parked();
        let text = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        assert!(text.contains("{ 3 }") && text.contains("refund()"));
        assert!(!text.contains("<<<<<<<"));
        let unmerged = git(&o.root, &["diff", "--name-only", "--diff-filter=U"]);
        assert!(unmerged.trim().is_empty(), "{unmerged}");
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
        assert!(!present(cx, o.window, "center-tab-merge-0"));
    }

    #[gpui_kit::test]
    fn completing_with_unhandled_conflicts_asks_first(cx: &mut TestAppContext) {
        let o = conflicted(cx);
        resolve(cx, &o);
        click(cx, o.window, "merge-accept-incoming-0");
        click(cx, o.window, "merge-complete");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert!(cx.update(|cx| !o.shell.read(cx).merges.is_empty()));
        click(cx, o.window, "merge-complete");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        let text = std::fs::read_to_string(o.root.join("src/mod.rs")).unwrap();
        // The base text where nothing was decided.
        assert!(text.contains("fn d() {}"));
        assert!(cx.update(|cx| o.shell.read(cx).merges.is_empty()));
    }
}
