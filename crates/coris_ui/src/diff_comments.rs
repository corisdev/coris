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

use coris_agent::findings::{Level, State};
use coris_agent::{
    Comment, CommentSide, CommentState, Finding, FindingRef, OutgoingMessage, SessionId,
};
use coris_git::{DiffLine, FileDiff, LineKind};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::agent_sessions::findings::{Walk, can_fix, shows_line};
use crate::diff_view::{CodePlace, DiffId, DiffKey, RowContext};
use crate::git_panel::OpenDiff;
use crate::icons::{Codicon, codicon};
use crate::review_card::{Look, button, level_color, level_mark};
use crate::theme::{self, color, size};
use crate::widgets::chip;
use crate::{CenterTab, Shell};

/// The focus of the header a walk is at, among those of the cards.
const WALK: &str = "walk";
/// The rows left above a line that is brought into view.
const LINES_BEFORE: usize = 4;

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
    marks: Marks,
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
    let mut places: Vec<(CommentSide, u32)> = lines.iter().filter_map(|l| place(l)).collect();
    // Split has an unchanged line in both halves.
    places.dedup();
    let dragged = rows.drag.as_ref().is_some_and(|(f, side, range)| {
        *f == file && places.iter().any(|(s, n)| s == side && range.contains(n))
    });
    let mut cards: Vec<AnyElement> = Vec::new();
    let mut folded: Vec<&Mark> = Vec::new();
    for (side, n) in &places {
        if *side == CommentSide::New {
            for mark in rows.marks.lines.get(&(file, *n)).into_iter().flatten() {
                match mark.open {
                    true => cards.push(finding_card(c.tab, mark, file, cx)),
                    false => folded.push(mark),
                }
            }
        }
        for comment in rows.cards.get(&(file, *side, *n)).into_iter().flatten() {
            cards.push(card(c.tab, comment, file, cx));
        }
        if let Some((at, input)) = &rows.field
            && *at == (file, *side, *n)
        {
            cards.push(field(input, cx));
        }
    }
    if cards.is_empty() && folded.is_empty() && !dragged {
        return row;
    }
    let split = lines.len() > 1;
    let folded = folded.into_iter().enumerate();
    let folded: Vec<AnyElement> = folded.map(|(n, m)| folded_mark(m, n, split, cx)).collect();
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .relative()
                .when(dragged, |d| d.bg(color(theme::PRIMARY_TINT)))
                .child(row)
                .children(folded),
        )
        .children(cards)
        .into_any_element()
}

/// The colored edge that tells whose card it is: the user's blue, the
/// agent's orange.
fn edge(token: u32) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(size(theme::REVIEW_EDGE))
        .bg(color(token))
}

fn card(tab: DiffId, comment: &Comment, file: usize, cx: &mut Context<Shell>) -> AnyElement {
    let sent = comment.state == CommentState::Sent;
    let cid = comment.id;
    div()
        .id(id(format!("comment-{cid}")))
        .relative()
        .child(edge(theme::PRIMARY))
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

/// A finding of a code review where its line is in a diff (`087`).
struct Mark {
    session: SessionId,
    at: FindingRef,
    title: String,
    level: Option<Level>,
    /// `None` when it stands above the file's first change.
    line: Option<u32>,
    state: State,
    can_fix: bool,
    open: bool,
    agent: String,
    walk: Option<WalkAt>,
}

/// The header of the finding a walk is at.
struct WalkAt {
    /// "1 of 3"; `None` for one that no longer counts.
    place: Option<(usize, usize)>,
    back: bool,
    on: bool,
    focus: FocusHandle,
}

impl std::hash::Hash for Mark {
    fn hash<H: std::hash::Hasher>(&self, to: &mut H) {
        (&self.at, self.open, self.state.text()).hash(to);
        let walk = self.walk.as_ref();
        walk.map(|w| (w.place, w.back, w.on)).hash(to);
    }
}

impl Mark {
    fn name(&self, part: &str) -> ElementId {
        id(format!(
            "mark-{part}-{}-{}",
            self.at.review, self.at.finding
        ))
    }
}

/// `row`, the header of a change, with the findings of the file as a whole
/// above it.
pub(crate) fn above(
    c: &RowContext,
    file: usize,
    hunk: usize,
    row: AnyElement,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let marks = c
        .comments
        .as_ref()
        .and_then(|r| r.marks.tops.get(&(file, hunk)));
    let Some(marks) = marks else { return row };
    let (open, folded): (Vec<&Mark>, Vec<&Mark>) = marks.iter().partition(|m| m.open);
    let folded = folded.into_iter().enumerate();
    let folded: Vec<AnyElement> = folded.map(|(n, m)| folded_mark(m, n, false, cx)).collect();
    let open: Vec<AnyElement> = open
        .into_iter()
        .map(|m| finding_card(c.tab, m, file, cx))
        .collect();
    div()
        .w_full()
        .flex()
        .flex_col()
        .children(open)
        .child(div().relative().child(row).children(folded))
        .into_any_element()
}

/// The mark beside a line; a click opens the finding.
fn folded_mark(mark: &Mark, n: usize, split: bool, cx: &mut Context<Shell>) -> AnyElement {
    let (session, at) = (mark.session.clone(), mark.at.clone());
    let title: SharedString = mark.title.clone().into();
    let level = mark.level.map_or("", Level::word);
    div()
        .id(mark.name("folded"))
        .aria_label(format!("Code review, {level}: {title}"))
        .absolute()
        .top(size(theme::SPACE_2))
        // Beside the numbers of the new side.
        .when(split, |d| d.left(gpui_kit::relative(0.5)))
        .ml(size(n as f32 * theme::SPACE_14))
        .cursor_pointer()
        .child(level_mark(mark.level, theme::REVIEW_CHEVRON))
        .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.open_mark(&session, &at, true, cx)),
        )
        .test_support()
        .into_any_element()
}

fn finding_card(tab: DiffId, mark: &Mark, file: usize, cx: &mut Context<Shell>) -> AnyElement {
    let (fold, at) = (mark.session.clone(), mark.at.clone());
    let state = mark.state.text();
    let walk = mark.walk.as_ref();
    let header = div()
        .id(mark.name("header"))
        .when_some(walk, |h, walk| h.track_focus(&walk.focus))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(size(theme::SPACE_6))
        .cursor_pointer()
        .child(codicon(
            Codicon::CodeReview,
            theme::REVIEW_CHEVRON,
            theme::AGENT,
        ))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Code review"),
        )
        .children(mark.level.map(|level| {
            div()
                .text_color(color(level_color(Some(level))))
                .child(level.word())
        }))
        .child(
            div()
                .text_color(color(theme::MUTED))
                .child(mark.agent.clone()),
        )
        .children(state.map(|said| {
            div()
                .id(mark.name("state"))
                .aria_label(said.clone())
                .text_color(color(theme::MUTED))
                .child(said)
                .test_support()
        }))
        .child(div().flex_1())
        .children(walk.map(|walk| walk_steps(mark, walk, cx)))
        .child(codicon(
            Codicon::ChevronDown,
            theme::REVIEW_CHEVRON,
            theme::SUBTLE,
        ))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.open_mark(&fold, &at, false, cx)),
        )
        .test_support();
    let ids = || (mark.session.clone(), mark.at.clone());
    let fix = mark.can_fix.then(|| {
        let (session, at) = ids();
        let label = match mark.state {
            State::Open(_) => "Fix This",
            _ => "Try again",
        };
        button(mark.name("fix"), label, Look::Fix)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.fix_findings(&session, &at.review, &[at.finding], window, cx)
            }))
            .test_support()
    });
    let comment = mark.line.map(|line| {
        button(mark.name("comment"), "Comment", Look::Plain)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let side = CommentSide::New;
                this.comment_field_at(tab, file, side, line..=line, None, "", window, cx)
            }))
            .test_support()
    });
    let dismiss = mark.state.can_dismiss().then(|| {
        let (session, at) = ids();
        button(mark.name("dismiss"), "Dismiss", Look::Plain)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.dismiss_findings(&session, &at.review, &[at.finding], cx)
            }))
            .test_support()
    });
    div()
        .id(mark.name("card"))
        .relative()
        .child(edge(theme::AGENT))
        .ml(size(theme::REVIEW_MARK_INSET))
        .mr(size(theme::SPACE_14))
        .mt(size(theme::SPACE_4))
        .mb(size(theme::SPACE_6))
        .py(size(theme::SPACE_8))
        .px(size(theme::SPACE_10))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .overflow_hidden()
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .text_size(theme::text(theme::TEXT_SM))
        .child(header)
        .child(
            div()
                .id(mark.name("title"))
                .aria_label(mark.title.clone())
                .text_size(theme::text(theme::TEXT_BASE))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .when(mark.state == State::Dismissed, |d| d.line_through())
                .child(mark.title.clone())
                .test_support(),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_6))
                .children(fix)
                .children(comment)
                .children(dismiss),
        )
        .test_support()
        .into_any_element()
}

/// "1 of 3", Previous and Next.
fn walk_steps(mark: &Mark, walk: &WalkAt, cx: &mut Context<Shell>) -> AnyElement {
    let step =
        |name: &str, label: &'static str, can: bool, forward: bool, cx: &mut Context<Shell>| {
            let session = mark.session.clone();
            div()
                .id(mark.name(name))
                .role(gpui_kit::Role::Button)
                .aria_label(label)
                .text_color(color(theme::PRIMARY))
                .child(label)
                // Also when it leads nowhere, the header does not get the click.
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if can {
                        this.step_walk(&session, forward, window, cx);
                    }
                }))
                .map(|b| match can {
                    true => b.cursor_pointer(),
                    false => b.opacity(theme::REVIEW_NONE_OPACITY),
                })
                .test_support()
        };
    let place = walk.place.map(|(n, of)| {
        let said = format!("{n} of {of}");
        div()
            .id(mark.name("walk"))
            .aria_label(said.clone())
            .text_color(color(theme::MUTED))
            .child(said)
            .test_support()
    });
    div()
        .flex()
        .gap(size(theme::SPACE_8))
        .children(place)
        .child(step("previous", "Previous", walk.back, false, cx))
        .child(step("next", "Next", walk.on, true, cx))
        .into_any_element()
}

/// A finding to show once its diff is read.
pub(crate) struct Reveal {
    tab: DiffId,
    session: SessionId,
    at: FindingRef,
    walk: bool,
}

/// The findings that stand in a diff.
#[derive(Default)]
struct Marks {
    /// By file and line of the new side.
    lines: HashMap<(usize, u32), Vec<Mark>>,
    /// Those without a line, by the change they stand above.
    tops: HashMap<(usize, usize), Vec<Mark>>,
}

impl Shell {
    /// The findings of session `session` that stand in tab `tab`.
    fn finding_marks(&self, tab: DiffId, session: &SessionId, cx: &App) -> Marks {
        let mut marks = Marks::default();
        let agents = self.agents.read(cx);
        let (Some(t), Some(s)) = (self.diffs.read(cx).tab(tab), agents.session(session)) else {
            return marks;
        };
        if s.reviews().next().is_none() {
            return marks;
        }
        let review = matches!(t.key, DiffKey::Review { .. });
        let root = std::fs::canonicalize(t.key.root()).unwrap_or_else(|_| t.key.root().into());
        let diffs = &t.data.diffs;
        // The newest change that shows it, among those not decided on.
        let in_review = |finding: &Finding, line: Option<u32>| {
            let mut items = t.review.iter().rev().filter(|i| {
                i.state == coris_agent::HunkState::Pending
                    && Some(&i.at.path) == finding.path.as_ref()
            });
            match line {
                Some(line) => items
                    .find(|i| {
                        let hunk = &diffs[i.file].hunks[i.hunk];
                        hunk.lines.iter().any(|l| l.new_no == Some(line))
                            && shows_line(&diffs[i.file], finding, line)
                    })
                    .map(|i| (i.file, i.hunk)),
                None => {
                    let file = items.next()?.file;
                    let first = items.take_while(|i| i.file == file).last();
                    let of_file = t.review.iter().find(|i| i.file == file);
                    first.or(of_file).map(|i| (i.file, i.hunk))
                }
            }
        };
        let in_changes = |finding: &Finding, line: Option<u32>| {
            let path = finding.path.as_ref()?;
            let file = diffs.iter().position(|d| root.join(&d.path) == *path)?;
            let shows = match line {
                Some(line) => shows_line(&diffs[file], finding, line),
                None => !diffs[file].hunks.is_empty(),
            };
            shows.then_some((file, 0))
        };
        for (_, r) in s.reviews() {
            let states = s.finding_states(r);
            let walk = s.review_views.walk.as_ref();
            let walked = walk.filter(|w| w.at.review == r.call).map(|_| s.walk_of(r));
            for (finding, state) in r.findings.iter().zip(states.iter()) {
                let at = r.reference(finding);
                let here = walk.is_some_and(|w| w.at == at);
                let spot = s.review_views.spot(&at, finding);
                if (*state == State::Dismissed && !here) || !spot.stands() {
                    continue;
                }
                let line = spot.line(finding);
                let place = match review {
                    true => in_review(finding, line),
                    false if spot.side == Some(t.key.side()) => in_changes(finding, line),
                    false => None,
                };
                let Some((file, hunk)) = place else { continue };
                let toggled = s.review_views.marks.get(&at).copied();
                let mark = Mark {
                    session: session.clone(),
                    title: finding.title.clone(),
                    level: finding.level,
                    line,
                    can_fix: can_fix(state, &spot.now),
                    state: state.clone(),
                    open: toggled.unwrap_or(finding.level == Some(Level::Important)),
                    agent: s.info.agent_name.clone(),
                    walk: walked.as_ref().filter(|_| here).map(|walked| WalkAt {
                        place: walked
                            .iter()
                            .position(|id| *id == finding.id)
                            .map(|n| (n + 1, walked.len())),
                        back: s.walk_step(false).is_some(),
                        on: s.walk_step(true).is_some(),
                        focus: s.review_views.focus(WALK, cx),
                    }),
                    at,
                };
                match line {
                    Some(line) => marks.lines.entry((file, line)).or_default().push(mark),
                    None => marks.tops.entry((file, hunk)).or_default().push(mark),
                }
            }
        }
        marks
    }

    /// Opens or folds the mark of a finding.
    fn open_mark(
        &mut self,
        session: &SessionId,
        at: &FindingRef,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(session) {
                s.review_views.marks.insert(at.clone(), open);
                cx.notify();
            }
        });
        cx.notify();
    }

    /// "Show in Diff": the Changes diff at the finding's line, or the file
    /// when no diff has it (`087` US4.4).
    pub(crate) fn show_finding(
        &mut self,
        session: &SessionId,
        call: &str,
        finding: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = FindingRef {
            review: call.to_owned(),
            finding,
        };
        if self.open_finding_diff(session, &at, false, window, cx) {
            return;
        }
        let found = self.finding_at(session, &at, cx);
        if let Some((finding, spot)) = found
            && let Some(path) = &finding.path
        {
            self.open_finding_file(path, spot.line(&finding), window, cx);
        }
    }

    /// False when no Changes diff has the finding.
    fn open_finding_diff(
        &mut self,
        session: &SessionId,
        at: &FindingRef,
        walk: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((finding, spot)) = self.finding_at(session, at, cx) else {
            return false;
        };
        let (Some(side), Some(path)) = (spot.side, &finding.path) else {
            return false;
        };
        let agents = self.agents.read(cx);
        let mut repos = self.git.read(cx).repos.iter().enumerate();
        let found = repos.find_map(|(repo, b)| {
            let root = std::fs::canonicalize(&b.root).ok()?;
            let owned = agents.owner_of(&b.root).as_ref() == Some(session);
            let rel = path.strip_prefix(&root).ok()?.to_path_buf();
            owned.then_some((repo, rel))
        });
        let Some((repo, rel)) = found else {
            return false;
        };
        self.open_mark(session, at, true, cx);
        let open = OpenDiff {
            repo,
            path: Some(rel),
            side,
        };
        self.open_diff(open, cx);
        let CenterTab::Diff(tab) = self.center else {
            return false;
        };
        if walk {
            self.agents.update(cx, |a, _| {
                if let Some(s) = a.session_mut(session) {
                    s.review_views.walk = Some(Walk {
                        at: at.clone(),
                        tab,
                    });
                }
            });
        }
        self.finding_reveal = Some(Reveal {
            tab,
            session: session.clone(),
            at: at.clone(),
            walk,
        });
        self.reveal_finding(window, cx);
        true
    }

    /// The finding that waits for its diff: scrolls to it once it is read.
    pub(crate) fn reveal_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reveal) = &self.finding_reveal else {
            return;
        };
        let diffs = self.diffs.read(cx);
        let tab = diffs.tab(reveal.tab);
        if tab.is_some_and(|t| t.busy) {
            return;
        }
        let Some(reveal) = self.finding_reveal.take() else {
            return;
        };
        let Some(tab) = tab else { return };
        let mode = diffs.mode_of(tab);
        let found = self.finding_at(&reveal.session, &reveal.at, cx);
        let line = found.and_then(|(f, spot)| spot.line(&f));
        let row = match (line, tab.data.diffs.first()) {
            (Some(line), Some(diff)) => tab.data.row_of(
                &CodePlace {
                    turn: None,
                    path: diff.path.clone(),
                    old_side: false,
                    line,
                    at: 0,
                    under: gpui_kit::Point::default(),
                },
                mode,
            ),
            _ => tab.data.header_of(0, 0, mode),
        };
        if let Some(row) = row {
            // Some lines before it give it its place.
            tab.scroll_to_row(row.saturating_sub(LINES_BEFORE), mode);
        }
        let focus = match reveal.walk {
            true => {
                let s = self.agents.read(cx).session(&reveal.session);
                s.map(|s| s.review_views.focus(WALK, cx))
            }
            false => Some(tab.focus.clone()),
        };
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// "Walk Through": the first finding of the card that is in a diff.
    pub(crate) fn start_walk(
        &mut self,
        session: &SessionId,
        call: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = self.agents.read(cx).session(session).and_then(|s| {
            let (_, review) = s.code_review(call)?;
            s.walk_of(review).first().copied()
        });
        if let Some(finding) = first {
            let at = FindingRef {
                review: call.to_owned(),
                finding,
            };
            self.open_finding_diff(session, &at, true, window, cx);
        }
    }

    fn step_walk(
        &mut self,
        session: &SessionId,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = self.agents.read(cx).session(session);
        if let Some(at) = next.and_then(|s| s.walk_step(forward)) {
            self.open_finding_diff(session, &at, true, window, cx);
        }
    }

    /// The diff a walk is in closes: the walk ends.
    pub(crate) fn end_walk_in(&mut self, tab: DiffId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if a.end_walks_in(tab) {
                cx.notify();
            }
        });
    }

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
        let marks = self.finding_marks(tab, session, cx);
        for ((file, line), marks) in &marks.lines {
            marks.iter().for_each(|m| (file, line, m).hash(&mut hasher));
        }
        for ((file, hunk), marks) in &marks.tops {
            marks.iter().for_each(|m| (file, hunk, m).hash(&mut hasher));
        }
        field.as_ref().map(|(at, _)| *at).hash(&mut hasher);
        drag.hash(&mut hasher);
        Some(Rc::new(CommentRows {
            cards,
            field,
            drag,
            marks,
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
