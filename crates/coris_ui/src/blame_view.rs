//! Git blame in the editor (`018` User Story 8, `EditorDetails.dc.html`
//! card 4): the 214 px gutter left of the line numbers, the blame of the
//! caret's line after its code, and the commit card.
//!
//! The editor has no hook for a gutter of this kind, so both are painted
//! here on canvases, row by row, at the bounds the editor laid its rows out
//! at (`row_bounds`), which follow scrolling and soft wraps. The blame
//! itself is `coris_git::Blame`, read off the UI thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use coris_git::{Blame, CommitId, GitError, age_ago, compact_age};
use gpui_kit::component::RopeExt as _;
use gpui_kit::component::input::EditorState;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, Entity, Font, Hsla,
    InteractiveElement as _, IntoElement, MouseMoveEvent, ParentElement as _, Pixels, Point,
    ShapedLine, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, TextAlign, TextRun, Window, anchored, canvas, deferred, div, fill, font,
    point, px, size as gsize,
};

use crate::diff_view::DiffKey;
use crate::editor::DocId;
use crate::lsp::{LspModel, line_message};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

/// The gutter's width and its columns (`EditorDetails.dc.html` card 4).
pub const GUTTER_WIDTH: f32 = 214.;
const BAR_WIDTH: f32 = 3.;
const AUTHOR_WIDTH: f32 = 92.;
const AGE_WIDTH: f32 = 44.;
const COLUMN_GAP: f32 = 8.;
const TEXT_SIZE: f32 = 11.5;
/// The inline blame starts this far after the end of the code.
const INLINE_GAP: f32 = 24.;
/// Edits wait this long before the blame is read again.
pub(crate) const EDIT_DELAY: Duration = Duration::from_millis(400);
/// The card stays this long after the pointer leaves the gutter, so it can be
/// reached.
const CARD_GRACE: Duration = Duration::from_millis(250);
/// The pointer rests this long on the inline blame before its card opens.
const INLINE_REST: Duration = Duration::from_millis(300);

/// Blame state the shell keeps.
#[derive(Default)]
pub struct BlameState {
    /// The gutter is shown (off by default; saved per workspace).
    pub gutter: bool,
    /// The last blame read for each open file, or why there is none.
    pub docs: HashMap<DocId, Result<Arc<Blame>, String>>,
    tasks: HashMap<DocId, Task<()>>,
    /// The commit card, while it is open.
    pub card: Option<Card>,
    card_hovered: bool,
    leave: Option<Task<()>>,
    /// The inline blame of this file and line may open its card: the pointer
    /// was off it since the last press and since the caret came to the line.
    armed: Option<(DocId, usize)>,
    /// Opens the inline blame's card once the pointer rested on it.
    rest: Option<Task<()>>,
    /// Repaints the gutter as the active editor scrolls.
    observed: Option<(DocId, Subscription)>,
}

/// The commit card over a gutter row.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub doc: DocId,
    pub line: usize,
    pub at: Point<Pixels>,
}

/// What the file view needs to draw blame.
#[derive(Clone)]
pub struct BlameView {
    /// The file, and who knows its problems: the inline blame stands after
    /// the message at the end of the line.
    pub path: PathBuf,
    pub lsp: Entity<LspModel>,
    pub blame: Option<Arc<Blame>>,
    pub gutter: bool,
    pub card: Option<Card>,
    /// Rows whose end says why a test failed (`077`): no blame there.
    pub taken: Vec<usize>,
}

/// Why blame is unavailable, in the words the toolbar shows.
fn reason(error: &GitError, name: &str) -> String {
    match error {
        GitError::NotCommitted(_) => format!("{name} is not committed yet"),
        GitError::Unsupported => "Blame is not available for this repository".into(),
        other => other.to_string(),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn ui_font(mono: bool, cx: &App) -> Font {
    let fonts = cx.global::<Fonts>();
    font(if mono {
        fonts.mono.clone()
    } else {
        fonts.ui.clone()
    })
}

fn hsla(token: u32) -> Hsla {
    color(token).into()
}

/// `text` shaped in the monospace font or the interface font.
fn shape(
    text: SharedString,
    mono: bool,
    font_size: f32,
    token: u32,
    window: &Window,
    cx: &App,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: ui_font(mono, cx),
        color: hsla(token),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(font_size), &[run], None)
}

/// Paints `text` at `origin` on one row of `height`, in the monospace font
/// or the interface font.
fn paint_text(
    text: impl Into<SharedString>,
    mono: bool,
    token: u32,
    origin: Point<Pixels>,
    height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let text = text.into();
    if text.is_empty() {
        return;
    }
    let line = shape(text, mono, TEXT_SIZE, token, window, cx);
    let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
}

/// `text` cut to `chars` characters, with "…" when cut.
fn clip(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(chars.saturating_sub(1)).collect();
        out.push('\u{2026}');
        out
    }
}

/// The visible rows with their bounds, as the editor last laid them out.
fn rows(state: &Entity<EditorState>, cx: &App) -> Vec<(usize, Bounds<Pixels>)> {
    let state = state.read(cx);
    let Some(range) = state.visible_row_range() else {
        return Vec::new();
    };
    range
        .filter_map(|row| state.row_bounds(row).map(|b| (row, b)))
        .collect()
}

/// The gutter: a canvas painting each visible row, and the pointer listener
/// that opens the card.
pub fn gutter(
    id: DocId,
    state: &Entity<EditorState>,
    blame: Option<Arc<Blame>>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let paint_state = state.clone();
    let hover_state = state.clone();
    div()
        .id("blame-gutter")
        .w(size(GUTTER_WIDTH))
        .h_full()
        .flex_shrink_0()
        .border_r_1()
        .border_color(color(theme::BORDER))
        .child(painted_rows(paint_state, blame))
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            let row = rows(&hover_state, cx)
                .into_iter()
                .find(|(_, b)| b.top() <= event.position.y && event.position.y < b.bottom());
            this.blame_hover(id, row, event.position.x, cx);
            // The editor's own listener would take it for a move off the
            // inline text.
            cx.stop_propagation();
        }))
        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
            if !*hovered {
                this.blame_leave(window, cx);
            }
        }))
        .test_support()
        .into_any_element()
}

/// The gutter's rows: each line's age bar, and its author, age and commit
/// where a run of lines of one commit starts. Also the merge editor's
/// Incoming and Current panes (`032` US6.6).
pub(crate) fn painted_rows(
    paint_state: Entity<EditorState>,
    blame: Option<Arc<Blame>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let Some(blame) = &blame else {
                return;
            };
            let line_height = paint_state.read(cx).line_height().unwrap_or(px(21.));
            let now = now();
            for (row, row_bounds) in rows(&paint_state, cx) {
                let top = row_bounds.top();
                let strength = blame.strength(row);
                if strength > 0. {
                    let mut bar = hsla(theme::PRIMARY);
                    bar.a = strength;
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.left(), top),
                            gsize(px(BAR_WIDTH), row_bounds.size.height),
                        ),
                        bar,
                    ));
                }
                if !blame.starts_run(row) {
                    continue;
                }
                let x = bounds.left() + px(BAR_WIDTH + COLUMN_GAP);
                match blame.commit(row) {
                    Some(commit) => {
                        paint_text(
                            clip(&commit.author, 12),
                            true,
                            theme::MUTED,
                            point(x, top),
                            line_height,
                            window,
                            cx,
                        );
                        let x = x + px(AUTHOR_WIDTH + COLUMN_GAP);
                        paint_text(
                            compact_age(commit.time, now),
                            true,
                            theme::SUBTLE,
                            point(x, top),
                            line_height,
                            window,
                            cx,
                        );
                        paint_text(
                            commit.short_id.clone(),
                            true,
                            theme::SUBTLE,
                            point(x + px(AGE_WIDTH + COLUMN_GAP), top),
                            line_height,
                            window,
                            cx,
                        );
                    }
                    None => paint_text(
                        "Not committed yet",
                        true,
                        theme::SUBTLE,
                        point(x, top),
                        line_height,
                        window,
                        cx,
                    ),
                }
            }
        },
    )
    .size_full()
}

/// The blame of the caret's line: the line, its text shaped as the code is,
/// and the bounds it is painted at, after the code and what a language server
/// says there.
fn inline_text(
    state: &Entity<EditorState>,
    view: &BlameView,
    font_size: f32,
    window: &Window,
    cx: &App,
) -> Option<(usize, ShapedLine, Bounds<Pixels>)> {
    let blame = view.blame.as_ref()?;
    let line = state.read(cx).cursor_position().line as usize;
    if view.taken.contains(&line) {
        return None;
    }
    let text = match blame.commit(line) {
        Some(c) => format!(
            "{}, {} \u{b7} {}",
            c.author,
            age_ago(c.time, now()),
            c.summary
        ),
        None if blame.is_uncommitted(line) => "Not committed yet".into(),
        None => return None,
    };
    let end = after_line(state, view, line, font_size, window, cx)?;
    let shaped = shape(text.into(), true, font_size, theme::SUBTLE, window, cx);
    let height = state.read(cx).line_height().unwrap_or(px(21.));
    let at = point(end.x + px(INLINE_GAP), end.y);
    let bounds = Bounds::new(at, gsize(shaped.width, height));
    Some((line, shaped, bounds))
}

/// Where a line ends, with what a language server says there.
pub(crate) fn after_line(
    state: &Entity<EditorState>,
    view: &BlameView,
    line: usize,
    font_size: f32,
    window: &Window,
    cx: &App,
) -> Option<Point<Pixels>> {
    let s = state.read(cx);
    let end = s.text().line_end_offset(line);
    let end = s.range_to_bounds(&(end..end))?;
    // The editor paints the message right after the code, a space before it.
    let message = line_message(&view.lsp.read(cx).registry, &view.path, line);
    let message = message.map_or(px(0.), |message| {
        let text = format!(" {message}").into();
        shape(text, true, font_size, theme::SUBTLE, window, cx).width
    });
    Some(point(end.right() + message, end.top()))
}

/// The blame of the caret's line, after its code in subtle text.
pub fn inline(state: &Entity<EditorState>, view: &BlameView, font_size: f32) -> AnyElement {
    let (state, view) = (state.clone(), view.clone());
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            if let Some((_, shaped, bounds)) = inline_text(&state, &view, font_size, window, cx) {
                let height = bounds.size.height;
                let _ = shaped.paint(bounds.origin, height, TextAlign::Left, None, window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The commit card: author, hash, summary, age and its three actions.
pub fn card(card: &Card, blame: &Blame, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let line = card.line;
    let body = match blame.commit(line) {
        Some(commit) => {
            let (id, hash) = (commit.id.clone(), commit.id.0.clone());
            let action = |el: &'static str, label: &'static str| {
                div()
                    .id(el)
                    .cursor_pointer()
                    .text_color(color(theme::PRIMARY))
                    .child(label)
                    .test_support()
            };
            let doc = card.doc;
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .size(size(theme::DOT_SIZE))
                                .rounded_full()
                                .bg(color(theme::PRIMARY)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(commit.author.clone()),
                        )
                        .child(
                            div()
                                .font_family(Fonts::mono(cx))
                                .text_size(theme::code(theme::TEXT_BASE))
                                .text_color(color(theme::MUTED))
                                .child(commit.short_id.clone()),
                        ),
                )
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(commit.summary.clone()),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(age_ago(commit.time, now())),
                )
                .child(
                    div()
                        .mt(size(theme::SPACE_4))
                        .flex()
                        .gap(size(theme::SPACE_12))
                        .text_size(theme::text(theme::TEXT_SM))
                        .child(action("blame-open-graph", "Open in Git Graph").on_click({
                            let id = id.clone();
                            cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.blame_open_graph(doc, id.clone(), window, cx)
                            })
                        }))
                        .child(action("blame-show-changes", "Show changes").on_click({
                            let id = id.clone();
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.blame_show_changes(doc, id.clone(), cx)
                            })
                        }))
                        .child(action("blame-copy-hash", "Copy hash").on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()));
                                this.blame.card = None;
                                cx.notify();
                            },
                        ))),
                )
        }
        None if blame.is_uncommitted(line) => div()
            .text_color(color(theme::MUTED))
            .child("Not committed yet"),
        None => return None,
    };
    Some(
        deferred(
            anchored().position(card.at).child(
                div()
                    .id("blame-card")
                    .w(size(theme::BLAME_CARD_WIDTH))
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_POPOVER))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::ELEVATED))
                    .shadow_lg()
                    .occlude()
                    .text_size(theme::text(theme::TEXT_BASE))
                    .text_color(color(theme::FOREGROUND))
                    .child(body)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.blame.card_hovered = *hovered;
                        if !*hovered {
                            this.blame.card = None;
                            cx.notify();
                        }
                    }))
                    .test_support(),
            ),
        )
        .into_any_element(),
    )
}

impl Shell {
    /// What the file view draws for blame of `id`.
    pub(crate) fn blame_view(&self, id: DocId, cx: &App) -> BlameView {
        let doc = self.editors.read(cx).doc(id);
        BlameView {
            path: doc.map(|d| d.path.clone()).unwrap_or_default(),
            lsp: self.lsp.clone(),
            blame: self
                .blame
                .docs
                .get(&id)
                .and_then(|r| r.as_ref().ok().cloned()),
            gutter: self.blame.gutter,
            card: self.blame.card.clone().filter(|c| c.doc == id),
            taken: self.test_failure_rows(id, cx),
        }
    }

    /// Why blame is unavailable for `id`, once it was tried.
    pub(crate) fn blame_unavailable(&self, id: DocId) -> Option<String> {
        self.blame
            .docs
            .get(&id)
            .and_then(|r| r.as_ref().err().cloned())
    }

    /// Reads the blame of open file `id` again, after `delay`; a newer call
    /// replaces a waiting one. The text shown is blamed, unsaved edits
    /// included (FR-021).
    pub(crate) fn refresh_blame(&mut self, id: DocId, delay: Duration, cx: &mut Context<Self>) {
        let (path, buffer) = {
            let editors = self.editors.read(cx);
            let Some(doc) = editors.doc(id) else {
                return;
            };
            // The text as shown, so lines changed on disk or in the buffer
            // since HEAD read "Not committed yet".
            let buffer = editors.text(id, cx);
            (doc.path.clone(), buffer)
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let Some((_, repo, rel)) = self.blame_repo(id, cx) else {
            self.blame
                .docs
                .insert(id, Err(format!("{name} is not in a git repository")));
            self.blame.tasks.remove(&id);
            cx.notify();
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let read = cx
                .background_executor()
                .spawn(async move { repo.blame(&rel, buffer.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.blame.tasks.remove(&id);
                if this.editors.read(cx).doc(id).is_none() {
                    return;
                }
                let result = read.map(Arc::new).map_err(|e| reason(&e, &name));
                this.blame.docs.insert(id, result);
                cx.notify();
            })
            .ok();
        });
        self.blame.tasks.insert(id, task);
    }

    /// The active file changed, or its repository's status was read again:
    /// its blame is read once it is shown.
    pub(crate) fn blame_active(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let CenterTab::File(id) = self.center else {
            return;
        };
        // A read already on its way is not restarted: status reads can come
        // faster than a large file's blame.
        let waiting = self.blame.tasks.contains_key(&id);
        if !waiting && (fresh || !self.blame.docs.contains_key(&id)) {
            self.refresh_blame(id, Duration::ZERO, cx);
        }
        // Repaint the gutter and the inline text as the editor scrolls.
        if self.blame.observed.as_ref().map(|(d, _)| *d) != Some(id)
            && let Some(state) = self.editors.read(cx).doc(id).map(|d| d.state.clone())
        {
            let sub = cx.observe(&state, |_, _, cx| cx.notify());
            self.blame.observed = Some((id, sub));
        }
    }

    /// A buffer was edited: its blame follows after a pause.
    pub(crate) fn blame_edited(&mut self, id: DocId, cx: &mut Context<Self>) {
        if self.blame.docs.contains_key(&id) {
            self.refresh_blame(id, EDIT_DELAY, cx);
        }
    }

    /// Drops the blame of files no longer open.
    pub(crate) fn blame_prune(&mut self, cx: &App) {
        let editors = self.editors.read(cx);
        self.blame.docs.retain(|id, _| editors.doc(*id).is_some());
        self.blame.tasks.retain(|id, _| editors.doc(*id).is_some());
        if self
            .blame
            .card
            .as_ref()
            .is_some_and(|c| editors.doc(c.doc).is_none())
        {
            self.blame.card = None;
        }
    }

    /// "Toggle File Blame": shows or hides the gutter, for the workspace.
    pub(crate) fn toggle_file_blame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_doc()
            && let Some(reason) = self.blame_unavailable(id)
            && !self.blame.gutter
        {
            crate::toast::show(crate::toast::Toast::note(reason), window, cx);
            return;
        }
        self.blame.gutter = !self.blame.gutter;
        self.blame.card = None;
        self.save_layout(cx);
        cx.notify();
    }

    /// A pointer move over the code. Resting on the inline blame text itself
    /// opens the card, once the pointer was off that text since the last
    /// press and since the caret came to the line; elsewhere a card goes.
    pub(crate) fn blame_hover_code(
        &mut self,
        doc: DocId,
        state: &Entity<EditorState>,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A drag, a selection say, opens nothing.
        if event.pressed_button.is_some() {
            return;
        }
        let font_size = self.editors.read(cx).font_size();
        let spot = inline_text(state, &self.blame_view(doc, cx), font_size, window, cx)
            .map(|(line, _, bounds)| (line, bounds));
        match spot.filter(|(_, b)| b.contains(&event.position)) {
            Some((line, bounds)) if self.blame.armed == Some((doc, line)) => {
                if self.blame.card.is_some() {
                    self.blame_hover(doc, Some((line, bounds)), event.position.x, cx);
                } else if self.blame.rest.is_none() {
                    let x = event.position.x;
                    self.blame.rest = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(INLINE_REST).await;
                        this.update(cx, |this, cx| {
                            this.blame.rest = None;
                            this.blame_hover(doc, Some((line, bounds)), x, cx);
                        })
                        .ok();
                    }));
                }
                return;
            }
            Some(_) => {}
            None => {
                self.blame.rest = None;
                self.blame.armed = spot.map(|(line, _)| (doc, line));
            }
        }
        if self.blame.card.is_some() && self.blame.leave.is_none() {
            self.blame_leave(window, cx);
        }
    }

    /// A press in the code: the card goes, and the inline blame waits for the
    /// pointer to leave it before it opens again.
    pub(crate) fn blame_press(&mut self, cx: &mut Context<Self>) {
        self.blame.armed = None;
        self.blame.rest = None;
        if self.blame.card.take().is_some() {
            cx.notify();
        }
    }

    fn blame_hover(
        &mut self,
        doc: DocId,
        row: Option<(usize, Bounds<Pixels>)>,
        x: Pixels,
        cx: &mut Context<Self>,
    ) {
        self.blame.leave = None;
        let Some((line, bounds)) = row else {
            return;
        };
        let blame = self.blame.docs.get(&doc).and_then(|r| r.as_ref().ok());
        let known = blame.is_some_and(|b| b.commit(line).is_some() || b.is_uncommitted(line));
        if !known {
            return;
        }
        // One card per run of lines: it moves only to another commit.
        let same = self.blame.card.as_ref().is_some_and(|c| {
            c.doc == doc
                && blame.is_some_and(|b| {
                    b.commit(c.line).map(|c| &c.id) == b.commit(line).map(|c| &c.id)
                })
        });
        if same {
            return;
        }
        self.blame.card = Some(Card {
            doc,
            line,
            at: point(x + px(12.), bounds.bottom()),
        });
        cx.notify();
    }

    fn blame_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.blame.leave = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(CARD_GRACE).await;
            this.update(cx, |this, cx| {
                if !this.blame.card_hovered {
                    this.blame.card = None;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Copy Remote URL + Line (`057` FR-007): the web page of open file
    /// `doc` on its repository's default remote, at the HEAD commit, with
    /// the selected lines, or the cursor's. A toast says what went wrong.
    pub(crate) fn copy_remote_url(
        &mut self,
        doc: DocId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = self.editors.read(cx).selected_lines(doc, cx);
        let Some((_, repo, rel)) = self.blame_repo(doc, cx) else {
            let text = "The file is not in a git repository";
            crate::toast::show(crate::toast::Toast::error(text), window, cx);
            return;
        };
        let read = cx.background_executor().spawn(async move {
            let remotes = repo.remotes().map_err(|e| e.to_string())?;
            let remote = remotes
                .iter()
                .find(|r| r.default)
                .or(remotes.first())
                .ok_or("The repository has no remote")?;
            let head = repo
                .head_commit()
                .map_err(|e| e.to_string())?
                .ok_or("The repository has no commit yet")?;
            coris_git::remote_file_url(&remote.fetch_url, &head.0, &rel, lines)
                .ok_or_else(|| format!("{} is not a web address", remote.name))
        });
        cx.spawn_in(window, async move |_, cx| {
            let result = read.await;
            cx.update(|window, cx| {
                let toast = match result {
                    Ok(url) => {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(url));
                        crate::toast::Toast::note("Copied the remote URL")
                    }
                    Err(error) => crate::toast::Toast::error(error),
                };
                crate::toast::show(toast, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The repository block holding open file `doc`, and the file's path in
    /// it. Paths are compared resolved, so a symlinked or relative folder
    /// still matches its repository.
    pub(crate) fn blame_repo(
        &self,
        doc: DocId,
        cx: &App,
    ) -> Option<(usize, Arc<dyn coris_git::Repository>, std::path::PathBuf)> {
        let resolve =
            |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let path = resolve(&self.editors.read(cx).doc(doc)?.path);
        let git = self.git.read(cx);
        let (ix, root, block) = git
            .repos
            .iter()
            .enumerate()
            .map(|(ix, b)| (ix, resolve(&b.root), b))
            .filter(|(_, root, _)| path.starts_with(root))
            .max_by_key(|(_, root, _)| root.components().count())?;
        let rel = path.strip_prefix(&root).ok()?.to_path_buf();
        Some((ix, block.repo.clone(), rel))
    }

    fn blame_open_graph(
        &mut self,
        doc: DocId,
        id: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.blame.card = None;
        let Some((repo, _, _)) = self.blame_repo(doc, cx) else {
            return;
        };
        self.open_graph(repo, cx);
        let name = id.0.chars().take(7).collect();
        self.graph_reveal(id, name, window, cx);
    }

    fn blame_show_changes(&mut self, doc: DocId, id: CommitId, cx: &mut Context<Self>) {
        self.blame.card = None;
        let Some((repo, _, path)) = self.blame_repo(doc, cx) else {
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
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Bounds, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px,
    };

    use super::clip;
    use crate::agent_sessions::window_tests::wait_until;
    use crate::editor::DocId;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, present, with};

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=Ann", "-c", "user.email=ann@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    fn repo(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        write(proj, "a.rs", "fn a() {}\nfn b() {}\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "add a and b"]);
    }

    fn blamed(cx: &mut TestAppContext, o: &Opened) -> Option<Result<(), String>> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .blame
                .docs
                .get(&DocId(1))
                .map(|r| r.as_ref().map(drop).map_err(Clone::clone))
        })
    }

    /// `057` FR-007: the tab menu copies the file's page on its remote at
    /// HEAD, with the selected lines.
    #[gpui_kit::test]
    fn copy_remote_url_links_the_selected_lines(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            repo(proj);
            git(
                proj,
                &["remote", "add", "origin", "git@github.com:acme/api.git"],
            );
        });
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the repository", |cx| {
            cx.update(|cx| o.shell.read(cx).blame_repo(DocId(1), cx).is_some())
        });
        let head = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(o.dir.path().join("proj"))
            .output()
            .unwrap();
        let head = String::from_utf8(head.stdout).unwrap().trim().to_owned();
        let copy = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| w.right_click("center-tab-file-1", cx));
            cx.run_until_parked();
            click(cx, o.window, "tab-menu-copy-remote-url");
            wait_until(cx, "the copy", |cx| {
                cx.read_from_clipboard()
                    .and_then(|c| c.text())
                    .is_some_and(|t| t.starts_with("https://"))
            });
            cx.read_from_clipboard().and_then(|c| c.text()).unwrap()
        };
        let base = format!("https://github.com/acme/api/blob/{head}/a.rs");
        assert_eq!(copy(cx), format!("{base}#L1"));

        // Both lines selected, the second through its end.
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            let state = shell
                .read(cx)
                .editors
                .read(cx)
                .doc(DocId(1))
                .unwrap()
                .state
                .clone();
            state.update(cx, |s, cx| s.select_all(w, cx));
        });
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
        assert_eq!(copy(cx), format!("{base}#L1-L2"));
    }

    #[gpui_kit::test]
    fn the_gutter_shows_blame_and_its_card_copies_the_hash(cx: &mut TestAppContext) {
        let o = open_proj(cx, repo);
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the blame", |cx| {
            // The repository may be found after the file opened.
            blamed(cx, &o) == Some(Ok(()))
        });
        assert!(!present(cx, o.window, "blame-gutter"), "off by default");
        click(cx, o.window, "blame-toggle");
        assert!(present(cx, o.window, "blame-gutter"));

        // The pointer over the first row opens the commit card.
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            w.render_frame(cx);
            let gutter = w.find("blame-gutter").bounds();
            let state = shell
                .read(cx)
                .editors
                .read(cx)
                .doc(DocId(1))
                .unwrap()
                .state
                .clone();
            let row = state.read(cx).row_bounds(0).expect("row 0 is laid out");
            let at = point(gutter.left() + px(20.), row.top() + px(2.));
            let event = MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            w.dispatch_event(event.to_platform_input(), cx);
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "blame-card"));
        click(cx, o.window, "blame-copy-hash");
        let hash = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
        assert_eq!(hash.len(), 40, "{hash}");

        // An unsaved line is not committed yet; the others keep their commit.
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(DocId(1))
                .unwrap()
                .state
                .clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| {
                s.set_cursor_position(gpui_kit::component::input::Position::new(0, 0), window, cx);
                s.insert("// new\n", window, cx);
            })
        })
        .unwrap();
        cx.executor().advance_clock(super::EDIT_DELAY * 2);
        let shell = o.shell.clone();
        wait_until(cx, "the blame of the edit", move |cx| {
            cx.update(|cx| {
                let s = shell.read(cx);
                s.blame.docs.get(&DocId(1)).is_some_and(|r| {
                    r.as_ref()
                        .is_ok_and(|b| b.is_uncommitted(0) && b.commit(1).is_some())
                })
            })
        });

        // Off again; the choice is saved with the workspace.
        click(cx, o.window, "blame-toggle");
        assert!(!present(cx, o.window, "blame-gutter"));
    }

    /// The bounds the inline blame of the caret's line is painted at, and
    /// a point in the code left of it on its row.
    fn inline_spot(cx: &mut TestAppContext, o: &Opened) -> (Bounds<Pixels>, Point<Pixels>) {
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            let shell = shell.read(cx);
            let state = shell.editors.read(cx).doc(DocId(1)).unwrap().state.clone();
            let view = shell.blame_view(DocId(1), cx);
            let (_, _, bounds) =
                super::inline_text(&state, &view, crate::theme::TEXT_BASE, w, cx).unwrap();
            let code = point(bounds.left() - px(40.), bounds.top() + px(2.));
            (bounds, code)
        })
    }

    /// `075`: a problem's message stands at the end of the line too.
    #[gpui_kit::test]
    fn the_inline_blame_stands_after_a_problems_message(cx: &mut TestAppContext) {
        use crate::lsp::tests::{act, fake_only, wait};
        let script = coris_lsp::testing::Script::default().publish(
            "a.txt",
            serde_json::json!([{ "message": "a long message of a problem", "severity": 1,
                "range": { "start": { "line": 0, "character": 0 },
                           "end": { "line": 0, "character": 1 } } }]),
        );
        let o = open_proj(cx, |proj| {
            write(proj, "a.txt", "hello\n");
            repo(proj);
            let user = fake_only().to_string();
            write(&proj.parent().unwrap().join("user"), "settings.json", &user);
        });
        let root = o.proj();
        act(cx, &o, move |shell, _, cx| {
            shell.trust_with_lsp(&root, cx);
            let start = move |_: &_| script.clone();
            shell.set_lsp_launcher(coris_lsp::Launcher::Fake(super::Arc::new(start)), cx);
        });
        click(cx, o.window, "files-row-proj-a.txt");
        wait_until(cx, "the blame", |cx| blamed(cx, &o) == Some(Ok(())));
        let letters = " a long message of a problem".len() as f32;
        wait(cx, "the message", |cx| {
            let blame = inline_spot(cx, &o).0.left();
            let shell = o.shell.clone();
            let code = with(cx, o.window, move |_, cx| {
                let doc = shell.read(cx).editors.read(cx).doc(DocId(1)).unwrap();
                doc.state.read(cx).range_to_bounds(&(5..5)).unwrap().right()
            });
            blame > code + px(super::INLINE_GAP + letters * 5.)
        });
    }

    fn move_to(cx: &mut TestAppContext, o: &Opened, position: Point<Pixels>) {
        with(cx, o.window, move |w, cx| {
            let event = MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            w.dispatch_event(event.to_platform_input(), cx);
        });
        cx.run_until_parked();
    }

    /// Lets the pointer rest where it is.
    fn rest(cx: &mut TestAppContext) {
        cx.executor().advance_clock(super::INLINE_REST * 2);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_inline_blame_opens_the_card_without_the_gutter(cx: &mut TestAppContext) {
        let o = open_proj(cx, repo);
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the blame", |cx| blamed(cx, &o) == Some(Ok(())));
        let (bounds, code) = inline_spot(cx, &o);
        move_to(cx, &o, code);
        move_to(cx, &o, bounds.center());
        assert!(!present(cx, o.window, "blame-card"), "only once it rests");
        rest(cx);
        assert!(!present(cx, o.window, "blame-gutter"));
        assert!(present(cx, o.window, "blame-card"));
    }

    #[gpui_kit::test]
    fn only_the_inline_blame_text_opens_the_card(cx: &mut TestAppContext) {
        let o = open_proj(cx, repo);
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the blame", |cx| blamed(cx, &o) == Some(Ok(())));
        let (bounds, code) = inline_spot(cx, &o);
        move_to(cx, &o, code);
        // Past its end on the same row.
        move_to(cx, &o, point(bounds.right() + px(8.), bounds.center().y));
        rest(cx);
        assert!(!present(cx, o.window, "blame-card"));
        // Between the code and the text.
        move_to(cx, &o, point(bounds.left() - px(8.), bounds.center().y));
        rest(cx);
        assert!(!present(cx, o.window, "blame-card"));
    }

    #[gpui_kit::test]
    fn a_click_opens_the_card_only_once_the_pointer_left_and_came_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, repo);
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the blame", |cx| blamed(cx, &o) == Some(Ok(())));
        let (bounds, code) = inline_spot(cx, &o);
        move_to(cx, &o, code);

        // A click past the end of the second line puts the caret there, and
        // its inline blame under the pointer.
        let row = bounds.size.height;
        let at = point(bounds.left() + px(4.), bounds.center().y + row);
        click_at(cx, &o, at);
        let (bounds, code) = inline_spot(cx, &o);
        assert!(bounds.contains(&at), "{bounds:?} holds {at:?}");
        move_to(cx, &o, bounds.center());
        rest(cx);
        assert!(!present(cx, o.window, "blame-card"), "not after a click");

        // Off the text and back on it, it opens.
        move_to(cx, &o, code);
        move_to(cx, &o, bounds.center());
        rest(cx);
        assert!(present(cx, o.window, "blame-card"));

        // A click on the text, the caret staying on its line, closes it; it
        // stays closed until the pointer left the text.
        click_at(cx, &o, bounds.center());
        assert!(!present(cx, o.window, "blame-card"));
        move_to(cx, &o, bounds.center() + point(px(2.), px(0.)));
        rest(cx);
        assert!(!present(cx, o.window, "blame-card"), "not after a click");
        move_to(cx, &o, code);
        move_to(cx, &o, bounds.center());
        rest(cx);
        assert!(present(cx, o.window, "blame-card"));
    }

    fn click_at(cx: &mut TestAppContext, o: &Opened, position: Point<Pixels>) {
        with(cx, o.window, move |w, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            w.dispatch_event(down.to_platform_input(), cx);
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            w.dispatch_event(up.to_platform_input(), cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_file_outside_git_says_why_it_has_no_blame(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "x\n"));
        click(cx, o.window, "files-row-proj-a.rs");
        wait_until(cx, "the reason", |cx| blamed(cx, &o).is_some());
        assert_eq!(
            blamed(cx, &o),
            Some(Err("a.rs is not in a git repository".into()))
        );
        click(cx, o.window, "blame-toggle");
        assert!(!present(cx, o.window, "blame-gutter"), "it stays off");
    }

    #[test]
    fn long_authors_are_cut() {
        assert_eq!(clip("Ann", 12), "Ann");
        assert_eq!(clip("Bartholomew Smith", 12), "Bartholomew\u{2026}");
    }
}
