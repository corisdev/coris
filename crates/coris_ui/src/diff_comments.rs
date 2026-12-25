//! Line comments in a diff (`030` User Story 2): the gutter button and the
//! drag over line numbers, the comment field, the cards under their lines
//! and the bar that sends every draft as one message. The comments are the
//! session's (`coris_agent::Comments`); this module draws them and forwards
//! the user's input.

use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::rc::Rc;

use coris_agent::{Comment, CommentSide, CommentState, OutgoingMessage, SessionId};
use coris_git::{DiffLine, FileDiff, LineKind};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};

use crate::Shell;
use crate::diff_view::{DiffId, DiffKey, RowContext};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::chip;

/// The comment being written or edited, under its last line.
pub(crate) struct CommentField {
    tab: DiffId,
    session: SessionId,
    file: usize,
    path: PathBuf,
    side: CommentSide,
    lines: RangeInclusive<u32>,
    quote: String,
    /// The draft being edited, if any.
    editing: Option<u32>,
    input: Entity<TextareaState>,
}

/// A drag over line numbers in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommentDrag {
    tab: DiffId,
    file: usize,
    side: CommentSide,
    start: u32,
    end: u32,
}

/// What the rows of a diff need to draw comments.
pub(crate) struct CommentRows {
    /// Cards by file, side and the comment's last line.
    cards: HashMap<(usize, CommentSide, u32), Vec<Comment>>,
    /// Where the open field sits, and its input.
    field: Option<((usize, CommentSide, u32), Entity<TextareaState>)>,
    /// The range being dragged.
    drag: Option<(usize, CommentSide, RangeInclusive<u32>)>,
    /// Changes when anything drawn changes, so rows are measured again.
    pub(crate) signature: u64,
}

/// The side and number of a line, as a comment names it.
pub(crate) fn place(line: &DiffLine) -> Option<(CommentSide, u32)> {
    match line.kind {
        LineKind::Removed => line.old_no.map(|n| (CommentSide::Old, n)),
        _ => line.new_no.map(|n| (CommentSide::New, n)),
    }
}

/// The text of `lines` on `side` as the diff shows them now, or `None`
/// when any of them is not in it.
fn line_text(diff: &FileDiff, side: CommentSide, lines: &RangeInclusive<u32>) -> Option<String> {
    let mut found: Vec<(u32, &str)> = diff
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|l| {
            let n = match side {
                CommentSide::New => l.new_no,
                CommentSide::Old if l.kind != LineKind::Added => l.old_no,
                CommentSide::Old => None,
            }?;
            lines.contains(&n).then_some((n, l.text.as_str()))
        })
        .collect();
    found.sort_by_key(|(n, _)| *n);
    found.dedup_by_key(|(n, _)| *n);
    let wanted = (lines.end() - lines.start() + 1) as usize;
    (found.len() == wanted).then(|| {
        found
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// The gutter of a commentable line: the comment button on hover, and a
/// drag over the numbers for a range (`030` US2.1, US2.3). A press and
/// release on the same line comments on that line.
pub(crate) fn gutter(
    c: &RowContext,
    file: usize,
    at: usize,
    line: &DiffLine,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    c.comments.as_ref()?;
    let (side, n) = place(line)?;
    let tab = c.tab;
    Some(
        div()
            .id(id(format!("comment-add-{file}-{at}")))
            .absolute()
            .top_0()
            .left_0()
            .h(theme::code_line(theme::LINE_HEIGHT_CODE, theme::TEXT_BASE))
            .w(size(theme::LINE_NUMBER_WIDTH))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .opacity(0.)
                    .group_hover("diff-line", |s| s.opacity(1.))
                    .child(codicon(
                        Codicon::CommentDraft,
                        theme::ICON_SIZE_SMALL,
                        theme::PRIMARY,
                    )),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.comment_drag = Some(CommentDrag {
                        tab,
                        file,
                        side,
                        start: n,
                        end: n,
                    });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if let Some(drag) = &mut this.comment_drag
                    && drag.tab == tab
                    && drag.file == file
                    && drag.side == side
                    && drag.end != n
                {
                    drag.end = n;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.comment_open(window, cx)),
            )
            .test_support()
            .into_any_element(),
    )
}

/// `line` with the comment cards and the open field under it.
pub(crate) fn under(
    c: &RowContext,
    file: usize,
    lines: &[&DiffLine],
    row: AnyElement,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let Some(rows) = &c.comments else {
        return row;
    };
    let places: Vec<(CommentSide, u32)> = lines.iter().filter_map(|l| place(l)).collect();
    let dragged = rows.drag.as_ref().is_some_and(|(f, side, range)| {
        *f == file && places.iter().any(|(s, n)| s == side && range.contains(n))
    });
    let mut cards: Vec<AnyElement> = Vec::new();
    for (side, n) in &places {
        for comment in rows.cards.get(&(file, *side, *n)).into_iter().flatten() {
            cards.push(card(c.tab, comment, file, cx));
        }
        if let Some((at, input)) = &rows.field
            && *at == (file, *side, *n)
        {
            cards.push(field(input, cx));
        }
    }
    if cards.is_empty() && !dragged {
        return row;
    }
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .when(dragged, |d| d.bg(color(theme::PRIMARY_TINT)))
                .child(row),
        )
        .children(cards)
        .into_any_element()
}

fn card(tab: DiffId, comment: &Comment, file: usize, cx: &mut Context<Shell>) -> AnyElement {
    let sent = comment.state == CommentState::Sent;
    let cid = comment.id;
    div()
        .id(id(format!("comment-{cid}")))
        .mx(size(theme::SPACE_14))
        .my(size(theme::SPACE_6))
        .p(size(theme::SPACE_10))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .text_size(theme::text(theme::TEXT_SM))
        .when(sent, |d| d.opacity(0.55))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("You"),
                )
                .child(
                    div()
                        .id(id(format!("comment-place-{cid}")))
                        .aria_label(comment.place())
                        .text_color(color(theme::MUTED))
                        .child(comment.place())
                        .test_support(),
                )
                .child(div().flex_1())
                .when(!sent, |d| {
                    d.child(
                        div()
                            .id(id(format!("comment-edit-{cid}")))
                            .cursor_pointer()
                            .text_color(color(theme::PRIMARY))
                            .child("Edit")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.comment_edit(tab, cid, file, window, cx)
                            }))
                            .test_support(),
                    )
                    .child(div().text_color(color(theme::MUTED)).child("\u{b7}"))
                    .child(
                        div()
                            .id(id(format!("comment-delete-{cid}")))
                            .cursor_pointer()
                            .text_color(color(theme::PRIMARY))
                            .child("Delete")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.comment_delete(tab, cid, cx)
                            }))
                            .test_support(),
                    )
                }),
        )
        .child(
            div()
                .id(id(format!("comment-text-{cid}")))
                .aria_label(comment.text.clone())
                .text_color(color(theme::FOREGROUND))
                .child(comment.text.clone())
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

fn field(input: &Entity<TextareaState>, cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("comment-field")
        .mx(size(theme::SPACE_14))
        .my(size(theme::SPACE_6))
        .p(size(theme::SPACE_8))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::PRIMARY))
        .bg(color(theme::PANEL))
        .child(Textarea::new(input))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(size(theme::SPACE_8))
                .child(
                    chip()
                        .id("comment-cancel")
                        .cursor_pointer()
                        .child("Cancel")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.comment_field = None;
                            cx.notify();
                        }))
                        .test_support(),
                )
                .child(
                    chip()
                        .id("comment-save")
                        .cursor_pointer()
                        .child("Comment")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.comment_save(cx)))
                        .test_support(),
                ),
        )
        .test_support()
        .into_any_element()
}

/// The foot bar of a diff whose session has drafts: "<n> comments in <m>
/// files", Discard and "Send to <agent>" (`030` US2.4).
pub(crate) fn foot_bar(
    session: &SessionId,
    drafts: (usize, usize),
    agent: &str,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (n, m) = drafts;
    let text = format!(
        "{n} comment{} in {m} file{}",
        if n == 1 { "" } else { "s" },
        if m == 1 { "" } else { "s" }
    );
    let (discard, send) = (session.clone(), session.clone());
    div()
        .id("comments-bar")
        .flex_shrink_0()
        .h(theme::height(theme::DIFF_HEADER_HEIGHT))
        .px(size(theme::SPACE_14))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .bg(color(theme::PANEL))
        .border_t_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .id("comments-count")
                .flex_1()
                .aria_label(text.clone())
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(text)
                .test_support(),
        )
        .child(
            chip()
                .id("comments-discard")
                .cursor_pointer()
                .child("Discard")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.comments_discard(&discard, window, cx)
                }))
                .test_support(),
        )
        .child(
            chip()
                .id("comments-send")
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .child(format!("Send to {agent}"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.send_comments(&send, window, cx)
                }))
                .test_support(),
        )
        .into_any_element()
}

impl Shell {
    /// The session a diff tab's comments go to: a Review tab's own, or the
    /// one session working in the folder of a Source Control diff (R13).
    pub(crate) fn diff_owner(&self, tab: DiffId, cx: &App) -> Option<SessionId> {
        match &self.diffs.read(cx).tab(tab)?.key {
            DiffKey::Review { session, .. } => Some(session.clone()),
            DiffKey::File { root, .. } | DiffKey::Group { root, .. } => {
                self.agents.read(cx).owner_of(root)
            }
            _ => None,
        }
    }

    /// What the rows of tab `tab` draw for session `session`'s comments.
    pub(crate) fn comment_rows(
        &self,
        tab: DiffId,
        session: &SessionId,
        cx: &App,
    ) -> Option<Rc<CommentRows>> {
        let diffs = &self.diffs.read(cx).tab(tab)?.data.diffs;
        let comments = &self.agents.read(cx).session(session)?.comments;
        let mut cards: HashMap<(usize, CommentSide, u32), Vec<Comment>> = HashMap::new();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (file, diff) in diffs.iter().enumerate() {
            for c in comments.shown(&diff.path, |side, lines| line_text(diff, side, lines)) {
                (file, c.id, c.state == CommentState::Sent, &c.text).hash(&mut hasher);
                cards
                    .entry((file, c.side, *c.lines.end()))
                    .or_default()
                    .push(c.clone());
            }
        }
        let field = self
            .comment_field
            .as_ref()
            .filter(|f| f.tab == tab)
            .map(|f| ((f.file, f.side, *f.lines.end()), f.input.clone()));
        let drag = self
            .comment_drag
            .as_ref()
            .filter(|d| d.tab == tab)
            .map(|d| (d.file, d.side, d.start.min(d.end)..=d.start.max(d.end)));
        field.as_ref().map(|(at, _)| *at).hash(&mut hasher);
        drag.hash(&mut hasher);
        Some(Rc::new(CommentRows {
            cards,
            field,
            drag,
            signature: hasher.finish(),
        }))
    }

    /// The press ended: the comment field opens under the range's last
    /// line (`030` US2.2, US2.3).
    fn comment_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.comment_drag.take() else {
            return;
        };
        let lines = drag.start.min(drag.end)..=drag.start.max(drag.end);
        self.comment_field_at(drag.tab, drag.file, drag.side, lines, None, "", window, cx);
    }

    /// Opens the comment field on `lines` of file `file` of tab `tab`;
    /// `editing` a draft with its `text`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn comment_field_at(
        &mut self,
        tab: DiffId,
        file: usize,
        side: CommentSide,
        lines: RangeInclusive<u32>,
        editing: Option<u32>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.diff_owner(tab, cx) else {
            return;
        };
        let Some((path, quote)) = self.diffs.read(cx).tab(tab).and_then(|t| {
            let diff = t.data.diffs.get(file)?;
            Some((diff.path.clone(), line_text(diff, side, &lines)?))
        }) else {
            return;
        };
        let text = text.to_owned();
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .placeholder("Leave a comment")
                .auto_grow(3, 8);
            // The cursor goes after the text, to add to it.
            let last = text.rsplit('\n').next().unwrap_or_default();
            let end = gpui_kit::component::input::Position::new(
                text.matches('\n').count() as u32,
                last.encode_utf16().count() as u32,
            );
            state.set_value(text, window, cx);
            state.set_cursor_position(end, window, cx);
            state
        });
        let handle = gpui_kit::Focusable::focus_handle(input.read(cx), cx);
        window.focus(&handle, cx);
        self.comment_field = Some(CommentField {
            tab,
            session,
            file,
            path,
            side,
            lines,
            quote,
            editing,
            input,
        });
        cx.notify();
    }

    /// Comment: adds the draft, or changes the one being edited.
    pub(crate) fn comment_save(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.comment_field.take() else {
            return;
        };
        let text = field.input.read(cx).value().to_string();
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(&field.session) {
                let changed = match field.editing {
                    Some(id) => s.comments.edit(id, &text),
                    None => s
                        .comments
                        .add(field.path, field.side, field.lines, field.quote, &text)
                        .is_some(),
                };
                if changed {
                    a.mark_dirty(&field.session);
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    fn comment_edit(
        &mut self,
        tab: DiffId,
        comment: u32,
        file: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.diff_owner(tab, cx) else {
            return;
        };
        let Some((side, lines, text)) = self
            .agents
            .read(cx)
            .session(&session)
            .and_then(|s| s.comments.get(comment))
            .map(|c| (c.side, c.lines.clone(), c.text.clone()))
        else {
            return;
        };
        self.comment_field_at(tab, file, side, lines, Some(comment), &text, window, cx);
    }

    fn comment_delete(&mut self, tab: DiffId, comment: u32, cx: &mut Context<Self>) {
        let Some(session) = self.diff_owner(tab, cx) else {
            return;
        };
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(&session)
                && s.comments.delete(comment)
            {
                a.mark_dirty(&session);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Discard: asks first, then removes every draft of the session
    /// (`030` US2.5).
    pub(crate) fn comments_discard(
        &mut self,
        session: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = self
            .agents
            .read(cx)
            .session(session)
            .map_or(0, |s| s.comments.drafts().0);
        let shell = cx.entity().downgrade();
        let session = session.clone();
        crate::dialog::destructive(
            crate::dialog::Destructive {
                typed: None,
                title: format!("Discard {n} comment{}?", if n == 1 { "" } else { "s" }).into(),
                names: Vec::new(),
                consequence: "The comments you have not sent are removed.".into(),
                confirm: "Discard".into(),
                on_confirm: Rc::new(move |_, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.comment_field = None;
                            this.agents.update(cx, |a, cx| {
                                if let Some(s) = a.session_mut(&session) {
                                    s.comments.discard();
                                    a.mark_dirty(&session);
                                }
                                cx.notify();
                            });
                            cx.notify();
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// "Send to <agent>": every draft as one ordinary message; during a
    /// turn it joins the queue (`030` US2.6, US2.7).
    pub(crate) fn send_comments(
        &mut self,
        session: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .agents
            .read(cx)
            .session(session)
            .and_then(|s| s.comments.message())
        else {
            return;
        };
        let result = self.agents.update(cx, |a, cx| {
            let sent = a.send_message(session, OutgoingMessage::text(&text), false, cx);
            if sent.is_ok()
                && let Some(s) = a.session_mut(session)
            {
                s.comments.mark_sent();
                a.mark_dirty(session);
            }
            sent
        });
        if let Err(message) = result {
            crate::toast::show(crate::toast::Toast::error(message), window, cx);
        }
        cx.notify();
    }
}
