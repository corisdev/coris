//! The agent's plan in the chat (`069`, `PlanReview.dc.html`): the card that
//! waits for an answer, the grey one of a plan that was only shown, and the
//! line of an answered one; and the user's answer to it. What a plan holds
//! and how careful a choice is are `coris_agent::plan`'s.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use coris_agent::plan::{self, Care, Mark, Part, PartKind};
use coris_agent::{
    Entry, PermissionRequest, PermissionState, PlanReview, PlanState, RequestId, SessionId,
};
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, ElementId, FontWeight, ImageCacheError, ImageSource,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window,
    anchored, deferred, div, linear_color_stop, linear_gradient,
};

use crate::Shell;
use crate::agent_sessions::SessionView;
use crate::chat::{act, agent_markdown, eid, link, turn_time};
use crate::diagrams;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// Characters on a line of a plan at `font`, for counting wrapped lines: the
/// widest card's text width over half the font size, as for a long message.
fn columns(font: f32) -> usize {
    let room = 2. * (theme::SPACE_24 + theme::SPACE_14 + theme::SPACE_12);
    ((theme::chat_width_px() - room) / (font / 2.)) as usize
}

/// A plan split into its parts, worked out once per text and
/// [`columns`].
pub(crate) struct ReadPlan {
    pub text: String,
    /// Where the text without its title starts.
    body: usize,
    /// The parts of the body.
    pub parts: Vec<Part>,
    columns: usize,
    /// The lines it takes, about.
    lines: usize,
    /// The end of what a cut card draws, in the body.
    head: usize,
}

impl ReadPlan {
    fn new(plan: &PlanReview, columns: usize) -> Self {
        let body = plan.body();
        let parts = plan::parts(body);
        Self {
            text: plan.text.clone(),
            body: plan.text.len() - body.len(),
            lines: plan::drawn_lines(&parts, columns),
            head: plan::head(body, &parts, columns, theme::PLAN_CUT_LINES).len(),
            columns,
            parts,
        }
    }

    pub fn body(&self) -> &str {
        &self.text[self.body..]
    }

    fn is_long(&self) -> bool {
        self.lines > theme::PLAN_CUT_LINES
    }
}

type Marks = Rc<Vec<Mark>>;

/// What the cards of a session's plans show; never saved.
#[derive(Default)]
pub struct PlanViews {
    /// Plans whose changes are shown, by [`PlanReview::at`].
    changes: BTreeSet<u64>,
    /// The request whose other ways to approve are listed.
    pub menu: Option<RequestId>,
    read: RefCell<HashMap<u64, Rc<ReadPlan>>>,
    /// By the older and the newer plan: an asked plan's text never changes.
    marks: RefCell<HashMap<(u64, u64), Marks>>,
}

impl PlanViews {
    /// `plan` as drawn with messages at `font`.
    pub(crate) fn read(&self, plan: &PlanReview, font: f32) -> Rc<ReadPlan> {
        let columns = columns(font);
        let mut read = self.read.borrow_mut();
        match read.get(&plan.at) {
            Some(found) if found.columns == columns && found.text == plan.text => found.clone(),
            _ => {
                let new = Rc::new(ReadPlan::new(plan, columns));
                read.insert(plan.at, new.clone());
                new
            }
        }
    }

    fn compare(&self, old: &PlanReview, new: &PlanReview, font: f32) -> Marks {
        let (a, b) = (self.read(old, font), self.read(new, font));
        self.marks
            .borrow_mut()
            .entry((old.at, new.at))
            .or_insert_with(|| Rc::new(plan::compare(&a.parts, &b.parts)))
            .clone()
    }
}

/// What a card draws besides its plan.
#[derive(Clone)]
pub(crate) struct CardState {
    read: Rc<ReadPlan>,
    /// Its place in the round; 0 for a plan only shown.
    number: u32,
    /// "2 changed since plan 1", when anything did.
    change_line: Option<String>,
    /// The plan before it and the comparison, while they are shown.
    changes: Option<(Rc<ReadPlan>, Marks)>,
    drafts: usize,
    sent: usize,
}

impl CardState {
    /// The card of entry `ix`, with messages at `font`; `None` when it is not
    /// a plan.
    pub fn of(s: &SessionView, ix: usize, font: f32) -> Option<Self> {
        let entries = s.conversation.entries();
        let Entry::PlanReview(plan) = entries.get(ix)? else {
            return None;
        };
        let round = plan::round(entries, ix);
        let number = round.map_or(0, |r| r.number);
        let compared = round
            .and_then(|r| r.previous)
            .filter(|_| plan.state() == PlanState::Waiting)
            .and_then(|i| match &entries[i] {
                Entry::PlanReview(old) => {
                    Some((s.plans.read(old, font), s.plans.compare(old, plan, font)))
                }
                _ => None,
            });
        let change_line = compared
            .as_ref()
            .and_then(|(_, marks)| plan::change_line(marks, number - 1));
        Some(Self {
            read: s.plans.read(plan, font),
            number,
            changes: compared
                .filter(|_| change_line.is_some() && s.plans.changes.contains(&plan.at)),
            change_line,
            drafts: s.plan_comments.drafts(plan.at),
            sent: s.plan_comments.sent(plan.at),
        })
    }
}

/// "1 comment", "2 comments".
pub(crate) fn comments_text(n: usize) -> String {
    format!("{n} comment{}", if n == 1 { "" } else { "s" })
}

/// A plan's Markdown: as an agent's message, but nothing in it is loaded and
/// HTML is plain text (FR-014).
fn plan_markdown(id: ElementId, text: String, part: usize, at: &Place) -> TextView {
    let place = diagrams::Place::Plan {
        session: at.sid.clone(),
        row: at.ix,
        part,
    };
    safe(agent_markdown(id, text, at.mono), place, at.mono, at.shell)
}

/// One value for every view: each new one makes the component parse again.
static EXTENSIONS: LazyLock<MarkdownExtensions> =
    LazyLock::new(|| MarkdownExtensions::default().raw_html(false));

pub(crate) fn safe(
    view: TextView,
    place: diagrams::Place,
    mono: &SharedString,
    shell: &WeakEntity<Shell>,
) -> TextView {
    diagrams::drawn(view, EXTENSIONS.clone(), place, mono, shell).image_source(|_| {
        // A picture that fails to load shows its alt text.
        ImageSource::Custom(Arc::new(|_, _| {
            Some(Err(ImageCacheError::Asset("not loaded".into())))
        }))
    })
}

/// A part with its list marker in a column of its own.
pub(crate) fn part_row(part: &Part, content: AnyElement) -> Div {
    let nested = f32::from(part.depth.saturating_sub(1));
    div()
        .flex()
        .gap(size(theme::SPACE_8))
        .pl(size(nested * (theme::PLAN_MARKER_WIDTH + theme::SPACE_8)))
        .when(part.kind == PartKind::Item, |row| {
            row.child(
                div()
                    .min_w(size(theme::PLAN_MARKER_WIDTH))
                    .flex_shrink_0()
                    .text_color(color(theme::MUTED))
                    .children(part.marker.clone()),
            )
        })
        .child(div().flex_1().min_w_0().child(content))
}

/// How a card is drawn: where it is and in which font.
pub(crate) struct Place<'a> {
    pub ix: usize,
    pub shell: &'a WeakEntity<Shell>,
    pub sid: &'a SessionId,
    pub mono: &'a SharedString,
    pub font: f32,
    pub line_height: f32,
}

/// The plan at `at.ix`, in the form its state asks for.
pub(crate) fn card(
    at: &Place,
    plan: &PlanReview,
    state: &CardState,
    expanded: bool,
    copied: bool,
    menu: bool,
) -> AnyElement {
    let waiting = plan.state() == PlanState::Waiting;
    if !waiting && plan.state() != PlanState::Shown {
        return answered_line(at, plan, state);
    }
    let ix = at.ix;
    let request = plan.request.as_ref().filter(|_| waiting);
    let changes = state.changes.as_ref();
    let read = &state.read;
    // A plan nobody was asked about is folded; one that waits is cut.
    let body = match (changes, expanded, waiting) {
        (Some((old, marks)), ..) => Some((changes_view(at, old, read, marks), false)),
        (_, true, _) => Some((whole(at, read), false)),
        (_, false, true) if read.is_long() => {
            let head = read.body()[..read.head].to_owned();
            Some((
                plan_markdown(eid("plan-head", ix), head, 0, at).into_any_element(),
                true,
            ))
        }
        (_, false, true) if !read.parts.is_empty() => Some((whole(at, read), false)),
        _ => None,
    };
    let toggles = changes.is_none() && !read.parts.is_empty() && (read.is_long() || !waiting);
    div()
        .id(eid("entry", ix))
        .child(
            div()
                .id(eid("plan", ix))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .py(size(theme::SPACE_12))
                .px(size(theme::SPACE_14))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .map(|card| match waiting {
                    true => card
                        .border_color(color(theme::APPROVAL_BORDER))
                        .bg(color(theme::APPROVAL_BACKGROUND)),
                    false => card
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::PANEL)),
                })
                .child(header(at, plan, state, copied))
                .children(change_row(at, plan, state))
                .children(body.map(|(text, cut)| text_box(at, text, cut)))
                .when(toggles, |card| {
                    card.child(all_link(at, read.lines, expanded))
                })
                .when(waiting && state.drafts > 0, |card| {
                    let text = format!("{} not sent", comments_text(state.drafts));
                    card.child(
                        div()
                            .id(eid("plan-drafts", ix))
                            .aria_label(text.clone())
                            .text_size(theme::text(theme::TEXT_TAB))
                            .text_color(color(theme::WARNING))
                            .child(text)
                            .test_support(),
                    )
                })
                .children(request.map(|r| answer_buttons(ix, r, None, menu, at.shell, at.sid)))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

fn whole(at: &Place, read: &ReadPlan) -> AnyElement {
    let text = read.body().to_owned();
    plan_markdown(eid("plan-text", at.ix), text, 0, at).into_any_element()
}

fn text_box(at: &Place, text: AnyElement, cut: bool) -> AnyElement {
    let mut clear = color(theme::SUNKEN);
    clear.a = 0.;
    div()
        .id(eid("plan-box", at.ix))
        .relative()
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
        .overflow_hidden()
        .text_size(size(at.font))
        .line_height(size(at.line_height))
        .when(cut, |b| {
            b.max_h(size(
                theme::PLAN_CUT_LINES as f32 * at.line_height + theme::SPACE_10,
            ))
        })
        .child(text)
        .when(cut, |b| {
            b.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(size(theme::PLAN_FADE_HEIGHT))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(clear, 0.),
                        linear_color_stop(color(theme::SUNKEN), 1.),
                    )),
            )
        })
        .test_support()
        .into_any_element()
}

fn header(at: &Place, plan: &PlanReview, state: &CardState, copied: bool) -> AnyElement {
    let ix = at.ix;
    let title = plan.title();
    let place = match state.number {
        0 | 1 => "Plan".to_owned(),
        n => format!("Plan {n}"),
    };
    let copy = at.sid.clone();
    let copy_icon = if copied {
        Codicon::Check
    } else {
        Codicon::Copy
    };
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(codicon(Codicon::Checklist, theme::TEXT_TITLE, theme::AGENT).flex_shrink_0())
        .child(
            div()
                .id(eid("plan-title", ix))
                .aria_label(title.clone())
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(title)
                .test_support(),
        )
        .child(
            div()
                .id(eid("plan-number", ix))
                .aria_label(place.clone())
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(place)
                .test_support(),
        )
        .child(div().flex_1())
        .child(open_button(at, plan.at))
        .child(
            icon_button("plan-copy", ix, copy_icon, "Copy as Markdown")
                .on_click(act(at.shell, move |this, _, cx| {
                    this.agents.update(cx, |a, cx| a.copy_entry(&copy, ix, cx))
                }))
                .test_support(),
        )
        .into_any_element()
}

fn icon_button(name: &str, ix: usize, icon: Codicon, tip: &'static str) -> Stateful<Div> {
    div()
        .id(eid(name, ix))
        .aria_label(tip)
        .size(size(theme::SESSIONS_ICON_BUTTON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

fn open_button(at: &Place, plan: u64) -> AnyElement {
    let sid = at.sid.clone();
    icon_button("plan-open", at.ix, Codicon::GoToFile, "Open in a tab")
        .on_click(act(at.shell, move |this, _, cx| {
            this.open_plan(&sid, plan, cx)
        }))
        .test_support()
        .into_any_element()
}

fn change_row(at: &Place, plan: &PlanReview, state: &CardState) -> Option<AnyElement> {
    let line = state.change_line.clone()?;
    let (sid, ix, plan) = (at.sid.clone(), at.ix, plan.at);
    let label = match state.changes {
        Some(_) => "Hide changes",
        None => "Show changes",
    };
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_TAB))
            .child(
                div()
                    .id(eid("plan-change-line", ix))
                    .aria_label(line.clone())
                    .text_color(color(theme::MUTED))
                    .child(line)
                    .test_support(),
            )
            .child(div().flex_1())
            .child(
                link(eid("plan-changes", ix), label)
                    .aria_label(label)
                    .on_click(act(at.shell, move |this, _, cx| {
                        this.toggle_plan_changes(&sid, ix, plan, cx)
                    }))
                    .test_support(),
            )
            .into_any_element(),
    )
}

fn all_link(at: &Place, lines: usize, expanded: bool) -> AnyElement {
    let (sid, ix) = (at.sid.clone(), at.ix);
    let label = match expanded {
        true => "Show less".to_owned(),
        false if lines == 1 => "Show all \u{b7} 1 line".to_owned(),
        false => format!("Show all \u{b7} {lines} lines"),
    };
    div()
        .flex()
        .text_size(theme::text(theme::TEXT_TAB))
        .child(
            link(eid("plan-all", ix), label.clone())
                .aria_label(label)
                .on_click(act(at.shell, move |this, _, cx| {
                    this.toggle_entry(&sid, ix, cx)
                }))
                .test_support(),
        )
        .into_any_element()
}

/// The new plan with its marks: a run of unchanged parts is one text, every
/// other part a row of its own.
fn changes_view(at: &Place, old: &ReadPlan, new: &ReadPlan, marks: &[Mark]) -> AnyElement {
    let ix = at.ix;
    let mut rows = div()
        .id(eid("plan-marked", ix))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6));
    let mut n = 0;
    while n < marks.len() {
        let id = |name: &str| ElementId::Name(format!("plan-{name}-{ix}-{n}").into());
        let one = |part: &Part, i: usize, id: ElementId| {
            let text = plan_markdown(id, part.source.clone(), i, at);
            part_row(part, text.into_any_element())
        };
        match marks[n] {
            // A nested item alone: a text that starts inside a list would
            // lose its place.
            Mark::Same(i) if new.parts[i].depth > 1 => {
                rows = rows.child(one(&new.parts[i], i, id("same")));
            }
            Mark::Same(first) => {
                let mut last = first;
                while let Some(Mark::Same(next)) = marks.get(n + 1) {
                    last = *next;
                    n += 1;
                }
                // From the marker, which is before the item's own text.
                let start = new.parts[first].range.start;
                let line = new.body()[..start].rfind('\n').map_or(0, |i| i + 1);
                let text = new.body()[line..new.parts[last].range.end].to_owned();
                let id = ElementId::Name(format!("plan-same-{ix}-{first}").into());
                rows = rows.child(plan_markdown(id, text, first, at));
            }
            Mark::Changed { new: i, .. } | Mark::Added(i) => {
                rows = rows.child(
                    div()
                        .id(eid(&format!("plan-changed-{ix}"), i))
                        // The bar is in the margin: the steps stay in line.
                        .ml(size(-theme::SPACE_8 - theme::PLAN_CHANGE_BAR))
                        .pl(size(theme::SPACE_8))
                        .border_l(size(theme::PLAN_CHANGE_BAR))
                        .border_color(color(theme::WARNING))
                        .child(one(&new.parts[i], i, id("new")))
                        .test_support(),
                );
            }
            Mark::Removed(i) => {
                rows = rows.child(
                    div()
                        .id(eid(&format!("plan-removed-{ix}"), i))
                        .text_color(color(theme::DANGER))
                        .line_through()
                        .opacity(theme::PLAN_REMOVED_OPACITY)
                        .child(one(&old.parts[i], new.parts.len() + i, id("old")))
                        .test_support(),
                );
            }
        }
        n += 1;
    }
    rows.test_support().into_any_element()
}

/// "Plan approved · <title>", its time and what was chosen, and Open.
fn answered_line(at: &Place, plan: &PlanReview, state: &CardState) -> AnyElement {
    let ix = at.ix;
    let title = plan.title();
    let (icon, tint, said, mut details) = match plan.state() {
        PlanState::Approved => (
            Codicon::Check,
            theme::SUCCESS,
            format!("Plan approved \u{b7} {title}"),
            plan.chosen(),
        ),
        PlanState::ChangesAsked => (
            Codicon::Edit,
            theme::MUTED,
            format!("Plan {} \u{b7} changes asked", state.number),
            (state.sent > 0).then(|| comments_text(state.sent)),
        ),
        _ => (
            Codicon::Checklist,
            theme::MUTED,
            "Plan not answered".to_owned(),
            Some("Coris closed or the agent stopped. Send a message to go on".to_owned()),
        ),
    };
    if let Some(answered) = plan.answered_at {
        let (time, _) = turn_time(answered, &jiff::tz::TimeZone::system());
        details = Some(match details {
            Some(rest) => format!("{time} \u{b7} {rest}"),
            None => time,
        });
    }
    let label = match &details {
        Some(details) => format!("{said}, {details}"),
        None => said.clone(),
    };
    let (sid, at_ms) = (at.sid.clone(), plan.at);
    div()
        .id(eid("entry", ix))
        .child(
            div()
                .id(eid("plan-line", ix))
                .aria_label(label)
                .flex()
                .items_center()
                .gap(size(theme::SPACE_10))
                .py(size(theme::SPACE_8))
                .px(size(theme::SPACE_12))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::PANEL))
                .child(codicon(icon, theme::TEXT_TITLE, tint).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(said),
                        )
                        .children(details.map(|text| {
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(text)
                        })),
                )
                .child(
                    link(eid("plan-open", ix), "Open")
                        .on_click(act(at.shell, move |this, _, cx| {
                            this.open_plan(&sid, at_ms, cx)
                        }))
                        .test_support(),
                )
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// The buttons that answer a request about a plan, on its card and on the
/// permission card of one without a plan or from a sub-agent: the most
/// careful choice, the others in a menu, and the one that refuses, with the
/// agent's own words for it when `refuse` has them.
pub(crate) fn answer_buttons(
    ix: usize,
    request: &PermissionRequest,
    refuse: Option<String>,
    menu: bool,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let choices = plan::choices(&request.options);
    let id = request.id;
    let fill = color(theme::fill(theme::AGENT));
    let main = choices.allow.first().cloned();
    let more = choices.allow.len() > 1;
    let keep: SharedString = refuse.unwrap_or_else(|| "Keep planning".into()).into();
    let half = |id: ElementId| {
        div()
            .id(id)
            .h(size(theme::CONTROL_HEIGHT))
            .flex()
            .items_center()
            .cursor_pointer()
            .bg(fill)
            .text_color(color(theme::ON_FILL))
            .font_weight(FontWeight::MEDIUM)
    };
    let approve = main.map(|choice| {
        let (press, toggle) = (sid.clone(), sid.clone());
        let label: SharedString = choice.label.into();
        let radius = size(theme::RADIUS_BUTTON);
        div()
            .relative()
            .flex()
            .gap(gpui_kit::px(1.))
            .child(
                half(eid("plan-approve", ix))
                    .aria_label(label.clone())
                    .px(size(theme::SPACE_12))
                    .rounded_l(radius)
                    .when(!more, |b| b.rounded_r(radius))
                    .child(label)
                    .on_click(act(shell, move |this, window, cx| {
                        this.approve_plan(&press, id, &choice.option, window, cx)
                    }))
                    .test_support(),
            )
            .when(more, |b| {
                b.child(
                    half(eid("plan-menu", ix))
                        .aria_label("Other ways to approve")
                        .px(size(theme::SPACE_6))
                        .rounded_r(radius)
                        .child(codicon(
                            Codicon::ChevronDown,
                            theme::SPACE_14,
                            theme::ON_FILL,
                        ))
                        .tooltip(|window, cx| {
                            Tooltip::new("Other ways to approve").build(window, cx)
                        })
                        .on_click(act(shell, move |this, _, cx| {
                            this.toggle_plan_menu(&toggle, id, cx)
                        }))
                        .test_support(),
                )
            })
    });
    let list = (menu && more).then(|| choice_menu(ix, id, &choices.allow, shell, sid));
    let sid = sid.clone();
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_8))
                .text_size(theme::text(theme::TEXT_BASE))
                .children(approve)
                .child(
                    div()
                        .id(eid("plan-keep", ix))
                        .aria_label(keep.clone())
                        .h(size(theme::CONTROL_HEIGHT))
                        .px(size(theme::SPACE_12))
                        .flex()
                        .items_center()
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::ELEVATED))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .cursor_pointer()
                        .child(keep)
                        .on_click(act(shell, move |this, window, cx| {
                            this.keep_planning(&sid, id, window, cx)
                        }))
                        .test_support(),
                ),
        )
        .children(list)
        .into_any_element()
}

fn choice_menu(
    ix: usize,
    request: RequestId,
    choices: &[plan::Choice],
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let close = (shell.clone(), sid.clone());
    let mut list = div()
        .id(eid("plan-choices", ix))
        .w(size(theme::PLAN_MENU_WIDTH))
        .py(size(theme::SPACE_5))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .on_mouse_down_out(move |_, _, cx| {
            let (shell, sid) = &close;
            shell
                .update(cx, |this, cx| this.close_plan_menu(sid, cx))
                .ok();
        });
    for (n, choice) in choices.iter().enumerate() {
        let (icon, tint, text) = match choice.care {
            Care::AsksEdits => (Codicon::Question, theme::MUTED, theme::FOREGROUND_BRIGHT),
            Care::AcceptsEdits => (Codicon::Edit, theme::MUTED, theme::FOREGROUND_BRIGHT),
            Care::Alone => (Codicon::Play, theme::MUTED, theme::FOREGROUND_BRIGHT),
            Care::AsksNothing => (Codicon::Warning, theme::DANGER, theme::DANGER),
            Care::Unknown => (Codicon::Check, theme::MUTED, theme::FOREGROUND_BRIGHT),
        };
        let (sid, option) = (sid.clone(), choice.option.clone());
        if choice.care == Care::AsksNothing && n > 0 {
            list = list.child(
                div()
                    .h(gpui_kit::px(1.))
                    .my(size(theme::SPACE_5))
                    .bg(color(theme::BORDER_STRONG)),
            );
        }
        list = list.child(
            div()
                .id(ElementId::Name(format!("plan-choice-{ix}-{n}").into()))
                .aria_label(choice.label.clone())
                .flex()
                .gap(size(theme::SPACE_10))
                .py(size(theme::SPACE_7))
                .px(size(theme::SPACE_12))
                .cursor_pointer()
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .child(div().mt(size(theme::SPACE_2)).child(codicon(
                    icon,
                    theme::ICON_SIZE_SMALL,
                    tint,
                )))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_color(color(text)).child(choice.label.clone()))
                        .children(choice.detail.map(|detail| {
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(detail)
                        })),
                )
                .on_click(act(shell, move |this, window, cx| {
                    this.approve_plan(&sid, request, &option, window, cx)
                }))
                .test_support(),
        );
    }
    // Under the buttons, and inside the window.
    deferred(
        anchored()
            .snap_to_window()
            .child(div().pt(size(theme::SPACE_4)).child(list.test_support())),
    )
    .into_any_element()
}

impl Shell {
    pub(crate) fn toggle_plan_changes(
        &mut self,
        id: &SessionId,
        ix: usize,
        plan: u64,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                if !s.plans.changes.remove(&plan) {
                    s.plans.changes.insert(plan);
                }
                s.list.remeasure_items(ix..ix + 1);
            }
            cx.notify();
        });
    }

    pub(crate) fn toggle_plan_menu(
        &mut self,
        id: &SessionId,
        request: RequestId,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.plans.menu = (s.plans.menu != Some(request)).then_some(request);
            }
            cx.notify();
        });
    }

    fn close_plan_menu(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id)
                && s.plans.menu.take().is_some()
            {
                cx.notify();
            }
        });
    }

    /// The user approves with the agent's choice `option`. It asks first
    /// when nothing would ask afterwards (FR-005) and when comments on the
    /// plan were not sent (US4.6).
    pub(crate) fn approve_plan(
        &mut self,
        id: &SessionId,
        request: RequestId,
        option: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_plan_menu(id, cx);
        let Some((choice, drafts)) = self.agents.read(cx).session(id).and_then(|s| {
            let r = s
                .conversation
                .permission(request)
                .filter(|r| r.state == PermissionState::Pending)?;
            let choice = plan::choices(&r.options)
                .allow
                .into_iter()
                .find(|c| c.option == option)?;
            let drafts = s
                .conversation
                .waiting_plan()
                .filter(|(_, p)| p.request.as_ref().is_some_and(|r| r.id == request))
                .map_or(0, |(_, p)| s.plan_comments.drafts(p.at));
            Some((choice, drafts))
        }) else {
            return;
        };
        let risky = choice.care == Care::AsksNothing;
        if !risky && drafts == 0 {
            self.agents.read(cx).decide(id, request, option);
            return;
        }
        let comments = comments_text(drafts);
        let title = match risky {
            true => "Approve and bypass permissions?".to_owned(),
            false => format!("Approve without sending {comments}?"),
        };
        let consequence = match (risky, drafts) {
            (true, 0) => "The agent then edits files and runs commands without asking.".to_owned(),
            (true, _) => format!(
                "The agent then edits files and runs commands without asking. {comments} on the plan will not be sent."
            ),
            _ => "The agent starts without them. They stay with the plan.".to_owned(),
        };
        let agents = self.agents.downgrade();
        let (waits_for, sid, option) = (id.clone(), id.clone(), option.to_owned());
        let still = agents.clone();
        crate::dialog::approve_plan(
            crate::dialog::ApprovePlan {
                title: title.into(),
                consequence: consequence.into(),
                risky,
                waits: Rc::new(move |cx| {
                    still.upgrade().is_some_and(|a| {
                        a.read(cx)
                            .session(&waits_for)
                            .and_then(|s| s.conversation.permission(request))
                            .is_some_and(|r| r.state == PermissionState::Pending)
                    })
                }),
                on_confirm: Rc::new(move |_, cx| {
                    if let Some(agents) = agents.upgrade() {
                        agents.read(cx).decide(&sid, request, &option);
                    }
                }),
            },
            window,
            cx,
        );
    }

    /// Ctrl Enter in the empty composer: the main button of the request
    /// about a plan that waits; false without one.
    pub(crate) fn approve_waiting_plan(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agents = self.agents.read(cx);
        let Some(request) = agents.session(id).and_then(SessionView::plan_request) else {
            return false;
        };
        let main = plan::choices(&request.options).allow.into_iter().next();
        let request = request.id;
        if let Some(choice) = main {
            self.approve_plan(id, request, &choice.option, window, cx);
        }
        true
    }

    /// "Keep planning": refuses, sends nothing, and the keys go to the
    /// composer to say what to change (US3.3).
    pub(crate) fn keep_planning(
        &mut self,
        id: &SessionId,
        request: RequestId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.read(cx).refuse_plan(id, request);
        let composer = self.agents.read(cx).session(id).map(|s| s.composer.clone());
        if let Some(composer) = composer {
            let focus = gpui_kit::Focusable::focus_handle(composer.read(cx), cx);
            window.focus(&focus, cx);
        }
    }

    /// Scrolls the chat of `id` to its plan that waits.
    pub(crate) fn reveal_plan(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(s) = self.agents.read(cx).session(id)
            && let Some((ix, _)) = s.conversation.waiting_plan()
        {
            s.list.scroll_to_reveal_item(ix);
            cx.notify();
        }
    }

    /// The dialog for a request about a plan in a session no pane shows:
    /// it leads there and cannot answer (US2.2). False when the session's
    /// oldest request is about something else.
    pub(crate) fn show_plan_elsewhere(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(s) = self.agents.read(cx).session(id) else {
            return false;
        };
        let Some(request) = s
            .pending_request()
            .filter(|r| r.kind == coris_agent::PermissionKind::Plan)
        else {
            return false;
        };
        let plan = s
            .conversation
            .waiting_plan()
            .filter(|(_, p)| p.request.as_ref().is_some_and(|r| r.id == request.id))
            .map(|(_, p)| p.title());
        let agent = &s.info.agent_name;
        let title = match plan {
            Some(_) => format!("{agent} has a plan"),
            None => format!("{agent} \u{b7} {}", request.title),
        };
        let folder = s
            .info
            .folder
            .file_name()
            .unwrap_or(s.info.folder.as_os_str())
            .to_string_lossy()
            .into_owned();
        let (shell, sid) = (cx.entity().downgrade(), id.clone());
        let session = s.info.title.clone();
        crate::dialog::agent_plan(
            crate::dialog::AgentPlan {
                title: title.into(),
                session: session.into(),
                folder: folder.into(),
                plan: plan.map(Into::into),
                on_open: Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.select_session(&sid, window, cx);
                            this.reveal_plan(&sid, cx);
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
        true
    }
}
