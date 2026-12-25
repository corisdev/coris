//! Quick Fix and Refactor (`specs/075-lsp-code-edits` US1): the menu at the
//! cursor, the light bulb beside the line, and the hover card with the
//! problems and the docs under the mouse. What servers offer and in which order is decided in
//! `coris_lsp::actions`.

use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use coris_lsp::ServerKey;
use coris_lsp::actions::{Action, Group, merge};
use coris_lsp::change::ChangeError;
use coris_lsp::diagnostics::{Diagnostic, Severity};
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};
use gpui_kit::base::POPUP_PRIORITY;
use gpui_kit::base::actions::SelectDown;
use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, AsyncWindowContext, Bounds, Context, DismissEvent, Entity,
    Focusable as _, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Point, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement,
    Styled as _, StyledText, Subscription, Task, TestSupportExt as _, Window, anchored, canvas,
    deferred, div, point, px, rems,
};

use crate::changing::{Kind, run_command};
use crate::diff_view::DiffId;
use crate::editor::DocId;
use crate::icons::{Codicon, codicon};
use crate::lsp::word_at;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

gpui_kit::actions!(editor, [QuickFix, Refactor]);

/// How long the cursor rests before the light bulb asks.
const REST: Duration = Duration::from_millis(300);
/// How long the menu waits for the other servers once one has answered.
const OTHERS: Duration = Duration::from_millis(500);
/// How long the mouse may be off a problem and its card before that closes.
const LEAVE: Duration = Duration::from_millis(250);
/// The entry that puts the line's problems in the message box (`078` US4).
const ASK_AGENT: &str = "Ask the agent to fix this";
/// The space kept between a popup and the window's edges.
const EDGE: Pixels = px(8.);

#[derive(Default)]
pub(crate) struct CodeActions {
    menu: Option<Menu>,
    /// Where the light bulb was last asked for.
    rests: Option<Rest>,
    asking: Option<Task<()>>,
    /// The line at `rests` has a fix.
    bulb: bool,
    note: Option<Note>,
    card: Option<Card>,
}

struct Menu {
    doc: DocId,
    at: Point<Pixels>,
    popup: Entity<PopupMenu>,
    /// The first entry was selected.
    ready: bool,
    _closed: Subscription,
}

/// The cursor on a line with a problem. Another one, or an edit, takes the
/// light bulb away.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Rest {
    doc: DocId,
    version: Option<i32>,
    problems: u64,
    line: usize,
}

/// A line at the cursor, gone at the next key or press.
struct Note {
    at: NoteAt,
    text: SharedString,
}

enum NoteAt {
    /// A byte of an open file.
    File(DocId, usize),
    /// The place clicked in a diff (`078`).
    Diff(DiffId),
}

/// The note `text`, from where it is put down. The font of what it is over
/// is `font` high.
pub(crate) fn note_below(text: SharedString, font: f32) -> AnyElement {
    let popup = anchored()
        .snap_to_window_with_margin(EDGE)
        .child(note_card(text, font));
    deferred(popup)
        .with_priority(POPUP_PRIORITY)
        .into_any_element()
}

fn note_card(text: SharedString, font: f32) -> impl IntoElement {
    div()
        .id("code-note")
        .role(Role::Status)
        .aria_label(text.clone())
        .px(size(theme::SPACE_10))
        .py(size(theme::SPACE_4))
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .text_size(px(font))
        .text_color(color(theme::FOREGROUND))
        .child(text)
        .test_support()
}

/// The problems and the docs under the mouse. Without either it waits for the
/// server, and is not shown.
struct Card {
    doc: DocId,
    /// Where the mouse rested, and the problem or the word it rested on.
    offset: usize,
    range: Range<usize>,
    problems: Vec<Diagnostic>,
    /// The server's own text on the place, as Markdown.
    docs: String,
    fixable: bool,
    hovered: bool,
    leaving: Option<Task<()>>,
    _asking: Task<()>,
}

/// What a server offers, or why it did not say.
type Answer = Result<Vec<Action>, String>;

/// What the servers offer together.
#[derive(Debug, Default, PartialEq)]
struct Offered {
    entries: Vec<Action>,
    /// Who had not answered when the others were shown.
    late: Vec<String>,
    /// Why there may be nothing.
    failed: Option<String>,
}

/// Takes the servers' answers, given in serving order. The first with an
/// entry gives the others [`OTHERS`] more (R7).
async fn collect<F: Future<Output = Answer>>(
    asked: Vec<(ServerKey, F)>,
    cx: &AsyncWindowContext,
) -> Offered {
    let names: Vec<String> = asked.iter().map(|(key, _)| key.server.clone()).collect();
    let mut answers: Vec<Option<Vec<Action>>> = names.iter().map(|_| None).collect();
    let mut waiting: FuturesUnordered<_> = asked
        .into_iter()
        .enumerate()
        .map(|(ix, (_, answer))| async move { (ix, answer.await) })
        .collect();
    let mut failed = None;
    let mut enough = futures::future::pending().left_future().fuse();
    while !waiting.is_empty() {
        futures::select_biased! {
            answer = waiting.next() => {
                let Some((ix, answer)) = answer else { break };
                let entries = answer.unwrap_or_else(|reason| {
                    failed = Some(reason);
                    Vec::new()
                });
                if !entries.is_empty() && answers.iter().flatten().all(Vec::is_empty) {
                    let timer = cx.background_executor().timer(OTHERS);
                    enough = timer.right_future().fuse();
                }
                answers[ix] = Some(entries);
            }
            _ = enough => break,
        }
    }
    let late = names.into_iter().zip(&answers);
    Offered {
        late: late.filter(|(_, a)| a.is_none()).map(|(n, _)| n).collect(),
        entries: merge(answers.into_iter().flatten().collect()),
        failed,
    }
}

/// Draws the window again when `offset` turns out to be elsewhere than
/// `drawn`: what stands beside the text is placed before the text is laid
/// out.
pub(crate) fn settle(
    state: &Entity<EditorState>,
    offset: usize,
    drawn: Option<Point<Pixels>>,
    cx: &Context<Shell>,
) -> impl IntoElement + use<> {
    let (state, shell) = (state.clone(), cx.entity().downgrade());
    canvas(
        |_, _, _| (),
        move |_, _, _, cx| {
            if place_of(&state, offset, cx).map(|b| b.origin) != drawn {
                let shell = shell.clone();
                cx.defer(move |cx| {
                    shell.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        },
    )
    .absolute()
}

/// Where the character at `offset` is drawn, while it is in view.
pub(crate) fn place_of(
    state: &Entity<EditorState>,
    offset: usize,
    cx: &App,
) -> Option<Bounds<Pixels>> {
    let state = state.read(cx);
    let place = state.range_to_bounds(&(offset..offset))?;
    let view = state.input_bounds();
    (view.top() <= place.top() && place.bottom() <= view.bottom()).then_some(place)
}

/// Where the light bulb of `line` stands, as in VS Code: in the line's
/// indentation, else in that of the line above or below, or on it when it is
/// empty. Only without room there it stands between the line's number and its
/// text, where a line that folds has its arrow.
fn bulb_place(state: &Entity<EditorState>, line: usize, cx: &App) -> Option<Point<Pixels>> {
    let place = |at: usize| place_of(state, at, cx);
    let text = state.read(cx).text();
    // The start of a line, how wide its indentation is, and its text.
    let measure = |line: usize| {
        let start = text.line_start_offset(line);
        let content = text.slice(start..text.line_end_offset(line)).to_string();
        let indent = content.len() - content.trim_start().len();
        let (from, to) = (place(start)?, place(start + indent)?);
        Some((from, to.left() - from.left(), content))
    };
    let (own, indent, _) = measure(line)?;
    if indent > px(theme::QUICK_FIX_BULB_ROOM) {
        return Some(own.origin);
    }
    let beside = |line: usize| {
        let (from, indent, content) = measure(line)?;
        // A folded line is not drawn on a row of its own.
        if from.top() == own.top() {
            return None;
        }
        match content.trim_end().chars().count() {
            0 => Some(from.origin),
            // After a lone bracket.
            1 if indent == px(0.) => Some(place(text.line_end_offset(line))?.origin),
            _ => (indent >= px(theme::QUICK_FIX_BULB)).then_some(from.origin),
        }
    };
    let above = line.checked_sub(1).and_then(beside);
    let below = || (line + 1 < text.lines_len()).then(|| beside(line + 1))?;
    above.or_else(below).or_else(|| {
        let state = state.read(cx);
        let left = state.text_bounds()?.left() + state.line_number_width();
        Some(point(left - px(theme::QUICK_FIX_BULB), own.top()))
    })
}

/// Selects the first entry of `popup` once it is drawn: only a key it handles
/// can do that.
fn select_first(popup: &Entity<PopupMenu>, cx: &Context<Shell>) -> impl IntoElement + use<> {
    let (focus, shell) = (popup.focus_handle(cx), cx.entity().downgrade());
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            window.defer(cx, move |window, cx| {
                let first = shell.update(cx, |this, _| {
                    let menu = this.code_actions.menu.as_mut();
                    menu.is_some_and(|m| !std::mem::replace(&mut m.ready, true))
                });
                if first.unwrap_or_default() {
                    focus.dispatch_action(&SelectDown, window, cx);
                }
            });
        },
    )
    .absolute()
}

/// A popup below `at`, or above it when there is no room.
pub(crate) fn below(at: Point<Pixels>, content: impl IntoElement) -> AnyElement {
    let popup = anchored()
        .position(at)
        .snap_to_window_with_margin(EDGE)
        .child(content);
    deferred(div().absolute().child(popup))
        .with_priority(POPUP_PRIORITY)
        .into_any_element()
}

/// A popup above `at`, which has room for it there.
fn above(at: Point<Pixels>, content: impl IntoElement) -> AnyElement {
    let popup = anchored()
        .anchor(Anchor::BottomLeft)
        .position(at)
        .snap_to_window_with_margin(EDGE)
        .child(content);
    deferred(div().absolute().child(popup))
        .with_priority(POPUP_PRIORITY)
        .into_any_element()
}

/// A server's docs, beside code at `font` (`editor.font_size`) and as large
/// as it. Links open only web addresses: the text may be the repository's.
pub(crate) fn server_docs(
    id: SharedString,
    docs: String,
    font: f32,
    cx: &App,
) -> impl IntoElement + use<> {
    let code = StyleRefinement::default()
        .bg(gpui_kit::transparent_black())
        .p_0()
        .border_0()
        .rounded_none()
        .text_size(px(font));
    let style = TextViewStyle::default()
        .paragraph_gap(rems(0.5))
        .heading_font_size(move |_, _| px(font))
        .code_block(code);
    let inline = crate::widgets::markdown_inline_code(Fonts::mono(cx)).text_size(px(font));
    let docs = TextView::markdown(id, docs)
        .style(style)
        .inline_code_style(inline)
        .code_block_actions(|_, _, _| gpui_kit::Empty)
        .on_link_click(|to, _, _, cx| {
            if to.starts_with("https://") || to.starts_with("http://") {
                cx.open_url(to);
            }
        })
        .selectable(true);
    div().text_size(px(font)).child(docs)
}

/// An entry of the menu; one that is not possible now says why.
pub(crate) fn row(title: SharedString, reason: Option<SharedString>) -> impl IntoElement {
    div()
        .flex_1()
        .min_h(size(theme::QUICK_FIX_ROW_HEIGHT))
        .flex()
        .flex_col()
        .justify_center()
        .overflow_hidden()
        .text_size(theme::text(theme::TEXT_BASE))
        .when(reason.is_some(), |row| {
            row.py(size(theme::SPACE_4))
                .text_color(color(theme::SUBTLE))
        })
        .child(div().text_ellipsis().child(title))
        .children(reason.map(|r| div().text_size(theme::text(theme::TEXT_SM)).child(r)))
}

fn heading(group: Group) -> &'static str {
    match group {
        Group::QuickFix => "QUICK FIX",
        Group::Refactor => "REFACTOR",
        Group::More => "MORE ACTIONS",
    }
}

fn caption(text: impl Into<SharedString>) -> PopupMenuItem {
    let text = text.into();
    PopupMenuItem::element({
        let text = text.clone();
        move |_, _| {
            div()
                .text_size(theme::text(theme::TEXT_XS))
                .text_color(color(theme::MUTED))
                .child(text.clone())
        }
    })
    .accessibility_label(text)
    .disabled(true)
}

impl Card {
    fn is_empty(&self) -> bool {
        self.problems.is_empty() && self.docs.is_empty()
    }
}

impl Shell {
    /// Servers can be asked about the file in front: it can be changed, and
    /// one offers code actions for it.
    pub(crate) fn offers_fixes(&self, cx: &App) -> bool {
        let Some(path) = self.active_path(cx) else {
            return false;
        };
        self.front(cx).editable && self.lsp.read(cx).registry.offers(&path).code_action
    }

    /// Quick Fix… has something to ask: a server, or the agent about a
    /// problem at the cursor (`078` US4).
    pub(crate) fn can_fix(&self, cx: &App) -> bool {
        let problem = |id| !self.problems_at_cursor(id, cx).is_empty();
        self.offers_fixes(cx) || (self.front(cx).editable && self.active_doc().is_some_and(problem))
    }

    /// The problems that touch the cursor's line in file `id`.
    pub(crate) fn problems_at_cursor(&self, id: DocId, cx: &App) -> Vec<Diagnostic> {
        let Some(doc) = self.editors.read(cx).doc(id) else {
            return Vec::new();
        };
        let mut found = self.lsp.read(cx).registry.diagnostics(&doc.path);
        let state = doc.state.read(cx);
        let (text, line) = (state.text(), state.cursor_position().line as usize);
        let (start, end) = (text.line_start_offset(line), text.line_end_offset(line));
        found.retain(|d| d.range.start <= end && start <= d.range.end);
        found
    }

    /// Quick Fix…, or Refactor… when `only` names that group: asks every
    /// server, and opens the menu at the cursor (US1.2).
    pub(crate) fn quick_fix(
        &mut self,
        only: Option<Group>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let can = match only {
            Some(_) => self.offers_fixes(cx),
            None => self.can_fix(cx),
        };
        if !can {
            return;
        }
        let editors = self.editors.read(cx);
        let Some(doc) = self.active_doc().and_then(|id| editors.doc(id)) else {
            return;
        };
        let (id, path, state) = (doc.id, doc.path.clone(), doc.state.clone());
        state.focus_handle(cx).focus(window, cx);
        self.code_actions.card = None;
        self.code_actions.note = None;
        let range = state.read(cx).selected_range();
        let registry = &self.lsp.read(cx).registry;
        let version = registry.version(&path);
        let asked = registry.code_actions(&path, range, false);
        self.wait_for(
            "Looking for fixes\u{2026}",
            window,
            cx,
            async move |this, cx| {
                let mut offered = collect(asked, cx).await;
                offered
                    .entries
                    .retain(|a| only.is_none_or(|only| a.group == only));
                this.update_in(cx, |this, window, cx| {
                    let same = this.lsp.read(cx).registry.version(&path) == version;
                    // The user went on: a menu would take the keys away.
                    if !same || this.active_doc() != Some(id) {
                        return;
                    }
                    let problems = match only {
                        Some(_) => Vec::new(),
                        None => this.problems_at_cursor(id, cx),
                    };
                    let nothing = offered.entries.is_empty();
                    if nothing && let Some(reason) = offered.failed.take() {
                        let why = ChangeError::Server(reason);
                        this.say(Kind::Fix.refused(&why), window, cx);
                        if problems.is_empty() {
                            return;
                        }
                    }
                    if !nothing || !problems.is_empty() {
                        this.open_fixes(id, offered, problems, window, cx);
                    } else {
                        let none = match only {
                            Some(Group::Refactor) => "No refactorings here",
                            _ => "No quick fixes here",
                        };
                        this.note_at_cursor(none, cx);
                    }
                })
                .ok();
            },
        );
    }

    /// Says `text` below the cursor, or the place clicked in a diff, until
    /// the next key or press.
    pub(crate) fn note_at_cursor(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let editors = self.editors.read(cx);
        let at = match self.center {
            CenterTab::Diff(id) => Some(NoteAt::Diff(id)),
            _ => self.active_doc().and_then(|id| {
                let cursor = editors.doc(id)?.state.read(cx).cursor();
                Some(NoteAt::File(id, cursor))
            }),
        };
        let Some(at) = at else { return };
        let note = Note {
            at,
            text: text.into(),
        };
        // After the key that asked, which drops what was said before it.
        let shell = cx.entity();
        cx.defer(move |cx| {
            shell.update(cx, |this, cx| {
                this.code_actions.note = Some(note);
                cx.notify();
            })
        });
    }

    /// What is said in the diff `id`.
    pub(crate) fn diff_note(&self, id: DiffId) -> Option<SharedString> {
        let note = self.code_actions.note.as_ref()?;
        matches!(note.at, NoteAt::Diff(at) if at == id).then(|| note.text.clone())
    }

    fn open_fixes(
        &mut self,
        id: DocId,
        offered: Offered,
        problems: Vec<Diagnostic>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.editors.read(cx).doc(id).map(|d| d.state.clone()) else {
            return;
        };
        let cursor = place_of(&state, state.read(cx).cursor(), cx);
        let at = cursor.map_or_else(
            || state.read(cx).input_bounds().origin,
            |b| point(b.left(), b.bottom()),
        );
        let text = state.focus_handle(cx);
        let shell = cx.entity().downgrade();
        let height = window.viewport_size().height - EDGE * 2.;
        let popup = PopupMenu::build(window, cx, |menu, _, _| {
            let mut menu = menu
                .action_context(text)
                .accessibility_label("Quick Fix")
                .min_w(size(theme::TAB_MENU_WIDTH))
                .max_w(size(theme::QUICK_FIX_MENU_MAX))
                .max_h(height)
                .scrollable(true);
            let mut group = None;
            for action in offered.entries {
                if group != Some(action.group) {
                    if group.is_some() {
                        menu = menu.separator();
                    }
                    group = Some(action.group);
                    menu = menu.item(caption(heading(action.group)));
                }
                let title = SharedString::from(&action.title);
                let reason = action.disabled.as_ref().map(SharedString::from);
                let name = match &reason {
                    Some(reason) => format!("{title}, not available: {reason}").into(),
                    None => title.clone(),
                };
                let shell = shell.clone();
                menu = menu.item(
                    PopupMenuItem::element({
                        let reason = reason.clone();
                        move |_, _| row(title.clone(), reason.clone())
                    })
                    .accessibility_label(name)
                    .disabled(reason.is_some())
                    .on_click(move |_, window, cx| {
                        let action = action.clone();
                        shell
                            .update(cx, |this, cx| this.pick_fix(id, action, window, cx))
                            .ok();
                    }),
                );
            }
            if !offered.late.is_empty() {
                let names = offered.late.join(", ");
                menu = menu
                    .separator()
                    .item(caption(format!("{names} did not answer in time")));
            }
            if !problems.is_empty() {
                if group.is_some() || !offered.late.is_empty() {
                    menu = menu.separator();
                }
                menu = menu.item(caption("AGENT")).item(
                    PopupMenuItem::element(|_, _| {
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(codicon(
                                Codicon::Sparkle,
                                theme::ICON_SIZE_SMALL,
                                theme::AGENT,
                            ))
                            .child(row(ASK_AGENT.into(), None))
                    })
                    .accessibility_label(ASK_AGENT)
                    .on_click(move |_, window, cx| {
                        shell
                            .update(cx, |this, cx| {
                                let path = this.editors.read(cx).doc(id).map(|d| d.path.clone());
                                if let Some(path) = path {
                                    this.send_problems_to_agent(path, &problems, window, cx);
                                }
                            })
                            .ok();
                    }),
                );
            }
            menu
        });
        let closed = cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
            this.code_actions.menu = None;
            cx.notify();
        });
        popup.focus_handle(cx).focus(window, cx);
        self.code_actions.menu = Some(Menu {
            doc: id,
            at,
            popup,
            ready: false,
            _closed: closed,
        });
        cx.notify();
    }

    /// Makes the change of a picked entry, then runs its command.
    fn pick_fix(&mut self, id: DocId, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.editors.read(cx).doc(id).map(|d| d.path.clone()) else {
            return;
        };
        let Some(picked) = self.lsp.read(cx).registry.pick_action(&action) else {
            let why = ChangeError::Server(format!("{} is not running", action.server.server));
            self.say(Kind::Fix.refused(&why), window, cx);
            return;
        };
        self.wait_for(
            "Applying the fix\u{2026}",
            window,
            cx,
            async move |this, cx| {
                let fail = |why: ChangeError, cx: &mut AsyncWindowContext| {
                    this.update_in(cx, |this, window, cx| {
                        this.say(Kind::Fix.refused(&why), window, cx)
                    })
                    .ok();
                };
                let picked = match picked.await {
                    Ok(picked) => picked,
                    Err(why) => return fail(why, cx),
                };
                if let Some(change) = picked.change {
                    let made = this.update_in(cx, |this, window, cx| {
                        this.make_change(change, Kind::Fix, &path, window, cx)
                    });
                    let Ok(made) = made else { return };
                    if made.await != Ok(true) {
                        return;
                    }
                }
                if let Some(command) = picked.command
                    && let Err(reason) =
                        run_command(&this, &action.server, &command, &path, cx).await
                {
                    fail(ChangeError::Server(reason), cx);
                }
            },
        );
    }

    /// The cursor's line, when it has a problem that a server may fix.
    fn rest(&self, cx: &App) -> Option<(Rest, PathBuf, usize)> {
        if !self.offers_fixes(cx) {
            return None;
        }
        let doc = self.editors.read(cx).doc(self.active_doc()?)?;
        let registry = &self.lsp.read(cx).registry;
        let state = doc.state.read(cx);
        let cursor = state.cursor();
        let line = state.cursor_position().line as usize;
        if self.problems_at_cursor(doc.id, cx).is_empty() {
            return None;
        }
        let rest = Rest {
            doc: doc.id,
            version: registry.version(&doc.path),
            problems: registry.diagnostics_generation(&doc.path),
            line,
        };
        Some((rest, doc.path.clone(), cursor))
    }

    /// The text, the cursor, the tab or the problems may have changed: a
    /// light bulb of another place goes, and one for this place is asked for
    /// once the cursor rests (US1.1).
    pub(crate) fn follow_bulb(&mut self, cx: &mut Context<Self>) {
        self.follow_rename();
        self.follow_completion(cx);
        self.follow_hints(cx);
        self.ask_selected_fix(cx);
        let now = self.rest(cx);
        let rests = now.as_ref().map(|(rest, ..)| *rest);
        if rests == self.code_actions.rests {
            return;
        }
        self.code_actions.rests = rests;
        self.code_actions.asking = None;
        if std::mem::take(&mut self.code_actions.bulb) {
            cx.notify();
        }
        let Some((_, path, cursor)) = now else { return };
        self.code_actions.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let asked = this.update(cx, |this, cx| {
                let registry = &this.lsp.read(cx).registry;
                registry.code_actions(&path, cursor..cursor, true)
            });
            if any_fix(asked.unwrap_or_default()).await {
                this.update(cx, |this, cx| {
                    this.code_actions.bulb = true;
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// A key or a press: what was said at the cursor goes.
    pub(crate) fn drop_notes(&mut self, cx: &mut Context<Self>) {
        let note = self.code_actions.note.take().is_some();
        if self.code_actions.card.take().is_some() || note {
            cx.notify();
        }
    }

    /// The mouse rests on `offset` of a tab, or the user asks for its hover:
    /// its problems, the server's text and a way to the fixes (R9).
    pub(crate) fn show_hover_card(
        &mut self,
        id: DocId,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, read_only)) =
            (self.editors.read(cx).doc(id)).map(|d| (d.path.clone(), d.read_only))
        else {
            return;
        };
        let registry = &self.lsp.read(cx).registry;
        let problems = crate::lsp::problems_at(registry, &path, offset);
        let range = match problems.first() {
            Some(first) => first.range.clone(),
            None => {
                let text = self.editors.read(cx).doc(id).map(|d| d.state.read(cx));
                text.map_or(offset..offset, |text| word_at(&text.value(), offset))
            }
        };
        if (self.code_actions.card.as_ref()).is_some_and(|c| {
            (c.doc, &c.problems) == (id, &problems) && (!problems.is_empty() || c.range == range)
        }) {
            return;
        }
        let docs = registry.hover(&path, offset);
        let fixes = match read_only || problems.is_empty() {
            true => Vec::new(),
            false => registry.code_actions(&path, range.clone(), true),
        };
        let language = path.extension().unwrap_or_default();
        let language = language.to_string_lossy().into_owned();
        let asking = cx.spawn_in(window, async move |this, cx| {
            let docs = async {
                let info = match docs {
                    Some(docs) => docs.await.ok().flatten(),
                    None => None,
                };
                crate::lsp::hover_markdown(info.map(|i| i.blocks).unwrap_or_default(), &language)
            };
            let (docs, fixable) = futures::join!(docs, any_fix(fixes));
            this.update(cx, |this, cx| {
                if let Some(card) = &mut this.code_actions.card {
                    card.docs = docs.join("\n\n---\n\n");
                    card.fixable = fixable;
                    this.code_actions.card.take_if(|card| card.is_empty());
                    cx.notify();
                }
            })
            .ok();
        });
        self.code_actions.card = Some(Card {
            doc: id,
            offset,
            range,
            problems,
            docs: String::new(),
            fixable: false,
            hovered: false,
            leaving: None,
            _asking: asking,
        });
        cx.notify();
    }

    /// The mouse moved over the text: off the problem, its card closes soon.
    pub(crate) fn follow_card(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(card) = &self.code_actions.card else {
            return;
        };
        let over = self.over(card.doc, &card.range, mouse, cx);
        self.keep_card(over, cx);
    }

    fn over(&self, id: DocId, range: &Range<usize>, mouse: Point<Pixels>, cx: &App) -> bool {
        let state = self.editors.read(cx).doc(id).map(|d| &d.state);
        let place = |at: usize| place_of(state?, at, cx);
        place(range.start)
            .zip(place(range.end))
            .is_some_and(|(start, end)| {
                let one_line = start.top() == end.top();
                (start.top()..end.bottom()).contains(&mouse.y)
                    && (!one_line || (start.left()..=end.left()).contains(&mouse.x))
            })
    }

    /// Whether the mouse is over the line of `offset` up to its end, not in
    /// the space past it.
    pub(crate) fn on_text(&self, id: DocId, offset: usize, mouse: Point<Pixels>, cx: &App) -> bool {
        let Some(doc) = self.editors.read(cx).doc(id) else {
            return false;
        };
        let text = doc.state.read(cx).text();
        let line = text.offset_to_position(offset).line as usize;
        let line = text.line_start_offset(line)..text.line_end_offset(line);
        self.over(id, &line, mouse, cx)
    }

    fn keep_card(&mut self, over: bool, cx: &mut Context<Self>) {
        let Some(card) = &mut self.code_actions.card else {
            return;
        };
        if over || card.hovered {
            card.leaving = None;
        } else if card.is_empty() {
            // Its answer is for a place the mouse has left.
            self.code_actions.card = None;
        } else if card.leaving.is_none() {
            card.leaving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LEAVE).await;
                this.update(cx, |this, cx| {
                    this.code_actions.card = None;
                    cx.notify();
                })
                .ok();
            }));
        }
    }

    /// Quick Fix… of a problem in the card or the PROBLEMS panel: goes to
    /// it, and opens the menu there.
    pub(crate) fn fix_problem(
        &mut self,
        path: PathBuf,
        line: u32,
        column: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_problem(path, line, column, window, cx);
        // A file opened just now reaches its server first.
        cx.defer_in(window, |this, window, cx| this.quick_fix(None, window, cx));
    }

    /// Files closed: nothing is shown for them any more.
    pub(crate) fn code_actions_prune(&mut self, cx: &App) {
        let editors = self.editors.read(cx);
        let gone = |id: DocId| editors.doc(id).is_none();
        self.code_actions.menu.take_if(|m| gone(m.doc));
        (self.code_actions.note).take_if(|n| matches!(n.at, NoteAt::File(id, _) if gone(id)));
        self.code_actions.card.take_if(|c| gone(c.doc));
    }

    /// The light bulb, the menu, the note and the card, over the window.
    pub(crate) fn render_code_actions(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let shown = |id: DocId, cx: &App| {
            let doc = self.editors.read(cx).doc(id);
            let state = doc.filter(|_| self.active_doc() == Some(id) && self.front(cx).text);
            state.map(|d| d.state.clone())
        };
        let actions = &self.code_actions;
        if let Some(menu) = &actions.menu {
            let first = (!menu.ready).then(|| select_first(&menu.popup, cx));
            out.push(below(
                menu.at,
                div().child(menu.popup.clone()).children(first),
            ));
        }
        if let Some(note) = &actions.note
            && let NoteAt::File(id, offset) = note.at
            && let Some(state) = shown(id, cx)
        {
            let place = place_of(&state, offset, cx);
            out.push(settle(&state, offset, place.map(|p| p.origin), cx).into_any_element());
            let card = note_card(note.text.clone(), self.editors.read(cx).font_size());
            out.extend(place.map(|p| below(point(p.left(), p.bottom()), card)));
        }
        if let Some(card) = actions.card.as_ref().filter(|c| !c.is_empty())
            && let Some(state) = shown(card.doc, cx)
        {
            let place = place_of(&state, card.offset, cx);
            out.push(settle(&state, card.offset, place.map(|p| p.origin), cx).into_any_element());
            let content = self.render_card(card, &state, window, cx);
            // Docs alone go above the line, as in VS Code.
            let room = theme::scaled(theme::HOVER_ROOM, self.editors.read(cx).font_size());
            out.extend(
                place.map(|p| match card.problems.is_empty() && p.top() > room {
                    true => above(p.origin, content),
                    false => below(point(p.left(), p.bottom()), content),
                }),
            );
        }
        if actions.bulb
            && let Some(rest) = actions.rests
            && let Some(state) = shown(rest.doc, cx)
        {
            let start = state.read(cx).text().line_start_offset(rest.line);
            let place = place_of(&state, start, cx);
            out.push(settle(&state, start, place.map(|p| p.origin), cx).into_any_element());
            out.extend(bulb_place(&state, rest.line, cx).map(|at| {
                let bulb = div()
                    .id("quick-fix-bulb")
                    .role(Role::Button)
                    .aria_label("Quick Fix")
                    .cursor_pointer()
                    .h(state.read(cx).line_height().unwrap_or_default())
                    .w(size(theme::QUICK_FIX_BULB))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(codicon(
                        Codicon::Lightbulb,
                        theme::QUICK_FIX_BULB,
                        theme::WARNING,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.quick_fix(None, window, cx)))
                    .test_support();
                div()
                    .absolute()
                    .child(anchored().position(at).child(bulb))
                    .into_any_element()
            }));
        }
        out
    }

    fn render_card(
        &self,
        card: &Card,
        state: &Entity<EditorState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (doc, range) = (card.doc, card.range.clone());
        let font = self.editors.read(cx).font_size();
        let width = match card.problems.is_empty() {
            true => theme::HOVER_WIDTH,
            false => theme::QUICK_FIX_MENU_MAX,
        };
        let text = state.focus_handle(cx);
        let key = crate::editor_menu::keys_in_text(window, &QuickFix, &text, cx);
        let problems = card.problems.iter().enumerate().map(|(ix, d)| {
            let tint = match d.severity {
                Severity::Error => theme::DANGER,
                Severity::Warning => theme::WARNING,
                Severity::Information | Severity::Hint => theme::PRIMARY,
            };
            let source = d.source.as_ref().map(|s| format!(" \u{b7} {s}"));
            let source = source.unwrap_or_default();
            let text = format!("{}{source}", d.message);
            let from = d.message.len()..text.len();
            let muted = HighlightStyle::color(color(theme::MUTED).into());
            div()
                .id(SharedString::from(format!("problem-card-{ix}")))
                .aria_label(text.clone())
                .flex()
                .gap(size(theme::SPACE_8))
                .child(div().text_color(color(tint)).child("\u{25cf}"))
                .child(
                    div()
                        .min_w_0()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(StyledText::new(text).with_highlights([(from, muted)])),
                )
                .test_support()
        });
        div()
            .id("hover-card")
            .w(theme::scaled(width, font))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(px(font))
            .text_color(color(theme::FOREGROUND))
            .when(!card.problems.is_empty(), |el| {
                el.child(
                    div()
                        .px(size(theme::SPACE_12))
                        .py(size(theme::SPACE_10))
                        .flex()
                        .flex_col()
                        .gap(size(theme::SPACE_6))
                        .children(problems),
                )
            })
            .when(!card.docs.is_empty(), |el| {
                el.child(
                    div()
                        .id("hover-docs")
                        .aria_label(card.docs.clone())
                        .max_h(theme::scaled(theme::QUICK_FIX_DOCS_HEIGHT, font))
                        .overflow_y_scroll()
                        .px(size(theme::SPACE_12))
                        .py(size(theme::SPACE_8))
                        .when(!card.problems.is_empty(), |el| {
                            el.border_t_1().border_color(color(theme::BORDER_STRONG))
                        })
                        .child(server_docs(
                            SharedString::from(format!("hover-text-{}", card.offset)),
                            card.docs.clone(),
                            font,
                            cx,
                        ))
                        .test_support(),
                )
            })
            .when(card.fixable, |el| {
                el.child(
                    div()
                        .id("problem-hover-fix")
                        .role(Role::Button)
                        .aria_label("Quick Fix\u{2026}")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_12))
                        .px(size(theme::SPACE_12))
                        .py(size(theme::SPACE_8))
                        .border_t_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .child(
                            div()
                                .text_color(color(theme::PRIMARY))
                                .child("Quick Fix\u{2026}"),
                        )
                        .child(
                            div()
                                .text_size(theme::scaled(theme::TEXT_SM, font))
                                .text_color(color(theme::MUTED))
                                .child(key),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let state = this.editors.read(cx).doc(doc).map(|d| d.state.clone());
                            if let Some(state) = state {
                                let at = range.start..range.start;
                                state.update(cx, |state, cx| state.set_selected_range(at, cx));
                                this.quick_fix(None, window, cx);
                            }
                        }))
                        .test_support(),
                )
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if let Some(card) = &mut this.code_actions.card {
                    card.hovered = *hovered;
                }
                this.keep_card(false, cx);
            }))
            .test_support()
    }
}

/// Whether a server has a fix that can be made now.
pub(crate) async fn any_fix<F: Future<Output = Answer>>(asked: Vec<(ServerKey, F)>) -> bool {
    let mut answers: FuturesUnordered<F> = asked.into_iter().map(|(_, answer)| answer).collect();
    while let Some(answer) = answers.next().await {
        let fix = |a: &Action| a.group == Group::QuickFix && a.disabled.is_none();
        if answer.is_ok_and(|entries| entries.iter().any(fix)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use coris_lsp::Launcher;
    use coris_lsp::testing::Script;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::{able, caps, edits, put, text_edit, unsaved, uri};
    use crate::edit_commands::tests::{
        act, can, open, open_read_only, press, run, select, shown, type_in,
    };
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{fake_only, open_lsp, received, relaunch, wait};
    use crate::replacing::tests::{disk, message};
    use crate::toast;

    const ASK: &str = "textDocument/codeAction";

    fn fix_key() -> &'static str {
        if cfg!(target_os = "macos") {
            "cmd-."
        } else {
            "ctrl-."
        }
    }

    fn problem(line: u32, start: u32, end: u32) -> Value {
        json!([{ "range": { "start": { "line": line, "character": start },
                            "end": { "line": line, "character": end } },
                 "severity": 1, "message": "unknown Map", "source": "fake" }])
    }

    fn fix(title: &str, kind: &str, edit: Value) -> Value {
        json!({ "title": title, "kind": kind, "edit": edit })
    }

    /// `m.txt` with a problem on its second line, and `script`'s answer.
    fn open_problem(
        cx: &mut TestAppContext,
        script: impl FnOnce(&Opened) -> Script,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        put(
            &o,
            &[("m.txt", "top\nuse Map here\nlast\n"), ("n.txt", "one\n")],
        );
        let script = able(script(&o).publish("m.txt", problem(1, 4, 7)));
        relaunch(cx, &o, &script);
        open(cx, &o, "m.txt");
        wait_problem(cx, &o);
        select(cx, &o, &[(8..8, false)]);
        (o, script)
    }

    fn wait_problem(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the problem", |cx| {
            cx.update(|cx| o.shell.read(cx).lsp_problem_counts(cx)) == Some((1, 0))
        });
    }

    fn import(o: &Opened) -> Value {
        fix(
            "Import Map",
            "quickfix",
            edits(o, &["m.txt"], &[text_edit(0, 0, 0, "use Map;\n")]),
        )
    }

    fn menu_open(cx: &mut TestAppContext, o: &Opened) -> bool {
        with(cx, o.window, |_, _| {});
        cx.update(|cx| o.shell.read(cx).code_actions.menu.is_some())
    }

    fn wait_menu(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the menu", |cx| menu_open(cx, o));
        // Drawn, and its first entry selected.
        for _ in 0..3 {
            with(cx, o.window, |_, _| {});
            cx.run_until_parked();
        }
    }

    fn items(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, _| {
            let items = w.find_all_by_role(Role::MenuItem);
            let name = |label: Option<&str>| label.unwrap_or_default().to_owned();
            items.iter().map(|i| name(i.label())).collect()
        })
    }

    /// US1.2, US1.6, SC-007: from the error to the import in three keys.
    #[gpui_kit::test]
    fn the_key_opens_the_menu_and_enter_applies_the_preferred_fix(cx: &mut TestAppContext) {
        let (o, script) = open_problem(cx, |o| {
            let nothing = edits(o, &["m.txt"], &[text_edit(2, 0, 4, "BAD")]);
            let mut preferred = import(o);
            preferred["isPreferred"] = true.into();
            Script::default().reply(
                ASK,
                json!([
                    fix("Allow it", "source.fixAll", nothing.clone()),
                    fix("Extract", "refactor.extract", nothing.clone()),
                    { "title": "Inline", "kind": "refactor.inline",
                      "disabled": { "reason": "used twice" }, "edit": nothing.clone() },
                    fix("Create Map", "quickfix", nothing),
                    preferred
                ]),
            )
        });
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        assert_eq!(
            items(cx, &o),
            [
                "QUICK FIX",
                "Import Map",
                "Create Map",
                "REFACTOR",
                "Extract",
                "Inline, not available: used twice",
                "MORE ACTIONS",
                "Allow it",
                "AGENT",
                ASK_AGENT
            ]
        );
        press(cx, &o, "enter");
        wait(cx, "the import", |cx| {
            shown(cx, &o).0 == "use Map;\ntop\nuse Map here\nlast\n"
        });
        assert!(!menu_open(cx, &o));
        assert_eq!(
            shown(cx, &o).1[0].range,
            17..17,
            "the cursor stays by its word"
        );
        assert_eq!(disk(&o, "m.txt"), "top\nuse Map here\nlast\n");
        assert_eq!(unsaved(cx, &o), 1);
        assert!(with(cx, o.window, |w, cx| toast::texts(w, cx)).is_empty());
        // The keys are the text's again.
        type_in(cx, &o, "x");
        assert!(shown(cx, &o).0.contains("use xMap here"));
        run(cx, &o, gpui_kit::component::input::Undo);
        run(cx, &o, gpui_kit::component::input::Undo);
        assert_eq!(shown(cx, &o).0, "top\nuse Map here\nlast\n");

        // Arrows skip headings and what is not possible; Escape closes.
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        press(cx, &o, "escape");
        assert!(!menu_open(cx, &o));
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        for _ in 0..3 {
            press(cx, &o, "down");
        }
        press(cx, &o, "enter");
        wait(cx, "Allow it", |cx| {
            shown(cx, &o).0.ends_with("here\nBAD\n")
        });
        // The problem was sent as the server gave it.
        let asked = script.recorder.with(ASK);
        let known = &asked[0]["params"]["context"]["diagnostics"][0];
        assert_eq!(known["message"], "unknown Map");
    }

    #[gpui_kit::test]
    fn nothing_on_offer_says_so_until_the_next_key(cx: &mut TestAppContext) {
        let (o, _) = open_problem(cx, |o| {
            Script::default().reply(
                ASK,
                json!([fix("Fix", "quickfix", edits(o, &["m.txt"], &[]))]),
            )
        });
        act(cx, &o, |s, w, cx| s.quick_fix(Some(Group::Refactor), w, cx));
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        assert_eq!(label(cx, o.window, "code-note"), "No refactorings here");
        press(cx, &o, "right");
        assert!(!present(cx, o.window, "code-note"));

        relaunch(cx, &o, &able(Script::default()));
        wait(cx, "a server", |cx| {
            cx.update(|cx| {
                let shell = o.shell.read(cx);
                shell.can_fix(cx)
            })
        });
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        assert_eq!(label(cx, o.window, "code-note"), "No quick fixes here");
    }

    /// What the New session draft holds.
    fn draft(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
        cx.update(|cx| {
            let draft = o.shell.read(cx).draft.as_ref()?.read(cx);
            Some(draft.task.read(cx).value().to_string())
        })
    }

    /// `078` US4.1, US4.2: after the server's own, and alone; for all of the
    /// line's problems.
    #[gpui_kit::test]
    fn the_agent_is_asked_from_the_end_of_the_menu(cx: &mut TestAppContext) {
        let (o, _) = open_problem(cx, |o| Script::default().reply(ASK, json!([import(o)])));
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        let with_fix = ["QUICK FIX", "Import Map", "AGENT", ASK_AGENT];
        assert_eq!(items(cx, &o), with_fix);
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert_eq!(
            draft(cx, &o).as_deref(),
            Some("@m.txt:2 unknown Map (fake)")
        );
        assert_eq!(unsaved(cx, &o), 0);

        let (o, script) = open_problem(cx, |_| {
            let mut two = problem(1, 4, 7);
            let more = json!({ "range": { "start": { "line": 1, "character": 8 },
                "end": { "line": 1, "character": 12 } }, "severity": 2, "message": "no here" });
            two.as_array_mut().unwrap().push(more);
            Script::default().publish("n.txt", two)
        });
        put(&o, &[("n.txt", "one\nuse Map here\n")]);
        open(cx, &o, "n.txt");
        wait(cx, "two problems", |cx| {
            cx.update(|cx| o.shell.read(cx).lsp_problem_counts(cx)) == Some((2, 1))
        });
        select(cx, &o, &[(4..4, false)]);
        // Neither for Refactor…, nor does the light bulb show for it.
        act(cx, &o, |s, w, cx| s.quick_fix(Some(Group::Refactor), w, cx));
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        assert!(!menu_open(cx, &o));
        received(cx, &script, ASK, 2);
        cx.executor().advance_clock(REST);
        cx.run_until_parked();
        assert!(!present(cx, o.window, "quick-fix-bulb"));
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        assert_eq!(items(cx, &o), ["AGENT", ASK_AGENT]);
        press(cx, &o, "enter");
        assert_eq!(
            draft(cx, &o).as_deref(),
            Some("@n.txt:2 unknown Map (fake); no here")
        );
    }

    /// `078` US4.1, US4.3: a server that fails says so and leaves the entry;
    /// a line without a problem has none.
    #[gpui_kit::test]
    fn the_agent_is_there_when_the_server_fails(cx: &mut TestAppContext) {
        let (o, _) = open_problem(cx, |_| {
            let e = json!({ "error": { "code": 1, "message": "boom" } });
            Script::default().reply(ASK, e)
        });
        press(cx, &o, fix_key());
        wait_menu(cx, &o);
        assert_eq!(items(cx, &o), ["AGENT", ASK_AGENT]);
        let (text, detail) = message(cx, &o);
        assert!(format!("{text} {detail}").contains("boom"));
        press(cx, &o, "escape");
        select(cx, &o, &[(0..0, false)]);
        press(cx, &o, fix_key());
        wait(cx, "the answer", |cx| {
            cx.update(|cx| o.shell.read(cx).waiting.is_none())
        });
        assert!(!menu_open(cx, &o));
        assert_eq!(draft(cx, &o), None);
    }

    /// US1.1: only on a line whose problem has a fix, and nothing moves.
    #[gpui_kit::test]
    fn the_light_bulb_shows_where_there_is_a_fix(cx: &mut TestAppContext) {
        let (o, script) = open_problem(cx, |o| Script::default().reply(ASK, json!([import(o)])));
        let bulb = |cx: &mut TestAppContext| present(cx, o.window, "quick-fix-bulb");
        let left = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                let id = s.active_doc().unwrap();
                let state = s.editors.read(cx).doc(id).unwrap().state.clone();
                place_of(&state, 4, cx).unwrap().left()
            })
        };
        let before = left(cx);
        wait(cx, "the bulb", bulb);
        assert_eq!(left(cx), before);
        assert_eq!(label(cx, o.window, "quick-fix-bulb"), "Quick Fix");
        let only = &script.recorder.with(ASK)[0]["params"]["context"]["only"];
        assert_eq!(*only, json!(["quickfix"]));
        // Along the line it stays; on another it goes, and none is asked for.
        press(cx, &o, "right");
        assert!(bulb(cx));
        let asked = script.recorder.with(ASK).len();
        press(cx, &o, "down");
        assert!(!bulb(cx));
        cx.executor().advance_clock(REST * 3);
        cx.run_until_parked();
        assert!(!bulb(cx));
        assert_eq!(script.recorder.with(ASK).len(), asked);
        press(cx, &o, "up");
        wait(cx, "the bulb again", bulb);
        click(cx, o.window, "quick-fix-bulb");
        wait_menu(cx, &o);
        press(cx, &o, "escape");
        // An edit takes it away.
        select(cx, &o, &[(8..8, false)]);
        type_in(cx, &o, "x");
        assert!(!bulb(cx));
    }

    /// Beside the code as in VS Code, and off the arrow of a line that folds.
    #[gpui_kit::test]
    fn the_light_bulb_stands_where_there_is_room(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let text = "a {\n    in\n}\nb {\n  in\n\ncc\ndd\nee\n";
        put(&o, &[("m.txt", text)]);
        open(cx, &o, "m.txt");
        with(cx, o.window, |_, _| {});
        act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            let start = |line: usize, column: usize, cx: &App| {
                let at = state.read(cx).text().line_start_offset(line) + column;
                place_of(&state, at, cx).unwrap().origin
            };
            let bulb = |line: usize, cx: &App| bulb_place(&state, line, cx).unwrap();
            // In its own indentation.
            assert_eq!(bulb(1, cx), start(1, 0, cx));
            // Nothing above: below. A lone bracket above: after it.
            assert_eq!(bulb(0, cx), start(1, 0, cx));
            assert_eq!(bulb(3, cx), start(2, 1, cx));
            // On an empty line.
            assert_eq!(bulb(6, cx), start(5, 0, cx));
            // No room at all: before the text.
            let (at, own) = (bulb(7, cx), start(7, 0, cx));
            assert!(at.x + px(theme::QUICK_FIX_BULB) <= own.x && at.y == own.y);
        });
    }

    /// US1.4: a fix over two files, and US1.6 a command.
    #[gpui_kit::test]
    fn a_fix_over_files_and_one_that_runs_a_command(cx: &mut TestAppContext) {
        let (o, script) = open_problem(cx, |o| {
            let both = edits(o, &["m.txt", "n.txt"], &[text_edit(0, 0, 0, "- ")]);
            let runs = |title: &str, command: &str| {
                json!({ "title": title, "kind": "quickfix",
                        "command": { "title": title, "command": command } })
            };
            let (run, elsewhere) = (runs("Run", "fake.fix"), runs("Elsewhere", "other.show"));
            let resolved = vec![run.clone(), elsewhere.clone()];
            Script {
                edit_during: vec![edits(o, &["n.txt"], &[text_edit(0, 0, 0, "+ ")])],
                calls: [("codeAction/resolve".to_owned(), resolved)].into(),
                ..Script::default()
            }
            .reply(ASK, json!([fix("Both", "quickfix", both), run, elsewhere]))
        });
        let pick = |cx: &mut TestAppContext, downs: usize| {
            act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
            wait_menu(cx, &o);
            for _ in 0..downs {
                press(cx, &o, "down");
            }
            press(cx, &o, "enter");
        };
        pick(cx, 0);
        wait(cx, "both files", |_| disk(&o, "n.txt") == "- one\n");
        wait(cx, "the message", |cx| {
            message(cx, &o).0 == "Changed 2 files"
        });
        assert!(disk(&o, "m.txt").starts_with("- top"), "it had no edits");
        click(cx, o.window, "files-change-action");
        wait(cx, "Undo", |_| disk(&o, "n.txt") == "one\n");
        assert_eq!(disk(&o, "m.txt"), "top\nuse Map here\nlast\n");

        pick(cx, 1);
        wait(cx, "the command's change", |_| {
            disk(&o, "n.txt") == "+ one\n"
        });
        assert_eq!(script.recorder.with("workspace/executeCommand").len(), 1);

        pick(cx, 2);
        let why = "This fix needs something only another editor has";
        wait(cx, "the reason", |cx| message(cx, &o).1 == why);
        assert_eq!(message(cx, &o).0, "Nothing was changed");
    }

    /// US1.3, US1.5: the card of a problem, and its row in PROBLEMS.
    #[gpui_kit::test]
    fn the_hover_and_the_problems_panel_lead_to_the_menu(cx: &mut TestAppContext) {
        let (o, _) = open_problem(cx, |o| {
            Script::default().reply(ASK, json!([import(o)])).reply(
                "textDocument/hover",
                json!({ "contents": { "kind": "markdown", "value": "A map." } }),
            )
        });
        let over = act(cx, &o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            s.show_hover_card(id, 9, w, cx);
            place_of(&state, 9, cx).unwrap().center()
        });
        wait(cx, "the fix", |cx| {
            present(cx, o.window, "problem-hover-fix")
        });
        assert_eq!(
            label(cx, o.window, "problem-card-0"),
            "unknown Map \u{b7} fake"
        );
        assert_eq!(label(cx, o.window, "hover-docs"), "A map.");
        // On the problem it stays, off it it goes.
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(over, None, Modifiers::default());
        cx.executor().advance_clock(LEAVE * 2);
        cx.run_until_parked();
        assert!(present(cx, o.window, "hover-card"));
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        let away = point(over.x + px(300.), over.y - px(20.));
        mouse.simulate_mouse_move(away, None, Modifiers::default());
        cx.executor().advance_clock(LEAVE * 2);
        cx.run_until_parked();
        assert!(!present(cx, o.window, "hover-card"));

        act(cx, &o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            s.show_hover_card(id, 9, w, cx);
        });
        wait(cx, "the fix", |cx| {
            present(cx, o.window, "problem-hover-fix")
        });
        click(cx, o.window, "problem-hover-fix");
        wait_menu(cx, &o);
        press(cx, &o, "escape");

        act(cx, &o, |s, _, cx| s.show_problems(cx));
        let row = with(cx, o.window, |w, _| w.find("problem-0").bounds().center());
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(row, None, Modifiers::default());
        wait(cx, "the row's button", |cx| {
            present(cx, o.window, "problem-fix-0")
        });
        click(cx, o.window, "problem-fix-0");
        wait_menu(cx, &o);
        press(cx, &o, "enter");
        wait(cx, "the import", |cx| {
            shown(cx, &o).0.starts_with("use Map;\n")
        });
    }

    /// Edge case: the problem is in a file that no tab shows.
    #[gpui_kit::test]
    fn a_problem_in_a_closed_file_opens_it_first(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        put(&o, &[("m.txt", "top\nuse Map here\n"), ("n.txt", "one\n")]);
        let script = able(Script {
            publish: vec![(uri(&o, "m.txt"), problem(1, 4, 7))],
            ..Script::default().reply(ASK, json!([import(&o)]))
        })
        .publish("m.txt", problem(1, 4, 7));
        relaunch(cx, &o, &script);
        open(cx, &o, "n.txt");
        wait_problem(cx, &o);
        act(cx, &o, |s, _, cx| s.show_problems(cx));
        assert!(present(cx, o.window, "problem-fix-0"), "the selected row");
        assert!(script.recorder.with(ASK).is_empty(), "without asking");
        click(cx, o.window, "problem-fix-0");
        wait_menu(cx, &o);
        press(cx, &o, "enter");
        wait(cx, "the import", |cx| {
            shown(cx, &o).0 == "use Map;\ntop\nuse Map here\n"
        });
    }

    /// Two servers for `m.txt`; the scripts of `one` and `two`.
    fn open_two(cx: &mut TestAppContext, scripts: [Script; 2]) -> Opened {
        let mut settings = fake_only();
        let servers = settings["lsp"]["servers"].as_object_mut().unwrap();
        let fake = servers.remove("fake").unwrap();
        servers.insert("one".into(), fake.clone());
        servers.insert("two".into(), fake);
        let o = open_lsp(cx, settings, true, &Script::default());
        put(&o, &[("m.txt", "top\n")]);
        let given = scripts.clone();
        act(cx, &o, |s, _, cx| {
            let launch = move |def: &coris_lsp::defs::ServerDef| {
                given[usize::from(def.name == "two")].clone()
            };
            s.set_lsp_launcher(Launcher::Fake(Arc::new(launch)), cx)
        });
        open(cx, &o, "m.txt");
        for script in &scripts {
            received(cx, script, "textDocument/didOpen", 1);
        }
        wait(cx, "the servers", |cx| {
            cx.update(|cx| o.shell.read(cx).lsp.read(cx).registry.running() == 2)
        });
        o
    }

    /// R7: a server that hangs holds the other's entries for half a second.
    #[gpui_kit::test]
    fn a_hanging_server_does_not_hold_the_others_fixes(cx: &mut TestAppContext) {
        let one = able(Script::default().reply(
            ASK,
            json!([fix("Fix", "quickfix", json!({ "changes": {} }))]),
        ));
        let two = able(Script {
            hang: vec![ASK.into()],
            ..Script::default()
        });
        let o = open_two(cx, [one.clone(), two.clone()]);
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        received(cx, &one, ASK, 1);
        received(cx, &two, ASK, 1);
        assert!(!menu_open(cx, &o), "still waiting for the other");
        wait_menu(cx, &o);
        let items = items(cx, &o);
        assert_eq!(items, ["QUICK FIX", "Fix", "two did not answer in time"]);
    }

    /// FR-015, SC-005: typing goes on while a server hangs, and its answer
    /// for an old text opens nothing.
    #[gpui_kit::test]
    fn typing_goes_on_while_a_server_hangs(cx: &mut TestAppContext) {
        let (o, script) = open_problem(cx, |_| Script {
            hang: vec![ASK.into()],
            ..Script::default()
        });
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        received(cx, &script, ASK, 1);
        let mut slowest = Duration::ZERO;
        for _ in 0..20 {
            let start = Instant::now();
            cx.simulate_input(o.window.into(), "x");
            slowest = slowest.max(start.elapsed());
        }
        eprintln!("slowest key while a server hangs: {slowest:?}");
        assert!(shown(cx, &o).0.contains(&"x".repeat(20)));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "status-waiting"),
            "Looking for fixes\u{2026}"
        );
        click(cx, o.window, "status-waiting-cancel");
        wait(cx, "the cancel", |_| {
            !script.recorder.with("$/cancelRequest").is_empty()
        });
        assert!(!menu_open(cx, &o));
    }

    #[gpui_kit::test]
    fn a_crash_ends_the_wait_and_says_so(cx: &mut TestAppContext) {
        let (o, _) = open_problem(cx, |_| Script {
            crash_on: Some(ASK.into()),
            ..Script::default()
        });
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        wait(cx, "the message", |cx| {
            message(cx, &o).0 == "Nothing was changed"
        });
        assert!(cx.update(|cx| o.shell.read(cx).waiting.is_none()));
    }

    /// FR-007: nothing to ask, nothing to run.
    #[gpui_kit::test]
    fn a_read_only_file_and_servers_off_offer_nothing(cx: &mut TestAppContext) {
        let script = able(Script::default());
        let o = open_lsp(cx, fake_only(), true, &script);
        open(cx, &o, "a.txt");
        wait(cx, "the server", |cx| can(cx, &o, &QuickFix));
        assert!(can(cx, &o, &Refactor));
        open_read_only(cx, &o, "b.txt");
        assert!(!can(cx, &o, &QuickFix));

        let off = able(Script::default());
        let o = open_lsp(cx, json!({}), true, &off);
        open(cx, &o, "a.txt");
        assert!(!can(cx, &o, &QuickFix));
        press(cx, &o, fix_key());
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        assert!(off.recorder.messages().is_empty(), "no server started");

        // One that offers no actions leaves the items out.
        let mut some = caps();
        some.as_object_mut().unwrap().remove("codeActionProvider");
        let script = Script {
            capabilities: Some(some),
            ..Script::default()
        };
        let o = open_lsp(cx, fake_only(), true, &script);
        open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        assert!(!can(cx, &o, &QuickFix));
    }
}
