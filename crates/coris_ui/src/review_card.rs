//! The card of a code review in the chat (`087`, `CodeReview.dc.html`): the
//! agent's findings, what became of each, and the user's answer to them.
//! States, order and counts are `coris_agent::findings`'; where a finding's
//! line is now is `agent_sessions::findings`'.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use coris_agent::findings::{self, Level, Place as Stands, ReviewEnd, State};
use coris_agent::{CodeReview, Entry, Finding, FindingRef, Notice, SessionId};
use coris_workspace::command::FileTarget;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement as _, ListState, ParentElement as _, Role, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, canvas, div,
};

use crate::Shell;
use crate::agent_sessions::findings::{CardView, Spot, can_fix};
use crate::agent_sessions::{SessionView, duration_text};
use crate::chat::{act, agent_markdown, eid, link, turn_time};
use crate::diagrams;
use crate::icons::{Codicon, codicon};
use crate::plan_card::{Place, safe};
use crate::theme::{self, color, size};
use crate::widgets::turning;

pub(crate) const CONTEXT: &str = "CodeReview";

gpui_kit::actions!(
    code_review,
    [
        PreviousFinding,
        NextFinding,
        ToggleFinding,
        TickFinding,
        FixFindings,
        DismissFinding,
        UndoDismiss,
        ClearTicks
    ]
);

/// The keys of the card, while it has the focus (`contracts/ui.md`).
pub fn init(cx: &mut App) {
    use gpui_kit::KeyBinding;
    let here = Some(CONTEXT);
    #[cfg(target_os = "macos")]
    let (fix, undo) = ("cmd-enter", "cmd-z");
    #[cfg(not(target_os = "macos"))]
    let (fix, undo) = ("ctrl-enter", "ctrl-z");
    cx.bind_keys([
        KeyBinding::new("up", PreviousFinding, here),
        KeyBinding::new("down", NextFinding, here),
        KeyBinding::new("enter", ToggleFinding, here),
        KeyBinding::new("space", TickFinding, here),
        KeyBinding::new(fix, FixFindings, here),
        KeyBinding::new("delete", DismissFinding, here),
        KeyBinding::new("backspace", DismissFinding, here),
        KeyBinding::new(undo, UndoDismiss, here),
        KeyBinding::new("escape", ClearTicks, here),
    ]);
}

/// What the card of a review draws besides the review.
pub(crate) struct CardState {
    states: Rc<Vec<State>>,
    /// Of each finding, in the review's order.
    spots: Vec<Spot>,
    /// There is a turn whose changes can be reviewed.
    turns: Vec<Option<u32>>,
    view: CardView,
    /// An older card, on one line.
    folded: bool,
    focus: FocusHandle,
    focused: bool,
    /// The message box holds a draft.
    draft: bool,
    narrow: bool,
    /// How many of its findings stand in a diff.
    in_diff: usize,
    /// While its walk runs: how many do not.
    left_out: Option<usize>,
    list: ListState,
    reveal: Rc<Cell<bool>>,
}

impl CardState {
    pub fn of(s: &SessionView, ix: usize, window: &Window, cx: &App) -> Option<Self> {
        let Entry::CodeReview(review) = s.conversation.entries().get(ix)? else {
            return None;
        };
        let refs: Vec<FindingRef> = review
            .findings
            .iter()
            .map(|f| review.reference(f))
            .collect();
        let found = || review.findings.iter().zip(&refs);
        let view = s.review_views.card(&review.call);
        let focus = s.review_views.focus(&review.call, cx);
        // One that handed nothing over does not fold the one before.
        let newest = s.reviews().rfind(|(_, r)| r.ended.is_none());
        let walks = s.review_views.walk.as_ref();
        let (left, turns) = (s.findings_left(), s.review.turns());
        Some(Self {
            states: s.finding_states(review),
            spots: found().map(|(f, r)| s.review_views.spot(r, f)).collect(),
            turns: review
                .findings
                .iter()
                .map(|f| left.turn_of(review, f).filter(|t| turns.contains(t)))
                .collect(),
            folded: newest.is_some_and(|(last, _)| ix < last) && !view.unfolded,
            focused: focus.is_focused(window),
            focus,
            draft: !s.composer.read(cx).value().is_empty(),
            narrow: s.review_views.narrow,
            in_diff: s.walk_of(review).len(),
            left_out: walks
                .filter(|w| w.at.review == review.call)
                .map(|_| s.walk_leaves_out(review)),
            view,
            list: s.list.clone(),
            reveal: s.review_views.reveal.clone(),
        })
    }

    fn can_tick(&self, n: usize) -> bool {
        can_fix(&self.states[n], &self.spots[n].now)
    }
}

/// The plain "Stopped by you" of a turn whose card says it (`087` R7).
pub(crate) fn says_stopped(entries: &[Entry], ix: usize) -> bool {
    matches!(entries.get(ix), Some(Entry::Notice(Notice::Stopped)))
        && entries[ix + 1..]
            .iter()
            .take_while(|e| !matches!(e, Entry::User { .. } | Entry::SelfStarted { .. }))
            .any(|e| {
                matches!(e, Entry::CodeReview(r)
                    if matches!(r.ended, Some(ReviewEnd::Stopped { .. })))
            })
}

/// A click handler inside a row: the row does not get the click.
fn press(
    shell: &WeakEntity<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let run = act(shell, f);
    move |event, window, cx| {
        cx.stop_propagation();
        run(event, window, cx);
    }
}

pub(crate) fn level_color(level: Option<Level>) -> u32 {
    match level {
        Some(Level::Important) => theme::DANGER,
        Some(Level::Minor) => theme::PRIMARY,
        Some(Level::Older) | None => theme::MUTED,
    }
}

fn level_icon(level: Option<Level>) -> Codicon {
    match level {
        Some(Level::Important) => Codicon::Error,
        Some(Level::Minor) => Codicon::Info,
        Some(Level::Older) => Codicon::History,
        None => Codicon::CircleLarge,
    }
}

/// The mark of a finding in a diff's gutter and on its row.
pub(crate) fn level_mark(level: Option<Level>, wide: f32) -> gpui_kit::Svg {
    codicon(level_icon(level), wide, level_color(level))
}

/// The file with its line, as the agent wrote it; a long one loses its
/// start.
fn place_text(finding: &Finding, spot: &Spot, most: usize) -> String {
    let file = finding.file.replace('\\', "/");
    let line = spot.line(finding).map(|l| format!(":{l}"));
    let line = line.unwrap_or_default();
    let long = file.chars().count() + line.len() > most;
    let file = match file
        .char_indices()
        .filter(|(_, c)| *c == '/')
        .map(|(i, _)| i)
    {
        mut slashes if long => {
            let room = |i: usize| file[i..].chars().count() + line.len() < most;
            let last = file.rfind('/');
            match slashes.find(|i| *i > 0 && room(*i)).or(last) {
                Some(cut) => format!("\u{2026}{}", &file[cut..]),
                None => file,
            }
        }
        _ => file,
    };
    format!("{file}{line}")
}

/// What is said of the place when the code moved on (R5).
fn moved_text(finding: &Finding, spot: &Spot) -> Option<String> {
    Some(match spot.now.place {
        Stands::Same | Stands::NoLine => return None,
        Stands::Moved { .. } => format!("was line {}", finding.line?),
        Stands::LineGone => "these lines are gone".into(),
        Stands::Unclear => "the code around it has changed".into(),
        Stands::FileGone => "the file is gone".into(),
    })
}

/// "<title>, <level>, <place>, <state>".
fn row_label(finding: &Finding, spot: &Spot, state: &State) -> String {
    let mut said = vec![finding.title.clone()];
    said.extend(finding.level.map(|l| l.word().to_owned()));
    said.push(place_text(finding, spot, usize::MAX));
    said.extend(moved_text(finding, spot));
    said.push(state.text().unwrap_or_else(|| "Open".into()));
    said.join(", ")
}

pub(crate) enum Look {
    /// The one that starts a turn.
    Fix,
    Plain,
}

/// A small button of the card and of a mark in a diff.
pub(crate) fn button(id: ElementId, label: impl Into<SharedString>, look: Look) -> Stateful<Div> {
    let label = label.into();
    let (fill, border, text) = match look {
        Look::Fix => {
            let fill = theme::fill(theme::AGENT);
            (fill, fill, theme::ON_FILL)
        }
        Look::Plain => (
            theme::ELEVATED,
            theme::BORDER_STRONG,
            theme::FOREGROUND_BRIGHT,
        ),
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(size(theme::REVIEW_BUTTON_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(border))
        .bg(color(fill))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(text))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label)
}

/// The review at `at.ix`.
pub(crate) fn card(at: &Place, review: &CodeReview, state: &CardState) -> AnyElement {
    let ix = at.ix;
    let frame = |child: AnyElement| {
        div()
            .id(eid("entry", ix))
            .child(child)
            .test_support()
            .into_any_element()
    };
    if state.folded {
        return frame(folded_line(at, review, state));
    }
    let rows = findings::rows(&state.states);
    let first = findings::first_rows(review, &state.states);
    let shown = match state.view.all {
        true => rows.len(),
        false => first,
    };
    let more = rows.len() - shown;
    let body = div()
        .id(eid("review", ix))
        .key_context(CONTEXT)
        .track_focus(&state.focus)
        .relative()
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .child(measure(at))
        .child(title(at, review, state))
        .children(ended(at, review, state))
        .children(counts(at, review, state))
        .children(left_out(ix, review))
        .children(changed_code(at, review, state))
        .children(
            rows[..shown]
                .iter()
                .map(|n| row(at, review, state, *n, &review.findings[*n])),
        )
        .when(more > 0, |card| card.child(show_more(at, review, more)))
        .when(!review.findings.is_empty(), |card| {
            card.child(foot(at, review, state))
        });
    frame(keys(body, at, review).test_support().into_any_element())
}

type OnKey = fn(&mut Shell, &SessionId, &str, &mut Window, &mut Context<Shell>);

/// The keys act on the row they are at.
fn keys(card: Stateful<Div>, at: &Place, review: &CodeReview) -> Stateful<Div> {
    fn on<A: gpui_kit::Action>(
        card: Stateful<Div>,
        at: &Place,
        review: &CodeReview,
        run: OnKey,
    ) -> Stateful<Div> {
        let (shell, sid, call) = (at.shell.clone(), at.sid.clone(), review.call.clone());
        card.on_action(move |_: &A, window, cx| {
            shell
                .update(cx, |this, cx| run(this, &sid, &call, window, cx))
                .ok();
        })
    }
    let card = on::<PreviousFinding>(card, at, review, |this, id, call, _, cx| {
        this.move_finding(id, call, false, cx)
    });
    let card = on::<NextFinding>(card, at, review, |this, id, call, _, cx| {
        this.move_finding(id, call, true, cx)
    });
    let card = on::<ToggleFinding>(card, at, review, |this, id, call, _, cx| {
        if let Some(finding) = this.current_finding(id, call, cx) {
            this.toggle_finding(id, call, finding, cx);
        }
    });
    let card = on::<TickFinding>(card, at, review, |this, id, call, _, cx| {
        if let Some(finding) = this.current_finding(id, call, cx) {
            this.tick_finding(id, call, finding, cx);
        }
    });
    let card = on::<FixFindings>(card, at, review, |this, id, call, window, cx| {
        let ids = this.ticked_or_current(id, call, cx);
        this.fix_findings(id, call, &ids, window, cx);
    });
    let card = on::<DismissFinding>(card, at, review, |this, id, call, _, cx| {
        let current = this.current_finding(id, call, cx);
        this.dismiss_findings(id, call, current.as_slice(), cx);
    });
    let card = on::<UndoDismiss>(card, at, review, |this, id, call, _, cx| {
        this.agents
            .update(cx, |a, cx| a.undo_dismiss(id, call, None, cx))
    });
    on::<ClearTicks>(card, at, review, |this, id, call, _, cx| {
        if !this.clear_ticks(id, call, cx) {
            // Without ticks Esc is the chat's.
            cx.propagate();
        }
    })
}

/// Tells when the card gets too narrow for its buttons, or wide enough.
fn measure(at: &Place) -> impl gpui_kit::IntoElement {
    let (shell, sid) = (at.shell.clone(), at.sid.clone());
    canvas(
        move |bounds, _, cx| {
            let narrow = bounds.size.width < size(theme::REVIEW_NARROW);
            // A notify raised while painting is lost; apply it after the frame.
            cx.defer(move |cx| {
                shell
                    .update(cx, |this, cx| this.set_review_narrow(&sid, narrow, cx))
                    .ok();
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

fn heading(name: &'static str, ix: usize) -> Stateful<Div> {
    div()
        .id(eid(name, ix))
        .flex_shrink_0()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child("Code review")
}

fn title(at: &Place, review: &CodeReview, state: &CardState) -> AnyElement {
    let ix = at.ix;
    let asked = review.asked().map(|a| a.replace('\n', " "));
    let walk = state
        .states
        .iter()
        .any(|s| *s != State::Dismissed)
        .then(|| {
            let (sid, call) = (at.sid.clone(), review.call.clone());
            let none = state.in_diff == 0;
            div()
                .id(eid("review-walk", ix))
                .role(Role::Button)
                .aria_label("Walk Through")
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::PRIMARY))
                .child("Walk Through")
                .map(|b| match none {
                    true => b
                        .disabled("None of these lines is in the changes")
                        .opacity(theme::REVIEW_NONE_OPACITY),
                    false => b
                        .cursor_pointer()
                        .on_click(press(at.shell, move |this, window, cx| {
                            this.start_walk(&sid, &call, window, cx)
                        })),
                })
                .test_support()
        });
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_10))
        .child(codicon(Codicon::CodeReview, theme::ICON_SIZE_SMALL, theme::MUTED).flex_shrink_0())
        .child(heading("review-title", ix).test_support())
        .children(asked.map(|asked| {
            div()
                .id(eid("review-asked", ix))
                .aria_label(asked.clone())
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(asked)
                .test_support()
        }))
        .child(div().flex_1())
        .children(walk)
        .into_any_element()
}

/// A line of the card under its title.
fn line(name: &str, ix: usize, text: String) -> Stateful<Div> {
    div()
        .id(eid(name, ix))
        .aria_label(text.clone())
        .min_w_0()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text)
}

/// "Run again" and "Review again": the command goes back into the message
/// box, and nothing is sent (FR-003).
fn again(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    label: &'static str,
) -> Option<AnyElement> {
    let command = review.command.clone()?;
    let sid = at.sid.clone();
    let id = eid("review-again", at.ix);
    let again = link(id, label)
        .role(Role::Button)
        .aria_label(label)
        .flex_shrink_0()
        .text_size(theme::text(theme::TEXT_SM));
    Some(
        match state.draft {
            true => again
                .disabled("The message box is not empty")
                .opacity(theme::REVIEW_NONE_OPACITY),
            false => again.on_click(press(at.shell, move |this, window, cx| {
                this.review_again(&sid, &command, window, cx)
            })),
        }
        .test_support()
        .into_any_element(),
    )
}

/// The card of a turn that ended before its findings came (US1.7).
fn ended(at: &Place, review: &CodeReview, state: &CardState) -> Option<AnyElement> {
    let ix = at.ix;
    let (said, reason) = match review.ended.as_ref()? {
        ReviewEnd::Stopped { after_ms } => (
            format!("Stopped by you after {}", duration_text(after_ms / 1000)),
            None,
        ),
        ReviewEnd::Failed { reason } => ("Did not finish".to_owned(), Some(reason.clone())),
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .px(size(theme::SPACE_12))
            .pb(size(theme::SPACE_10))
            .child(
                line("review-ended", ix, said)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .test_support(),
            )
            .children(reason.map(|reason| line("review-reason", ix, reason).test_support()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_8))
                    .child(line(
                        "review-nothing",
                        ix,
                        "No findings were handed over.".into(),
                    ))
                    .child(div().flex_1())
                    .children(again(at, review, state, "Run again")),
            )
            .into_any_element(),
    )
}

fn counts(at: &Place, review: &CodeReview, state: &CardState) -> Option<AnyElement> {
    let ix = at.ix;
    if review.ended.is_some() {
        return None;
    }
    if review.findings.is_empty() {
        return Some(
            div()
                .flex()
                .gap(size(theme::SPACE_10))
                .px(size(theme::SPACE_12))
                .pb(size(theme::SPACE_12))
                .child(
                    codicon(Codicon::Pass, theme::ICON_SIZE_SMALL, theme::SUCCESS).flex_shrink_0(),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            line("review-none", ix, "No findings.".into())
                                .text_size(theme::text(theme::TEXT_BASE))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .test_support(),
                        )
                        .child(
                            line(
                                "review-none-note",
                                ix,
                                "The agent found nothing to report. That does not prove the \
                                 code is right."
                                    .into(),
                            )
                            .test_support(),
                        ),
                )
                .into_any_element(),
        );
    }
    let mut said = findings::summary(review, &state.states);
    if let Some(n) = state.left_out.filter(|n| *n > 0) {
        let are = if n == 1 { "is" } else { "are" };
        said.push_str(&format!(" \u{b7} {n} {are} not in the diff"));
    }
    let important = (review.findings.iter().enumerate())
        .any(|(n, f)| f.level == Some(Level::Important) && state.can_tick(n));
    let (sid, call) = (at.sid.clone(), review.call.clone());
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(size(theme::SPACE_8))
            .px(size(theme::SPACE_12))
            .pb(size(theme::SPACE_8))
            .child(line("review-counts", ix, said).test_support())
            .child(div().flex_1())
            .when(important, |d| {
                d.child(
                    link(eid("review-important", ix), "Select important")
                        .role(Role::Button)
                        .aria_label("Select important")
                        .text_size(theme::text(theme::TEXT_SM))
                        .on_click(press(at.shell, move |this, _, cx| {
                            this.select_important(&sid, &call, cx)
                        }))
                        .test_support(),
                )
            })
            .into_any_element(),
    )
}

fn left_out(ix: usize, review: &CodeReview) -> Option<AnyElement> {
    let said = match review.unreadable {
        0 => return None,
        1 => "1 finding could not be shown".to_owned(),
        n => format!("{n} findings could not be shown"),
    };
    Some(
        line("review-unreadable", ix, said)
            .px(size(theme::SPACE_12))
            .pb(size(theme::SPACE_8))
            .test_support()
            .into_any_element(),
    )
}

fn changed_code(at: &Place, review: &CodeReview, state: &CardState) -> Option<AnyElement> {
    let mut left = state.spots.iter().zip(state.states.iter());
    left.any(|(spot, s)| spot.now.changed && *s != State::Dismissed)
        .then(|| {
            let said = "The code has changed since this review".to_owned();
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(size(theme::SPACE_8))
                .px(size(theme::SPACE_12))
                .pb(size(theme::SPACE_8))
                .child(
                    line("review-changed", at.ix, said)
                        .text_color(color(theme::WARNING))
                        .test_support(),
                )
                .child(div().flex_1())
                .children(again(at, review, state, "Review again"))
                .into_any_element()
        })
}

fn fid(name: &str, ix: usize, finding: &Finding) -> ElementId {
    eid(&format!("{name}-{ix}"), finding.id as usize)
}

fn row(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    n: usize,
    finding: &Finding,
) -> AnyElement {
    let (ix, one) = (at.ix, finding.id);
    let (now, spot) = (&state.states[n], &state.spots[n]);
    let open = state.view.open.contains(&one);
    let current = state.focused && state.view.current == Some(one);
    let dismissed = *now == State::Dismissed;
    let (sid, call, focus) = (at.sid.clone(), review.call.clone(), state.focus.clone());
    let group: SharedString = format!("finding-{ix}-{one}").into();
    let head = div()
        .id(fid("finding-head", ix, finding))
        .flex()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .cursor_pointer()
        .child(tick(at, review, state, n, finding, &group))
        .child(
            div()
                .mt(size(theme::SPACE_2))
                .flex_shrink_0()
                .child(level_mark(finding.level, theme::ICON_SIZE_SMALL)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_BASE))
                        .text_color(color(match dismissed {
                            true => theme::MUTED,
                            false => theme::FOREGROUND_BRIGHT,
                        }))
                        .when(dismissed, |d| d.line_through())
                        .child(finding.title.clone()),
                )
                .child(meta(at, review, state, n, finding)),
        )
        .child(
            div()
                .mt(size(theme::SPACE_2))
                .flex_shrink_0()
                .child(codicon(
                    match open {
                        true => Codicon::ChevronDown,
                        false => Codicon::ChevronRight,
                    },
                    theme::REVIEW_CHEVRON,
                    theme::SUBTLE,
                )),
        )
        .on_click(act(at.shell, move |this, window, cx| {
            window.focus(&focus, cx);
            this.toggle_finding(&sid, &call, one, cx);
        }))
        .test_support();
    div()
        .id(fid("finding", ix, finding))
        .aria_label(row_label(finding, spot, now))
        .aria_expanded(open)
        .group(group)
        .relative()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .when(open, |d| d.bg(color(theme::ELEVATED)))
        .child(head)
        .when(open, |d| d.child(body(at, review, state, n, finding)))
        .when(current, |d| d.child(ring(at, state)))
        .test_support()
        .into_any_element()
}

/// Around the row the keys are at; it is brought into view when they move.
fn ring(at: &Place, state: &CardState) -> impl gpui_kit::IntoElement {
    let (list, reveal) = (state.list.clone(), state.reveal.clone());
    let shell = at.shell.clone();
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(color(theme::PRIMARY))
        .child(
            canvas(
                move |bounds, _, cx| {
                    if !reveal.take() {
                        return;
                    }
                    // The list cannot be asked while it is laid out.
                    cx.defer(move |cx| {
                        let view = list.viewport_bounds();
                        let over = bounds.bottom() - view.bottom();
                        let under = bounds.top() - view.top();
                        if under < gpui_kit::px(0.) {
                            list.scroll_by(under);
                        } else if over > gpui_kit::px(0.) {
                            // Its start stays in view when it is higher.
                            list.scroll_by(over.min(under));
                        }
                        shell.update(cx, |_, cx| cx.notify()).ok();
                    });
                },
                |_, _, _, _| {},
            )
            .size_full(),
        )
}

fn tick(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    n: usize,
    finding: &Finding,
    group: &SharedString,
) -> AnyElement {
    let room = || {
        div()
            .size(size(theme::REVIEW_CHECKBOX))
            .mt(size(theme::SPACE_2))
            .flex_shrink_0()
    };
    if !state.can_tick(n) {
        return room().into_any_element();
    }
    let ticked = state.view.ticked.contains(&finding.id);
    let shows = state.focused || !state.view.ticked.is_empty();
    let (sid, call, one) = (at.sid.clone(), review.call.clone(), finding.id);
    room()
        .id(fid("finding-tick", at.ix, finding))
        .role(Role::CheckBox)
        .aria_label(format!("Select {}", finding.title))
        .aria_toggled(match ticked {
            true => gpui_kit::accesskit::Toggled::True,
            false => gpui_kit::accesskit::Toggled::False,
        })
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHECKBOX))
        .map(|b| match ticked {
            true => b.bg(color(theme::fill(theme::PRIMARY))).child(codicon(
                Codicon::Check,
                theme::REVIEW_TICK,
                theme::ON_FILL,
            )),
            false => b.border_1().border_color(color(theme::SUBTLE)),
        })
        .when(!shows, |b| {
            b.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
        })
        .on_click(press(at.shell, move |this, _, cx| {
            this.tick_finding(&sid, &call, one, cx)
        }))
        .test_support()
        .into_any_element()
}

/// "Important · orders.rs:42 · Changed +4 −1", with what can be done.
fn meta(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    n: usize,
    finding: &Finding,
) -> AnyElement {
    let (ix, one) = (at.ix, finding.id);
    let (now, spot) = (&state.states[n], &state.spots[n]);
    let dot = || div().text_color(color(theme::MUTED)).child("\u{b7}");
    let most = match state.narrow {
        true => 0,
        false => theme::REVIEW_PLACE_CHARS,
    };
    let whole = place_text(finding, spot, usize::MAX);
    let leads = finding.path.is_some() && spot.stands();
    let (sid, call) = (at.sid.clone(), review.call.clone());
    let place = div()
        .id(fid("finding-place", ix, finding))
        .aria_label(whole.clone())
        .font_family(at.mono.clone())
        .child(place_text(finding, spot, most))
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
        .map(|p| match leads {
            true => p
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .on_click(press(at.shell, move |this, window, cx| {
                    this.open_finding(&sid, &call, one, window, cx)
                })),
            false => p,
        })
        .test_support();
    let moved = moved_text(finding, spot).map(|text| {
        let gone = spot.now.place == Stands::FileGone;
        div()
            .id(fid("finding-moved", ix, finding))
            .aria_label(text.clone())
            .when(gone, |d| d.text_color(color(theme::WARNING)))
            .child(text)
            .test_support()
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(size(theme::SPACE_5))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .children(finding.level.map(|level| {
            div()
                .text_color(color(level_color(Some(level))))
                .child(level.word())
        }))
        .when(finding.level.is_some(), |d| d.child(dot()))
        .child(place)
        .when(moved.is_some(), |d| d.child(dot()))
        .children(moved)
        .children(state_text(ix, now, finding).map(|text| {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(size(theme::SPACE_5))
                .child(dot())
                .child(text)
        }))
        .children(row_links(at, review, state, n, finding))
        .into_any_element()
}

/// The state with its icon.
fn state_text(ix: usize, state: &State, finding: &Finding) -> Option<AnyElement> {
    let said = state.text()?;
    let small = |icon, tint| codicon(icon, theme::REVIEW_CHEVRON, tint).flex_shrink_0();
    let icon = match state {
        State::Open(_) | State::Dismissed => None,
        State::Queued => Some(small(Codicon::Watch, theme::MUTED)),
        State::Fixing => Some(turning(small(Codicon::Loading, theme::AGENT))),
        State::Changed { .. } | State::FileChanged => Some(small(Codicon::Edit, theme::SUCCESS)),
        State::NoEdit => Some(small(Codicon::CircleSlash, theme::MUTED)),
        State::CouldNotFix(_) => Some(small(Codicon::Error, theme::DANGER)),
    };
    let text = div().min_w_0();
    let text = match state {
        State::Changed { added, removed } => text
            .flex()
            .gap(size(theme::SPACE_4))
            .child("Changed")
            .child(
                div()
                    .text_color(color(theme::SUCCESS))
                    .child(format!("+{added}")),
            )
            .child(
                div()
                    .text_color(color(theme::DANGER))
                    .child(format!("\u{2212}{removed}")),
            ),
        _ => text.child(said.clone()),
    };
    Some(
        div()
            .id(fid("finding-state", ix, finding))
            .aria_label(said)
            .flex()
            .min_w_0()
            .items_center()
            .gap(size(theme::SPACE_4))
            .children(icon)
            .child(text)
            .test_support()
            .into_any_element(),
    )
}

/// What a state offers, on the row itself (`contracts/ui.md`).
fn row_links(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    n: usize,
    finding: &Finding,
) -> Vec<AnyElement> {
    let (ix, one) = (at.ix, finding.id);
    let now = &state.states[n];
    let gone = state.spots[n].now.place == Stands::FileGone;
    let one_link = |name: &str, label: &'static str| {
        link(fid(name, ix, finding), label)
            .role(Role::Button)
            .aria_label(label)
            .flex_shrink_0()
    };
    let ids = || (at.sid.clone(), review.call.clone());
    let mut links = Vec::new();
    if *now == State::Queued {
        let (sid, call) = ids();
        links.push(
            one_link("finding-queue", "Show").on_click(press(at.shell, move |this, _, cx| {
                this.show_queued(&sid, &call, one, cx)
            })),
        );
    }
    if matches!(now, State::Changed { .. } | State::NoEdit)
        && let Some(turn) = state.turns[n]
    {
        let (sid, call) = ids();
        links.push(
            one_link("finding-review", "Review")
                .on_click(press(at.shell, move |this, window, cx| {
                    this.review_fix(&sid, &call, one, turn, window, cx)
                })),
        );
    }
    if matches!(now, State::FileChanged) && !gone {
        let (sid, call) = ids();
        links.push(
            one_link("finding-shown", "Show in Diff")
                .on_click(press(at.shell, move |this, window, cx| {
                    this.show_finding(&sid, &call, one, window, cx)
                })),
        );
    }
    if matches!(
        now,
        State::NoEdit | State::CouldNotFix(_) | State::FileChanged
    ) && !gone
    {
        let (sid, call) = ids();
        links.push(
            one_link("finding-retry", "Try again")
                .on_click(press(at.shell, move |this, window, cx| {
                    this.fix_findings(&sid, &call, &[one], window, cx)
                })),
        );
    }
    if gone && now.can_dismiss() {
        let (sid, call) = ids();
        links.push(
            one_link("finding-clear", "Dismiss").on_click(press(at.shell, move |this, _, cx| {
                this.dismiss_findings(&sid, &call, &[one], cx)
            })),
        );
    }
    if *now == State::Dismissed {
        let (sid, call) = ids();
        links.push(one_link("finding-undo", "Undo").on_click(press(
            at.shell,
            move |this, _, cx| {
                this.agents
                    .update(cx, |a, cx| a.undo_dismiss(&sid, &call, Some(one), cx))
            },
        )));
    }
    links
        .into_iter()
        .map(|l| l.test_support().into_any_element())
        .collect()
}

/// An open row: the agent's words, and the buttons.
fn body(
    at: &Place,
    review: &CodeReview,
    state: &CardState,
    n: usize,
    finding: &Finding,
) -> AnyElement {
    let (ix, one) = (at.ix, finding.id);
    let (now, spot) = (&state.states[n], &state.spots[n]);
    let text = |name: &str, text: &str| {
        let place = diagrams::Place::Fixed {
            session: at.sid.clone(),
            row: Some(ix),
            name: format!("{name}-{one}").into(),
        };
        let view = agent_markdown(fid(name, ix, finding), text.to_owned(), at.mono);
        div()
            .min_w_0()
            .text_size(theme::text(theme::TEXT_BASE))
            .child(safe(view, place, at.mono, at.shell))
    };
    let ids = || (at.sid.clone(), review.call.clone());
    let fix = (matches!(now, State::Open(_)) && state.can_tick(n)).then(|| {
        let (sid, call) = ids();
        button(fid("finding-fix", ix, finding), "Fix This", Look::Fix)
            .on_click(press(at.shell, move |this, window, cx| {
                this.fix_findings(&sid, &call, &[one], window, cx)
            }))
            .test_support()
    });
    let show = (finding.path.is_some() && spot.stands()).then(|| {
        let (sid, call) = ids();
        button(
            fid("finding-show", ix, finding),
            "Show in Diff",
            Look::Plain,
        )
        .on_click(press(at.shell, move |this, window, cx| {
            this.show_finding(&sid, &call, one, window, cx)
        }))
        .test_support()
    });
    let dismiss = now.can_dismiss().then(|| {
        let (sid, call) = ids();
        button(fid("finding-dismiss", ix, finding), "Dismiss", Look::Plain)
            .on_click(press(at.shell, move |this, _, cx| {
                this.dismiss_findings(&sid, &call, &[one], cx)
            }))
            .test_support()
    });
    div()
        .id(fid("finding-body", ix, finding))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .pl(size(theme::REVIEW_BODY_INSET))
        .pr(size(theme::SPACE_12))
        .pb(size(theme::SPACE_10))
        .child(text("finding-text", &finding.text))
        .children(finding.scenario.as_ref().map(|scenario| {
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_KEY_CAP))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::MUTED))
                        .child("WHEN IT GOES WRONG"),
                )
                .child(text("finding-scenario", scenario))
        }))
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_8))
                .when(state.narrow, |b| b.flex_col())
                .children(fix)
                .children(show)
                .children(dismiss),
        )
        .test_support()
        .into_any_element()
}

fn show_more(at: &Place, review: &CodeReview, more: usize) -> AnyElement {
    let (sid, call) = (at.sid.clone(), review.call.clone());
    let label = format!("Show {more} more");
    div()
        .flex()
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_SM))
        .child(
            link(eid("review-more", at.ix), label.clone())
                .role(Role::Button)
                .aria_label(label)
                .on_click(press(at.shell, move |this, _, cx| {
                    this.grow_card(&sid, &call, |c| c.all = true, cx)
                }))
                .test_support(),
        )
        .into_any_element()
}

fn foot(at: &Place, review: &CodeReview, state: &CardState) -> AnyElement {
    let ix = at.ix;
    let ticked: Vec<u32> = (review.findings.iter().enumerate())
        .filter(|(n, f)| state.view.ticked.contains(&f.id) && state.can_tick(*n))
        .map(|(_, f)| f.id)
        .collect();
    let n = ticked.len();
    let said = match n {
        0 => "None selected".to_owned(),
        n => format!("{n} selected"),
    };
    let ids = || (at.sid.clone(), review.call.clone(), ticked.clone());
    let dismiss = (n > 0).then(|| {
        let (sid, call, ids) = ids();
        let label = format!("Dismiss {n}");
        button(eid("review-dismiss", ix), label, Look::Plain)
            .on_click(press(at.shell, move |this, _, cx| {
                this.dismiss_findings(&sid, &call, &ids, cx)
            }))
            .test_support()
    });
    let fix = match n {
        0 => button(eid("review-fix", ix), "Fix Selected", Look::Fix)
            .disabled("Select findings first")
            .cursor_default()
            .opacity(theme::REVIEW_NONE_OPACITY),
        n => {
            let (sid, call, ids) = ids();
            let label = format!("Fix {n} Selected");
            button(eid("review-fix", ix), label, Look::Fix)
                .on_click(press(at.shell, move |this, window, cx| {
                    this.fix_findings(&sid, &call, &ids, window, cx)
                }))
        }
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_10))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .child(
            line("review-selected", ix, said)
                .text_size(theme::text(theme::TEXT_TAB))
                .test_support(),
        )
        .child(div().flex_1())
        .children(dismiss)
        .child(fix.test_support())
        .into_any_element()
}

/// "Code review · 16:52   2 changed, 1 dismissed, 1 open".
fn folded_line(at: &Place, review: &CodeReview, state: &CardState) -> AnyElement {
    let ix = at.ix;
    let (time, _) = turn_time(review.at, &jiff::tz::TimeZone::system());
    let said = match review.findings.is_empty() {
        true => "No findings".to_owned(),
        false => findings::summary(review, &state.states),
    };
    let (sid, call) = (at.sid.clone(), review.call.clone());
    div()
        .id(eid("review-folded", ix))
        .role(Role::Button)
        .aria_label(format!("Code review \u{b7} {time}, {said}"))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .cursor_pointer()
        .child(codicon(Codicon::CodeReview, theme::ICON_SIZE_SMALL, theme::MUTED).flex_shrink_0())
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(format!("Code review \u{b7} {time}")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(said),
        )
        .child(codicon(
            Codicon::ChevronRight,
            theme::REVIEW_CHEVRON,
            theme::SUBTLE,
        ))
        .on_click(act(at.shell, move |this, _, cx| {
            this.grow_card(&sid, &call, |c| c.unfolded = true, cx)
        }))
        .test_support()
        .into_any_element()
}

/// A control that cannot be used now says why.
trait Disabled: Sized {
    fn disabled(self, why: &'static str) -> Self;
}

impl Disabled for Stateful<Div> {
    fn disabled(self, why: &'static str) -> Self {
        self.aria_description(why)
            .tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
    }
}

impl Shell {
    fn change_card(
        &mut self,
        id: &SessionId,
        call: &str,
        change: impl FnOnce(&mut CardView),
        cx: &mut Context<Self>,
    ) {
        self.agents
            .update(cx, |a, cx| a.change_card(id, call, change, cx));
    }

    /// A change that makes the card longer: what the user looks at stays.
    fn grow_card(
        &mut self,
        id: &SessionId,
        call: &str,
        change: impl FnOnce(&mut CardView),
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.agents.read(cx).session(id) {
            s.list.pause_following_tail();
        }
        self.change_card(id, call, change, cx);
    }

    fn set_review_narrow(&mut self, id: &SessionId, narrow: bool, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id)
                && s.review_views.narrow != narrow
            {
                s.review_views.narrow = narrow;
                cx.notify();
            }
        });
    }

    fn toggle_finding(&mut self, id: &SessionId, call: &str, finding: u32, cx: &mut Context<Self>) {
        let toggle = |c: &mut CardView| {
            c.current = Some(finding);
            if !c.open.remove(&finding) {
                c.open.insert(finding);
            }
        };
        self.grow_card(id, call, toggle, cx);
    }

    /// The findings of review `call` that can be ticked.
    fn can_tick(&self, id: &SessionId, call: &str, cx: &App) -> Vec<(u32, Option<Level>)> {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else {
            return Vec::new();
        };
        let Some((_, review)) = s.code_review(call) else {
            return Vec::new();
        };
        let states = s.finding_states(review);
        let all = review.findings.iter().zip(states.iter());
        all.filter(|(f, state)| {
            let spot = s.review_views.spot(&review.reference(f), f);
            can_fix(state, &spot.now)
        })
        .map(|(f, _)| (f.id, f.level))
        .collect()
    }

    fn tick_finding(&mut self, id: &SessionId, call: &str, finding: u32, cx: &mut Context<Self>) {
        let can = self
            .can_tick(id, call, cx)
            .iter()
            .any(|(f, _)| *f == finding);
        let tick = |c: &mut CardView| {
            c.current = Some(finding);
            if !c.ticked.remove(&finding) && can {
                c.ticked.insert(finding);
            }
        };
        self.change_card(id, call, tick, cx);
    }

    fn select_important(&mut self, id: &SessionId, call: &str, cx: &mut Context<Self>) {
        let can = self.can_tick(id, call, cx).into_iter();
        let important: BTreeSet<u32> = can
            .filter(|(_, level)| *level == Some(Level::Important))
            .map(|(f, _)| f)
            .collect();
        self.change_card(id, call, |c| c.ticked = important, cx);
    }

    /// Whether there were ticks.
    fn clear_ticks(&mut self, id: &SessionId, call: &str, cx: &mut Context<Self>) -> bool {
        let mut any = false;
        let clear = |c: &mut CardView| any = !std::mem::take(&mut c.ticked).is_empty();
        self.change_card(id, call, clear, cx);
        any
    }

    /// The rows in the order drawn, those not shown left out.
    fn finding_rows(&self, id: &SessionId, call: &str, cx: &App) -> Vec<u32> {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else {
            return Vec::new();
        };
        let Some((_, review)) = s.code_review(call) else {
            return Vec::new();
        };
        let states = s.finding_states(review);
        let shown = match s.review_views.card(call).all {
            true => review.findings.len(),
            false => findings::first_rows(review, &states),
        };
        let rows = findings::rows(&states).into_iter().take(shown);
        rows.map(|n| review.findings[n].id).collect()
    }

    fn move_finding(&mut self, id: &SessionId, call: &str, down: bool, cx: &mut Context<Self>) {
        let rows = self.finding_rows(id, call, cx);
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let to = |c: &mut CardView| {
            let at = rows.iter().position(|r| Some(*r) == c.current);
            let next = match (at, down) {
                (None, _) => 0,
                (Some(at), true) => (at + 1).min(last),
                (Some(at), false) => at.saturating_sub(1),
            };
            c.current = Some(rows[next]);
        };
        self.change_card(id, call, to, cx);
        if let Some(s) = self.agents.read(cx).session(id) {
            s.review_views.reveal.set(true);
        }
    }

    fn current_finding(&self, id: &SessionId, call: &str, cx: &App) -> Option<u32> {
        let s = self.agents.read(cx).session(id)?;
        s.review_views.card(call).current
    }

    fn ticked_or_current(&self, id: &SessionId, call: &str, cx: &App) -> Vec<u32> {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else {
            return Vec::new();
        };
        let card = s.review_views.card(call);
        match card.ticked.is_empty() {
            true => card.current.into_iter().collect(),
            false => card.ticked.into_iter().collect(),
        }
    }

    pub(crate) fn fix_findings(
        &mut self,
        id: &SessionId,
        call: &str,
        ids: &[u32],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = self
            .agents
            .update(cx, |a, cx| a.fix_findings(id, call, ids, cx));
        if let Err(message) = sent {
            crate::toast::show(crate::toast::Toast::error(message), window, cx);
        }
        cx.notify();
    }

    pub(crate) fn dismiss_findings(
        &mut self,
        id: &SessionId,
        call: &str,
        ids: &[u32],
        cx: &mut Context<Self>,
    ) {
        // The keys go on at the next row.
        let rows = self.finding_rows(id, call, cx);
        self.agents.update(cx, |a, cx| {
            a.dismiss_findings(id, call, ids, cx);
            let follow = |c: &mut CardView| {
                let at = c.current.filter(|c| ids.contains(c));
                let at = at.and_then(|at| rows.iter().position(|r| *r == at));
                if let Some(at) = at {
                    let mut left = rows[at..].iter().chain(rows[..at].iter().rev());
                    c.current = left.find(|r| !ids.contains(r)).copied();
                }
            };
            a.change_card(id, call, follow, cx);
        });
        cx.notify();
    }

    /// Puts the command of a review back into the message box.
    fn review_again(
        &mut self,
        id: &SessionId,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composer = self.agents.read(cx).session(id).map(|s| s.composer.clone());
        if let Some(composer) = composer.filter(|c| c.read(cx).value().is_empty()) {
            crate::tasking::append(&composer, command.to_owned(), window, cx);
        }
    }

    /// Marks the queue row that holds the finding, for a moment.
    fn show_queued(&mut self, id: &SessionId, call: &str, finding: u32, cx: &mut Context<Self>) {
        let shown = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            let mut rows = s.info.queue.rows().iter();
            let has =
                |f: &findings::ToFix| f.finding.review == call && f.finding.finding == finding;
            let row = rows.find(|r| r.message.findings.iter().any(has))?.id;
            s.review_views.shown_row = Some(row);
            cx.notify();
            Some(row)
        });
        let Some(row) = shown else { return };
        let (id, agents): (_, Entity<_>) = (id.clone(), self.agents.clone());
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(theme::COPY_CHECK_MS))
                .await;
            agents.update(cx, |a, cx| {
                if let Some(s) = a.session_mut(&id)
                    && s.review_views.shown_row == Some(row)
                {
                    s.review_views.shown_row = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A finding with its place, for opening it.
    pub(crate) fn finding_at(
        &self,
        id: &SessionId,
        at: &FindingRef,
        cx: &App,
    ) -> Option<(Finding, Spot)> {
        let s = self.agents.read(cx).session(id)?;
        let (_, finding) = s.finding(at)?;
        Some((finding.clone(), s.review_views.spot(at, finding)))
    }

    /// Opens the finding's file at the line where it is now.
    fn open_finding(
        &mut self,
        id: &SessionId,
        call: &str,
        finding: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = FindingRef {
            review: call.to_owned(),
            finding,
        };
        let Some((finding, spot)) = self.finding_at(id, &at, cx) else {
            return;
        };
        let line = spot.line(&finding);
        if let Some(path) = finding.path.filter(|p| p.is_file()) {
            self.open_finding_file(&path, line, window, cx);
        }
    }

    pub(crate) fn open_finding_file(
        &mut self,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = FileTarget {
            path: path.to_path_buf(),
            line,
            column: None,
        };
        let _ = self.open_file_at(&file, true, window, cx);
    }
}
