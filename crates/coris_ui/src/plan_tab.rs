//! A plan in a center tab (`069` US4, US5): its parts as rows, the user's
//! comments under them and the bar that sends the drafts. The comments are
//! the session's (`coris_agent::PlanComments`); this module draws them and
//! forwards the user's input.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;

use coris_agent::plan::{self, PlanComment};
use coris_agent::{CommentState, OutgoingMessage, PlanState, SessionId};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement as _, ListAlignment, ListState, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, div, list, px,
};

use crate::chat::{act, eid, link, markdown_style};
use crate::diagrams::Place;
use crate::icons::{Codicon, codicon};
use crate::plan_card::{ReadPlan, comments_text, part_row, safe};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlanTabId(pub usize);

/// A part's text, made when its row is first drawn: a comment quotes what is
/// selected in it.
type Texts = Rc<RefCell<HashMap<usize, Entity<TextViewState>>>>;

pub(crate) struct PlanTab {
    pub id: PlanTabId,
    session: SessionId,
    /// [`coris_agent::PlanReview::at`].
    plan: u64,
    pub title: String,
    /// Opened while the plan could be answered: it goes on to the next plan
    /// of the round (US4.8).
    follows: bool,
    read: Rc<ReadPlan>,
    texts: Texts,
    list: ListState,
    /// The comment being written or edited.
    field: Option<PlanField>,
    /// What the rows were last measured with.
    signature: u64,
}

struct PlanField {
    part: usize,
    quote: String,
    /// The draft being edited, if any.
    editing: Option<u32>,
    input: Entity<TextareaState>,
}

/// What a tab bar shows of a plan's tab.
pub struct PlanTabInfo {
    pub id: PlanTabId,
    pub title: String,
}

fn rows(read: &ReadPlan) -> ListState {
    // The title, then the parts.
    ListState::new(read.parts.len() + 1, ListAlignment::Top, px(600.))
}

fn count_id(name: &str, id: u32) -> ElementId {
    eid(name, id as usize)
}

impl Shell {
    fn plan_tab(&self, id: PlanTabId) -> Option<&PlanTab> {
        self.plan_tabs.iter().find(|t| t.id == id)
    }

    fn plan_tab_mut(&mut self, id: PlanTabId) -> Option<&mut PlanTab> {
        self.plan_tabs.iter_mut().find(|t| t.id == id)
    }

    pub(crate) fn plan_tab_list(&self, id: PlanTabId) -> Option<ListState> {
        self.plan_tab(id).map(|t| t.list.clone())
    }

    pub(crate) fn remeasure_plan_tabs(&self) {
        for tab in &self.plan_tabs {
            tab.list.remeasure();
        }
    }

    /// The session and the plan of a tab.
    pub(crate) fn plan_of_tab(&self, id: PlanTabId) -> Option<(SessionId, u64)> {
        self.plan_tab(id).map(|t| (t.session.clone(), t.plan))
    }

    pub(crate) fn has_plan_tab(&self, id: PlanTabId) -> bool {
        self.plan_tab(id).is_some()
    }

    pub(crate) fn plan_tab_infos(&self) -> Vec<PlanTabInfo> {
        let info = |t: &PlanTab| PlanTabInfo {
            id: t.id,
            title: t.title.clone(),
        };
        self.plan_tabs.iter().map(info).collect()
    }

    /// Open on a plan: its tab, or a new one.
    pub(crate) fn open_plan(&mut self, session: &SessionId, plan: u64, cx: &mut Context<Self>) {
        let open = self
            .plan_tabs
            .iter()
            .find(|t| t.session == *session && t.plan == plan)
            .map(|t| t.id);
        let id = match open {
            Some(id) => id,
            None => {
                let agents = self.agents.read(cx);
                let font = agents.chat_font_size;
                let Some((title, waits, read)) = agents.session(session).and_then(|s| {
                    let (_, p) = s.conversation.plan_at(plan)?;
                    let waits = p.state() == PlanState::Waiting;
                    Some((p.title(), waits, s.plans.read(p, font)))
                }) else {
                    return;
                };
                let id = PlanTabId(self.next_plan_tab);
                self.next_plan_tab += 1;
                self.plan_tabs.push(PlanTab {
                    id,
                    session: session.clone(),
                    plan,
                    title,
                    follows: waits,
                    list: rows(&read),
                    read,
                    texts: Texts::default(),
                    field: None,
                    signature: 0,
                });
                id
            }
        };
        self.select_center(CenterTab::Plan(id), cx);
    }

    pub(crate) fn close_plan_tab(&mut self, id: PlanTabId, cx: &mut Context<Self>) {
        // What was typed stays as a draft (FR-010).
        self.keep_plan_field(id, cx);
        self.plan_tabs.retain(|t| t.id != id);
        if self.center == CenterTab::Plan(id) {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// After the sessions changed: a tab of a deleted session closes, one
    /// whose plan waits no more keeps the comment being typed as a draft,
    /// and one that follows goes on to the next plan of the round.
    pub(crate) fn sync_plan_tabs(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<PlanTabId> = self.plan_tabs.iter().map(|t| t.id).collect();
        for id in ids {
            let Some(tab) = self.plan_tab(id) else {
                continue;
            };
            let (gone, waits, next) = {
                let agents = self.agents.read(cx);
                match agents.session(&tab.session) {
                    None => (true, false, None),
                    Some(s) => {
                        let shown = s.conversation.plan_at(tab.plan);
                        let waits = shown.is_some_and(|(_, p)| p.state() == PlanState::Waiting);
                        let next = s
                            .conversation
                            .waiting_plan()
                            .filter(|(_, p)| tab.follows && p.at != tab.plan)
                            .filter(|(ix, _)| {
                                let round = plan::round(s.conversation.entries(), *ix);
                                let previous = round.and_then(|r| r.previous);
                                previous.is_some() && previous == shown.map(|(ix, _)| ix)
                            })
                            .map(|(_, p)| {
                                (p.at, p.title(), s.plans.read(p, agents.chat_font_size))
                            });
                        (false, waits, next)
                    }
                }
            };
            if gone {
                self.close_plan_tab(id, cx);
                continue;
            }
            if !waits {
                self.keep_plan_field(id, cx);
            }
            if let Some((plan, title, read)) = next
                && let Some(tab) = self.plan_tab_mut(id)
            {
                tab.plan = plan;
                tab.title = title;
                tab.list = rows(&read);
                tab.read = read;
                tab.texts = Texts::default();
                cx.notify();
            }
        }
    }

    /// Closes the comment field; its text becomes a draft, or the text of
    /// the draft it edits. Blank text changes nothing.
    fn keep_plan_field(&mut self, id: PlanTabId, cx: &mut Context<Self>) {
        let Some(tab) = self.plan_tab_mut(id) else {
            return;
        };
        let Some(field) = tab.field.take() else {
            return;
        };
        let (session, plan) = (tab.session.clone(), tab.plan);
        let text = field.input.read(cx).value().to_string();
        self.agents.update(cx, |a, cx| {
            a.change_plan_comments(
                &session,
                |comments| match field.editing {
                    Some(id) => comments.edit(id, &text),
                    None => comments.add(plan, field.part, field.quote, &text).is_some(),
                },
                cx,
            )
        });
        cx.notify();
    }

    /// The comment button of a part: the field opens under it, on the words
    /// selected in it or on the whole part (US4.3).
    fn open_plan_field(
        &mut self,
        id: PlanTabId,
        part: usize,
        editing: Option<(u32, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another field that is open keeps what was typed in it.
        self.keep_plan_field(id, cx);
        let Some(tab) = self.plan_tab(id) else {
            return;
        };
        let selected = tab
            .texts
            .borrow()
            .get(&part)
            .map(|t| t.read(cx).selected_text())
            .filter(|t| !t.trim().is_empty());
        let Some(whole) = tab.read.parts.get(part).map(|p| p.source.clone()) else {
            return;
        };
        let (editing, text) = editing.unzip();
        let text = text.unwrap_or_default();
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
        let focus = gpui_kit::Focusable::focus_handle(input.read(cx), cx);
        window.focus(&focus, cx);
        if let Some(tab) = self.plan_tab_mut(id) {
            tab.field = Some(PlanField {
                part,
                quote: selected.unwrap_or(whole),
                editing,
                input,
            });
        }
        cx.notify();
    }

    fn cancel_plan_field(&mut self, id: PlanTabId, cx: &mut Context<Self>) {
        if let Some(tab) = self.plan_tab_mut(id) {
            tab.field = None;
        }
        cx.notify();
    }

    /// Discard: asks first, then removes the drafts on this plan.
    fn discard_plan_comments(
        &mut self,
        id: PlanTabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.plan_tab(id) else {
            return;
        };
        let (session, plan) = (tab.session.clone(), tab.plan);
        let agents = self.agents.clone();
        let drafts = |cx: &App| {
            let a = agents.read(cx);
            a.session(&session)
                .map_or(0, |s| s.plan_comments.drafts(plan))
        };
        let title = format!("Discard {}?", comments_text(drafts(cx)));
        crate::dialog::destructive(
            crate::dialog::Destructive {
                typed: None,
                title: title.into(),
                names: Vec::new(),
                consequence: "The comments you have not sent are removed.".into(),
                confirm: "Discard".into(),
                on_confirm: Rc::new(move |_, cx| {
                    agents.update(cx, |a, cx| {
                        a.change_plan_comments(
                            &session,
                            |comments| {
                                comments.discard(plan);
                                true
                            },
                            cx,
                        )
                    });
                }),
            },
            window,
            cx,
        );
    }

    /// "Send and keep planning": the plan is refused and its drafts are the
    /// next message (US4.5).
    fn send_plan_comments(&mut self, id: PlanTabId, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_plan_field(id, cx);
        let Some(tab) = self.plan_tab(id) else {
            return;
        };
        let (session, plan) = (tab.session.clone(), tab.plan);
        let result = self.agents.update(cx, |a, cx| {
            let text = a
                .session(&session)
                .filter(|s| s.plan_with_drafts() == Some(plan))
                .and_then(|s| s.plan_comments.message(plan));
            let Some(text) = text else {
                return Ok(());
            };
            a.ask_for_changes(&session, OutgoingMessage::text(&text), false, cx)?;
            a.change_plan_comments(
                &session,
                |comments| {
                    comments.mark_sent(plan);
                    true
                },
                cx,
            );
            Ok::<_, String>(())
        });
        if let Err(message) = result {
            crate::toast::show(crate::toast::Toast::error(message), window, cx);
        }
        cx.notify();
    }

    /// The tab's content: the plan, and the bar while drafts can be sent.
    pub(crate) fn plan_body(&mut self, id: PlanTabId, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.entity().downgrade();
        let mono = Fonts::mono(cx);
        let agents = self.agents.clone();
        let agents = agents.read(cx);
        let font = agents.chat_font_size;
        let Some(tab) = self.plan_tabs.iter_mut().find(|t| t.id == id) else {
            return div().into_any_element();
        };
        let Some(s) = agents.session(&tab.session) else {
            return div().into_any_element();
        };
        let waits = s
            .conversation
            .plan_at(tab.plan)
            .is_some_and(|(_, p)| p.state() == PlanState::Waiting);
        let mut comments: HashMap<usize, Vec<PlanComment>> = HashMap::new();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        waits.hash(&mut hasher);
        font.to_bits().hash(&mut hasher);
        for c in s.plan_comments.of(tab.plan) {
            (c.id, c.state == CommentState::Sent, &c.text).hash(&mut hasher);
            comments.entry(c.part).or_default().push(c.clone());
        }
        let field = tab.field.as_ref().map(|f| (f.part, f.input.clone()));
        field.as_ref().map(|(part, _)| *part).hash(&mut hasher);
        let signature = hasher.finish();
        if signature != tab.signature {
            tab.signature = signature;
            tab.list.remeasure();
        }
        let drafts = s.plan_comments.drafts(tab.plan);
        let bar =
            (s.plan_with_drafts() == Some(tab.plan)).then(|| foot_bar(id, drafts, waits, &shell));
        let row = RowState {
            tab: id,
            waits,
            read: tab.read.clone(),
            texts: tab.texts.clone(),
            comments,
            field,
            title: tab.title.clone(),
            font,
            mono,
            shell,
        };
        let state = tab.list.clone();
        div()
            .id(eid("plan-tab", id.0))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list(state.clone(), move |ix, _, cx| row.draw(ix, cx)).size_full())
                    .vertical_scrollbar(&state),
            )
            .children(bar)
            .test_support()
            .into_any_element()
    }
}

/// What the rows of a plan's tab are drawn from.
struct RowState {
    tab: PlanTabId,
    waits: bool,
    read: Rc<ReadPlan>,
    texts: Texts,
    comments: HashMap<usize, Vec<PlanComment>>,
    field: Option<(usize, Entity<TextareaState>)>,
    title: String,
    font: f32,
    mono: SharedString,
    shell: WeakEntity<Shell>,
}

impl RowState {
    fn draw(&self, ix: usize, cx: &mut App) -> AnyElement {
        let content = match ix.checked_sub(1) {
            None => div()
                .id("plan-tab-title")
                .aria_label(self.title.clone())
                .pt(size(theme::SPACE_16))
                .pb(size(theme::SPACE_6))
                .text_size(theme::text(theme::PLAN_TITLE_TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(self.title.clone())
                .test_support()
                .into_any_element(),
            Some(part) => self.part(part, cx),
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(size(theme::CHAT_MAX_WIDTH))
                    .px(size(theme::SPACE_24))
                    .child(content),
            )
            .into_any_element()
    }

    fn part(&self, ix: usize, cx: &mut App) -> AnyElement {
        let Some(part) = self.read.parts.get(ix) else {
            return div().into_any_element();
        };
        let text = self
            .texts
            .borrow_mut()
            .entry(ix)
            .or_insert_with(|| cx.new(|cx| TextViewState::markdown(&part.source, cx)))
            .clone();
        let selected = !text.read(cx).selected_text().is_empty();
        let view = safe(
            markdown_style(TextView::new(&text), &self.mono),
            Place::PlanPart {
                tab: self.tab,
                part: ix,
            },
            &self.mono,
            &self.shell,
        );
        let group: SharedString = format!("plan-part-{}-{ix}", self.tab.0).into();
        let tab = self.tab;
        let line_height = (self.font * theme::LINE_HEIGHT_MESSAGE / theme::TEXT_MESSAGE).round();
        let row = div()
            .child(part_row(
                part,
                div()
                    .id(eid("plan-words", ix))
                    .child(view)
                    .test_support()
                    .into_any_element(),
            ))
            .id(eid("plan-part", ix))
            .group(group.clone())
            .relative()
            .mx(size(-theme::SPACE_6))
            .px(size(theme::SPACE_6))
            .py(size(theme::SPACE_2))
            // Room for the comment button.
            .pr(size(theme::SPACE_24 + theme::SPACE_4))
            .rounded(size(theme::RADIUS_CHIP))
            .text_size(size(self.font))
            .line_height(size(line_height))
            .when(self.waits, |row| {
                row.hover(|r| r.bg(color(theme::ELEVATED))).child(
                    div()
                        .id(eid("plan-comment", ix))
                        .aria_label("Comment")
                        .absolute()
                        .top(size(theme::SPACE_4))
                        .right(size(theme::SPACE_6))
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover(group, |b| b.opacity(1.))
                        .child(codicon(Codicon::Comment, theme::TEXT_TITLE, theme::PRIMARY))
                        .tooltip(|window, cx| Tooltip::new("Comment").build(window, cx))
                        // The comment is on the words selected in the part.
                        // Only then: the window remembers each such button.
                        .when(selected, |b| {
                            b.keep_text_selection(eid("plan-comment-keep", ix))
                        })
                        .on_click(act(&self.shell, move |this, window, cx| {
                            this.open_plan_field(tab, ix, None, window, cx)
                        }))
                        .test_support(),
                )
            });
        let field = self.field.as_ref().filter(|(part, _)| *part == ix);
        let comments = self.comments.get(&ix).into_iter().flatten();
        div()
            .pb(size(theme::SPACE_6))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(row.test_support())
            .children(comments.map(|c| self.comment(c)))
            .children(field.map(|(_, input)| self.field(input)))
            .into_any_element()
    }

    fn comment(&self, comment: &PlanComment) -> AnyElement {
        let draft = comment.state == CommentState::Draft;
        let (id, part, tab) = (comment.id, comment.part, self.tab);
        let text = comment.text.clone();
        let who = if draft { "You \u{b7} draft" } else { "You" };
        div()
            .id(count_id("plan-note", id))
            .ml(size(theme::PLAN_COMMENT_INSET))
            .py(size(theme::SPACE_8))
            .px(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_8))
                    .text_size(theme::text(theme::TEXT_SM))
                    .child(
                        div()
                            .id(count_id("plan-note-who", id))
                            .aria_label(who)
                            .text_color(color(theme::MUTED))
                            .child(who)
                            .test_support(),
                    )
                    .child(div().flex_1())
                    .when(draft && self.waits, |row| {
                        let text = text.clone();
                        row.child(
                            link(count_id("plan-note-edit", id), "Edit")
                                .on_click(act(&self.shell, move |this, window, cx| {
                                    let editing = Some((id, text.clone()));
                                    this.open_plan_field(tab, part, editing, window, cx)
                                }))
                                .test_support(),
                        )
                    })
                    .when(draft, |row| {
                        row.child(
                            link(count_id("plan-note-delete", id), "Delete")
                                .on_click(act(&self.shell, move |this, _, cx| {
                                    this.delete_plan_comment(tab, id, cx)
                                }))
                                .test_support(),
                        )
                    }),
            )
            .child(
                div()
                    .id(count_id("plan-note-text", id))
                    .aria_label(text.clone())
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(text)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }

    fn field(&self, input: &Entity<TextareaState>) -> AnyElement {
        let tab = self.tab;
        div()
            .id("plan-field")
            .ml(size(theme::PLAN_COMMENT_INSET))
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
                            .id("plan-field-cancel")
                            .cursor_pointer()
                            .child("Cancel")
                            .on_click(act(&self.shell, move |this, _, cx| {
                                this.cancel_plan_field(tab, cx)
                            }))
                            .test_support(),
                    )
                    .child(
                        chip()
                            .id("plan-field-save")
                            .cursor_pointer()
                            .child("Comment")
                            .on_click(act(&self.shell, move |this, _, cx| {
                                this.keep_plan_field(tab, cx)
                            }))
                            .test_support(),
                    ),
            )
            .test_support()
            .into_any_element()
    }
}

impl Shell {
    fn delete_plan_comment(&mut self, id: PlanTabId, comment: u32, cx: &mut Context<Self>) {
        let Some(tab) = self.plan_tab_mut(id) else {
            return;
        };
        if tab
            .field
            .as_ref()
            .is_some_and(|f| f.editing == Some(comment))
        {
            tab.field = None;
        }
        let session = tab.session.clone();
        self.agents.update(cx, |a, cx| {
            a.change_plan_comments(&session, |c| c.delete(comment), cx)
        });
        cx.notify();
    }
}

/// "2 comments", Discard and "Send and keep planning"; "Send" once the plan
/// was refused or not answered.
fn foot_bar(id: PlanTabId, drafts: usize, waits: bool, shell: &WeakEntity<Shell>) -> AnyElement {
    let text = comments_text(drafts);
    let send = if waits {
        "Send and keep planning"
    } else {
        "Send"
    };
    let button = |name: &'static str| {
        div()
            .id(name)
            .h(size(theme::CONTROL_HEIGHT))
            .px(size(theme::SPACE_12))
            .flex()
            .items_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_BASE))
    };
    let fill = color(theme::fill(theme::AGENT));
    div()
        .id("plan-bar")
        .flex_shrink_0()
        .py(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(size(theme::SPACE_8))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .child(
            div()
                .id("plan-bar-count")
                .flex_1()
                .aria_label(text.clone())
                .text_size(theme::text(theme::TEXT_TAB))
                .text_color(color(theme::MUTED))
                .child(text)
                .test_support(),
        )
        .child(
            button("plan-bar-discard")
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Discard")
                .on_click(act(shell, move |this, window, cx| {
                    this.discard_plan_comments(id, window, cx)
                }))
                .test_support(),
        )
        .child(
            button("plan-bar-send")
                .aria_label(send)
                .border_color(fill)
                .bg(fill)
                .text_color(color(theme::ON_FILL))
                .font_weight(FontWeight::MEDIUM)
                .child(send)
                .on_click(act(shell, move |this, window, cx| {
                    this.send_plan_comments(id, window, cx)
                }))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// A plan's tab in a tab bar: the plan's icon, its title and a close mark.
pub(crate) fn tab(
    info: &PlanTabInfo,
    base: gpui_kit::Stateful<gpui_kit::Div>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = info.id;
    let tab = CenterTab::Plan(id);
    base.flex_shrink_0()
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _, _, cx| this.close_plan_tab(id, cx)),
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                this.open_tab_menu(tab, event.position, cx)
            }),
        )
        .child(codicon(Codicon::Checklist, theme::SPACE_14, theme::AGENT))
        .child(
            div()
                .max_w(size(theme::PLAN_MENU_WIDTH))
                .truncate()
                .child(info.title.clone()),
        )
        .child(
            div()
                .id(eid("close-plan", id.0))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_plan_tab(id, cx)
                }))
                .test_support(),
        )
        .map(|el| crate::groups_view::draggable_tab(el, tab, &info.title))
        .aria_label(info.title.clone())
        .test_support()
        .into_any_element()
}
