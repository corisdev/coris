//! "Send to Session…" (`089` US1): the picker of the workspace's other
//! sessions, and the text that goes into the message box of the chosen one.
//! Nothing is sent: the user presses Enter there.

use coris_agent::between::{self, Peer};
use coris_agent::{Entry, SessionId, SessionInfo, SessionState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, div,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::{Shell, scrollbars};

/// A session of the list.
struct Row {
    id: SessionId,
    title: String,
    /// "Codex · web · agent/cart-test".
    detail: String,
    state: &'static str,
    waits: bool,
    /// Why it cannot take text.
    refused: Option<&'static str>,
}

impl Row {
    fn of(info: &SessionInfo) -> Row {
        let mut detail = format!("{} \u{b7} {}", info.agent_name, between::folder_name(info));
        if let Some(branch) = info.workdir.branch() {
            detail.push_str(" \u{b7} ");
            detail.push_str(branch);
        }
        let state = match between::state_word(info) {
            "archived" => "Archived",
            "in a terminal" => "In a terminal",
            "closed" => "Closed",
            "working" => "Working",
            "waits for the user" => "Waits for you",
            "idle" => "Idle",
            _ => "Ended",
        };
        Row {
            id: info.id.clone(),
            title: info.title.clone(),
            detail,
            state,
            waits: info.state == SessionState::NeedsApproval,
            refused: between::cannot_take(info),
        }
    }

    fn matches(&self, query: &str) -> bool {
        let text = format!("{} {}", self.title, self.detail).to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    }
}

/// Where the text goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum To {
    Session(SessionId),
    /// A New session draft.
    New,
}

pub(crate) enum PickerEvent {
    Close,
    Put {
        to: To,
        /// Also show that session.
        open: bool,
    },
}

pub struct SendPicker {
    from: Peer,
    text: String,
    pub(crate) query: Entity<InputState>,
    rows: Vec<Row>,
    chosen: To,
    /// What had the keys before.
    back: Option<FocusHandle>,
    /// The filter the choice was last made for.
    seen: String,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<PickerEvent> for SendPicker {}

impl SendPicker {
    fn new(
        from: Peer,
        text: String,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let back = window.focused(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions"));
        let subscription = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.follow_query(cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        let mut picker = Self {
            from,
            text,
            query,
            rows,
            chosen: To::New,
            back,
            seen: String::new(),
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        };
        picker.chosen = picker.choices().swap_remove(0);
        picker
    }

    fn shown(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|row| row.matches(&self.seen))
    }

    /// What the arrows go over: a session that cannot take text is passed.
    fn choices(&self) -> Vec<To> {
        self.shown()
            .filter(|row| row.refused.is_none())
            .map(|row| To::Session(row.id.clone()))
            .chain([To::New])
            .collect()
    }

    fn follow_query(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().trim().to_lowercase();
        if query != self.seen {
            self.seen = query;
            self.chosen = self.choices().swap_remove(0);
            self.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    fn step(&mut self, by: usize, cx: &mut Context<Self>) {
        let choices = self.choices();
        let at = choices.iter().position(|c| *c == self.chosen).unwrap_or(0);
        self.chosen = choices[(at + by) % choices.len()].clone();
        let shown = self
            .shown()
            .position(|r| self.chosen == To::Session(r.id.clone()));
        if let Some(at) = shown {
            self.scroll.scroll_to_item(at);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(self.choices().len() - 1, cx),
            "enter" => cx.emit(PickerEvent::Put {
                to: self.chosen.clone(),
                open: event.keystroke.modifiers.secondary(cx),
            }),
            "escape" => cx.emit(PickerEvent::Close),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, at: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let to = To::Session(row.id.clone());
        let chosen = self.chosen == to;
        let small = |text: String| {
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(text)
        };
        let mut name = format!("{}, {}, {}", row.title, row.detail, row.state);
        if let Some(reason) = row.refused {
            name = format!("{name}. {reason}");
        }
        div()
            .id(ElementId::Name(format!("send-row-{at}").into()))
            .aria_label(name)
            .aria_selected(chosen)
            .flex_shrink_0()
            .py(size(theme::SPACE_6))
            .px(size(theme::SPACE_12))
            .flex()
            .gap(size(theme::SPACE_10))
            .when(chosen, |r| r.bg(color(theme::SELECTED)))
            .map(|r| match row.refused {
                Some(_) => r.opacity(theme::DISABLED_OPACITY),
                None => r
                    .cursor_pointer()
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                        cx.emit(PickerEvent::Put {
                            to: to.clone(),
                            open: event.modifiers().secondary(cx),
                        })
                    })),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(row.title.clone()),
                            )
                            .child(
                                small(row.state.to_owned())
                                    .flex_shrink_0()
                                    .when(row.waits, |s| s.text_color(color(theme::WARNING))),
                            ),
                    )
                    .child(small(row.detail.clone()).truncate())
                    .children(row.refused.map(|reason| small(reason.to_owned()))),
            )
            .test_support()
            .into_any_element()
    }
}

impl Render for SendPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = {
            let shown: Vec<&Row> = self.shown().collect();
            shown
                .iter()
                .enumerate()
                .map(|(at, row)| self.row(at, row, cx))
                .collect()
        };
        let line = |text: &'static str| {
            div()
                .id("send-none")
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child(text)
                .test_support()
        };
        let none = if self.rows.is_empty() {
            Some(line("No other session in this workspace."))
        } else {
            rows.is_empty().then(|| line("No session matches."))
        };
        let new = self.chosen == To::New;
        div()
            .id("send-picker")
            .aria_label("Send to session")
            // Clicks in the picker must not reach the backdrop under it.
            .occlude()
            .w(size(theme::PICKER_WIDTH))
            .flex()
            .flex_col()
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .overflow_hidden()
            .text_size(theme::text(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)),
            )
            .child(
                div()
                    .pt(size(theme::SPACE_10))
                    .px(size(theme::SPACE_12))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("Send to session"),
            )
            .when(!self.rows.is_empty(), |picker| {
                picker.child(
                    div().p(size(theme::SPACE_8)).child(
                        div()
                            .id("send-query")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::PRIMARY))
                            .bg(color(theme::BACKGROUND))
                            .child(
                                Input::new(&self.query)
                                    .appearance(false)
                                    .px_0()
                                    .text_size(theme::text(theme::TEXT_BASE)),
                            )
                            .test_support(),
                    ),
                )
            })
            .children(none)
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("send-list")
                            .flex()
                            .flex_col()
                            .max_h(size(theme::PICKER_LIST_HEIGHT))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows)
                            .test_support(),
                    )
                    .child(scrollbars::top_dropdown(&self.scroll, cx)),
            )
            .child(
                div()
                    .mt(size(theme::SPACE_4))
                    .h(gpui_kit::px(1.))
                    .bg(color(theme::BORDER_STRONG)),
            )
            .child(
                div()
                    .id("send-new")
                    .aria_label("New session, draft, not sent")
                    .aria_selected(new)
                    .my(size(theme::SPACE_4))
                    .h(size(theme::MENU_ITEM_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .cursor_pointer()
                    .when(new, |r| r.bg(color(theme::SELECTED)))
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .child(codicon(Codicon::Add, theme::ICON_SIZE_SMALL, theme::MUTED))
                    .child(
                        div()
                            .flex_1()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child("New session"),
                    )
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("draft, not sent"),
                    )
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(PickerEvent::Put {
                            to: To::New,
                            open: true,
                        })
                    }))
                    .test_support(),
            )
            .test_support()
    }
}

impl Shell {
    /// The picker for `text` of session `from` (FR-001).
    pub(crate) fn send_to_session(
        &mut self,
        from: &SessionId,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(peer) = agents.session(from).map(|s| Peer::from(&s.info)) else {
            return;
        };
        let mut others: Vec<&SessionInfo> = agents
            .sessions()
            .iter()
            .map(|s| &s.info)
            .filter(|s| s.id != *from && !s.read_only)
            .collect();
        others.sort_by_key(|s| std::cmp::Reverse(s.created_at));
        let rows = others.into_iter().map(Row::of).collect();
        self.close_top_dropdowns(window, cx);
        let text = text.to_owned();
        let picker = cx.new(|cx| SendPicker::new(peer, text, rows, window, cx));
        cx.subscribe_in(
            &picker,
            window,
            |this, picker, event: &PickerEvent, window, cx| {
                this.send_picker = None;
                if let Some(back) = picker.read(cx).back.clone() {
                    window.focus(&back, cx);
                }
                if let PickerEvent::Put { to, open } = event {
                    let (from, text) = {
                        let p = picker.read(cx);
                        (p.from.clone(), p.text.clone())
                    };
                    this.put_into(&from, &text, to, *open, window, cx);
                }
                cx.notify();
            },
        )
        .detach();
        self.send_picker = Some(picker);
        cx.notify();
    }

    /// "Send to Session…" on a message.
    pub(crate) fn send_entry(
        &mut self,
        id: &SessionId,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let entry = agents
            .session(id)
            .and_then(|s| s.conversation.entries().get(ix));
        if let Some(text) = entry.and_then(coris_agent::entry_markdown) {
            self.send_to_session(id, &text, window, cx);
        }
    }

    /// "Send to Session…" of a whole session: the agent's last answer.
    pub(crate) fn send_last_answer(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let answer = agents.session(id).and_then(|s| {
            let mut entries = s.conversation.entries().iter().rev();
            entries.find_map(|e| match e {
                Entry::Agent { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
        });
        match answer {
            Some(text) => self.send_to_session(id, &text, window, cx),
            None => crate::toast::show(
                crate::toast::Toast::note("There is no answer to send yet."),
                window,
                cx,
            ),
        }
    }

    /// The text as a quote behind what the message box holds; nothing is
    /// sent (US1.4).
    fn put_into(
        &mut self,
        from: &Peer,
        text: &str,
        to: &To,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handed = between::handed(text, from);
        let id = match to {
            To::Session(id) => id,
            To::New => {
                let folder = self.agents.read(cx).session(&from.id);
                let folder = folder.map(|s| s.info.folder.clone());
                self.open_draft(folder, window, cx);
                if let Some(draft) = &self.draft {
                    let task = draft.read(cx).task.clone();
                    append_quote(&task, &handed, window, cx);
                }
                return;
            }
        };
        let agents = self.agents.read(cx);
        let found = agents.session(id).map(|s| {
            let refused = between::cannot_take(&s.info);
            (s.composer.clone(), s.info.title.clone(), refused)
        });
        let Some((composer, title, refused)) = found else {
            return;
        };
        // The list was drawn a while ago.
        if let Some(reason) = refused {
            crate::toast::show(crate::toast::Toast::note(reason), window, cx);
            return;
        }
        append_quote(&composer, &handed, window, cx);
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.handed = true;
            }
            cx.notify();
        });
        if open {
            self.select_session(id, window, cx);
            composer.update(cx, |c, cx| c.focus(window, cx));
            return;
        }
        let (shell, id) = (cx.entity().downgrade(), id.clone());
        let toast = crate::toast::Toast::done(format!(
            "Put into the message box of \u{201c}{title}\u{201d}"
        ))
        .action(
            "Open",
            std::rc::Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| this.select_session(&id, window, cx))
                    .ok();
            }),
        );
        crate::toast::show(toast, window, cx);
    }

    pub(crate) fn send_picker_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.send_picker.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("send-picker-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(picker) = &this.send_picker {
                                picker.update(cx, |_, cx| cx.emit(PickerEvent::Close));
                            }
                        })),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::TITLE_BAR_HEIGHT + theme::SPACE_6))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(picker),
                )
                .into_any_element(),
        )
    }
}

pub(crate) fn append_quote(
    input: &Entity<gpui_kit::component::input::TextareaState>,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    input.update(cx, |c, cx| {
        let draft = c.value();
        c.set_cursor_position(crate::chat::end_of(&draft), window, cx);
        c.insert(coris_agent::quote_insertion(text, &draft, ""), window, cx);
    });
}
