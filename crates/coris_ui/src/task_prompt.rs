//! What a task of `tasks.json` asks before it runs (`076` US2.4): a text, or
//! one of a list, in the place of the quick pick. The answers are for that
//! run only and are kept nowhere.

use std::collections::BTreeMap;

use coris_project::tasks::{Input, InputKind};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input as Field, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
};

use crate::theme::{self, color, size};
use crate::{Shell, scrollbars};

/// The answers, by the id of their input.
pub(crate) type Answers = BTreeMap<String, String>;
/// What the answers are for.
pub(crate) type Then = Box<dyn FnOnce(&mut Shell, Answers, &mut Window, &mut Context<Shell>)>;

pub(crate) enum PromptEvent {
    Close,
    /// Every input has its answer.
    Done,
}

pub(crate) struct TaskPrompt {
    inputs: Vec<Input>,
    /// The one asked now.
    at: usize,
    answers: Answers,
    field: Entity<InputState>,
    /// The highlighted row of a choice.
    picked: usize,
    scroll: ScrollHandle,
    /// Focused before the prompt.
    restore: Option<FocusHandle>,
    then: Option<Then>,
    _changed: Subscription,
}

impl EventEmitter<PromptEvent> for TaskPrompt {}

impl TaskPrompt {
    fn new(inputs: Vec<Input>, then: Then, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let restore = window.focused(cx);
        let (field, changed) = Self::ask(&inputs[0], window, cx);
        let mut prompt = Self {
            inputs,
            at: 0,
            answers: Answers::new(),
            field,
            picked: 0,
            scroll: ScrollHandle::new(),
            restore,
            then: Some(then),
            _changed: changed,
        };
        prompt.pick_default();
        prompt
    }

    /// A field for `input`, with its default; a password is not shown.
    fn ask(
        input: &Input,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let field = cx.new(|cx| {
            let state = InputState::new(window, cx);
            match &input.kind {
                InputKind::Text { password } => {
                    state.masked(*password).default_value(input.default.clone())
                }
                InputKind::Choice(_) => state.placeholder("Filter"),
            }
        });
        let changed = cx.subscribe(&field, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.picked = 0;
                cx.notify();
            }
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        (field, changed)
    }

    fn pick_default(&mut self) {
        let input = &self.inputs[self.at];
        self.picked = match &input.kind {
            InputKind::Choice(options) => options
                .iter()
                .position(|(_, value)| *value == input.default)
                .unwrap_or(0),
            InputKind::Text { .. } => 0,
        };
        self.scroll.scroll_to_item(self.picked);
    }

    /// The options whose label has the text of the field.
    fn options(&self, cx: &App) -> Vec<(String, String)> {
        let InputKind::Choice(options) = &self.inputs[self.at].kind else {
            return Vec::new();
        };
        let filter = self.field.read(cx).value().trim().to_lowercase();
        (options.iter())
            .filter(|(label, _)| label.to_lowercase().contains(&filter))
            .cloned()
            .collect()
    }

    fn answer(&mut self, answer: String, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.inputs[self.at].id.clone();
        self.answers.insert(id, answer);
        if self.at + 1 == self.inputs.len() {
            cx.emit(PromptEvent::Done);
            return;
        }
        self.at += 1;
        (self.field, self._changed) = Self::ask(&self.inputs[self.at], window, cx);
        self.pick_default();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.options(cx).len();
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(PromptEvent::Close),
            "up" if count > 0 => self.picked = (self.picked + count - 1) % count,
            "down" if count > 0 => self.picked = (self.picked + 1) % count,
            "enter" => match self.inputs[self.at].kind {
                InputKind::Text { .. } => {
                    let text = self.field.read(cx).value().to_string();
                    self.answer(text, window, cx);
                }
                InputKind::Choice(_) => {
                    if let Some((_, value)) = self.options(cx).into_iter().nth(self.picked) {
                        self.answer(value, window, cx);
                    }
                }
            },
            _ => return,
        }
        self.scroll.scroll_to_item(self.picked);
        cx.notify();
        cx.stop_propagation();
    }

    fn row(&self, n: usize, option: (String, String), cx: &mut Context<Self>) -> AnyElement {
        let (label, value) = option;
        div()
            .id(ElementId::Name(format!("task-prompt-row-{n}").into()))
            .h(size(theme::MENU_ITEM_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when(self.picked == n, |this| this.bg(color(theme::SELECTED)))
            .hover(|style| style.bg(color(theme::SELECTED)))
            .aria_label(label.clone())
            .child(div().flex_1().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.answer(value.clone(), window, cx);
            }))
            .test_support()
            .into_any_element()
    }
}

impl Render for TaskPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = &self.inputs[self.at];
        let text = input.description.clone();
        let choice = matches!(input.kind, InputKind::Choice(_));
        let options = self.options(cx).into_iter().enumerate();
        let rows: Vec<AnyElement> = options.map(|(n, o)| self.row(n, o, cx)).collect();
        div()
            .id("task-prompt")
            // Clicks in the prompt must not reach the backdrop under it.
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
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }),
            )
            .child(
                div()
                    .p(size(theme::SPACE_8))
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_6))
                    .child(
                        div()
                            .id("task-prompt-text")
                            .text_color(color(theme::MUTED))
                            .aria_label(text.clone())
                            .child(text)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("task-prompt-input")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::PRIMARY))
                            .bg(color(theme::BACKGROUND))
                            .child(
                                Field::new(&self.field)
                                    .appearance(false)
                                    .px_0()
                                    .text_size(theme::text(theme::TEXT_BASE)),
                            )
                            .test_support(),
                    ),
            )
            .when(choice, |this| {
                this.child(
                    div()
                        .relative()
                        .child(
                            div()
                                .id("task-prompt-list")
                                .flex()
                                .flex_col()
                                .max_h(size(theme::PICKER_LIST_HEIGHT))
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .pb(size(theme::MENU_PADDING))
                                .children(rows)
                                .test_support(),
                        )
                        .child(scrollbars::top_dropdown(&self.scroll, cx)),
                )
            })
            .test_support()
    }
}

impl Shell {
    /// Asks `inputs` one after another, then does `then`; Escape or a click
    /// outside does nothing.
    pub(crate) fn ask_inputs(
        &mut self,
        inputs: Vec<Input>,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_top_dropdowns(window, cx);
        let prompt = cx.new(|cx| TaskPrompt::new(inputs, then, window, cx));
        cx.subscribe_in(
            &prompt,
            window,
            |this, prompt, event: &PromptEvent, window, cx| {
                let run = match event {
                    PromptEvent::Close => None,
                    PromptEvent::Done => prompt.update(cx, |prompt, _| {
                        Some((prompt.then.take()?, std::mem::take(&mut prompt.answers)))
                    }),
                };
                this.close_task_prompt(window, cx);
                if let Some((then, answers)) = run {
                    then(this, answers, window, cx);
                }
            },
        )
        .detach();
        self.task_prompt = Some(prompt);
        cx.notify();
    }

    pub(crate) fn close_task_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.task_prompt.take() else {
            return;
        };
        if let Some(restore) = prompt.read(cx).restore.clone() {
            restore.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn task_prompt_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let prompt = self.task_prompt.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("task-prompt-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_task_prompt(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::TITLE_BAR_HEIGHT + theme::SPACE_6))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(prompt),
                )
                .into_any_element(),
        )
    }
}
