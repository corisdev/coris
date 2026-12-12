//! Composer: one rounded field with the session's agent, model and mode on
//! its bottom row (`027` contracts/ui.md, R15). ⏎ sends, ⇧⏎ adds a line;
//! while a turn runs, Send is Stop.

use coris_agent::{SessionId, SessionInfo, SessionState};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
};

use crate::Shell;
use crate::theme::{self, color, size};
use crate::widgets::{dot, icon};

/// Why the composer does not take a message, if it does not.
pub fn disabled_reason(state: &SessionState) -> Option<&'static str> {
    match state {
        SessionState::Starting => Some("Starting\u{2026}"),
        SessionState::Failed { .. } => Some("The session failed: retry it from its row"),
        _ => None,
    }
}

pub fn render(
    info: &SessionInfo,
    input: &Entity<TextareaState>,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = info.id.clone();
    let live = info.state.is_live_turn();
    let reason = disabled_reason(&info.state);
    let hint = match &info.state {
        SessionState::Done => Some("Send a message to continue"),
        _ => reason,
    };
    let model = info.config.iter().find(|c| c.id == "model").cloned();
    let modes = info.modes.clone();
    let send = {
        let id = id.clone();
        let input = input.clone();
        div()
            .id("composer-send")
            .size(size(theme::SEND_BUTTON_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_CARD))
            .bg(color(theme::AGENT))
            .cursor_pointer()
            .when(reason.is_some(), |b| b.opacity(theme::DISABLED_OPACITY))
            .child(if live {
                icon(IconName::Square, theme::ICON_SIZE_SMALL, theme::PANEL)
            } else {
                icon(IconName::ArrowUp, theme::ICON_SIZE, theme::PANEL)
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if live {
                    this.agents.read(cx).cancel(&id);
                } else {
                    this.send_from(&input, window, cx);
                }
            }))
            .test_support()
    };
    div()
        .id("composer")
        .w_full()
        .max_w(size(theme::CHAT_MAX_WIDTH))
        .flex_shrink_0()
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_18))
        .child(
            div()
                .flex()
                .flex_col()
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_COMPOSER))
                .bg(color(theme::SUNKEN))
                .child(
                    div()
                        .pt(size(theme::SPACE_10))
                        .pb(size(theme::SPACE_4))
                        .px(size(theme::SPACE_14))
                        .child(
                            Textarea::new(input)
                                .appearance(false)
                                .disabled(reason.is_some())
                                .text_size(size(theme::TEXT_INPUT)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_4))
                        .pt(size(theme::SPACE_6))
                        .px(size(theme::SPACE_8))
                        .pb(size(theme::SPACE_8))
                        .text_size(size(theme::TEXT_BASE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(
                            control()
                                .id("composer-agent")
                                .bg(color(theme::ELEVATED))
                                .child(dot(theme::AGENT, theme::DOT_SIZE))
                                .child(info.agent_name.clone()),
                        )
                        .children(model.map(|model| {
                            let id = id.clone();
                            let current = model
                                .values
                                .iter()
                                .find(|(v, _)| *v == model.current)
                                .map_or(model.current.clone(), |(_, n)| n.clone());
                            control()
                                .id("composer-model")
                                .cursor_pointer()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(current))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.cycle_model(&id, cx)
                                }))
                                .test_support()
                        }))
                        .child(div().flex_1())
                        .children(hint.map(|hint| {
                            div()
                                .id("composer-hint")
                                .text_size(size(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(hint)
                                .test_support()
                        }))
                        .when(!modes.available.is_empty(), |row| {
                            let id = id.clone();
                            let current = modes
                                .available
                                .iter()
                                .find(|m| Some(&m.id) == modes.current.as_ref())
                                .map_or_else(|| "Mode".to_owned(), |m| m.name.clone());
                            let danger = modes
                                .available
                                .iter()
                                .find(|m| Some(&m.id) == modes.current.as_ref())
                                .is_some_and(|m| m.skips_permissions);
                            row.child(
                                control()
                                    .id("composer-mode")
                                    .cursor_pointer()
                                    .when(danger, |c| c.text_color(color(theme::DANGER)))
                                    .child(current)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.cycle_mode(&id, window, cx)
                                        },
                                    ))
                                    .test_support(),
                            )
                        })
                        .child(send),
                ),
        )
        .test_support()
}

/// A 28 px high labelled control, such as the agent selector.
fn control() -> gpui_kit::Div {
    div()
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .whitespace_nowrap()
}

impl Shell {
    /// The next value of the agent's `model` option.
    fn cycle_model(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let next = self.agents.read(cx).session(id).and_then(|s| {
            let model = s.info.config.iter().find(|c| c.id == "model")?;
            let at = model.values.iter().position(|(v, _)| *v == model.current)?;
            let (value, _) = &model.values[(at + 1) % model.values.len()];
            Some(value.clone())
        });
        if let Some(value) = next {
            self.agents
                .update(cx, |a, _| a.set_config(id, "model", &value));
        }
    }

    /// The next mode; one that skips permissions is confirmed once per
    /// session (R6).
    fn cycle_mode(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let next = self.agents.read(cx).session(id).and_then(|s| {
            let modes = &s.info.modes;
            let at = modes
                .available
                .iter()
                .position(|m| Some(&m.id) == modes.current.as_ref())
                .map_or(0, |i| (i + 1) % modes.available.len());
            let mode = modes.available.get(at)?;
            Some((
                mode.id.clone(),
                mode.name.clone(),
                mode.skips_permissions,
                s.skip_confirmed,
            ))
        });
        let Some((mode, name, skips, confirmed)) = next else {
            return;
        };
        if !skips || confirmed {
            self.agents.update(cx, |a, _| a.set_mode(id, &mode));
            return;
        }
        let shell = cx.entity().downgrade();
        let id = id.clone();
        crate::dialog::destructive(
            crate::dialog::Destructive {
                title: format!("Switch to {name}?").into(),
                names: Vec::new(),
                consequence: "The agent will act without asking you first.".into(),
                confirm: "Switch".into(),
                on_confirm: std::rc::Rc::new(move |_, cx| {
                    let (id, mode) = (id.clone(), mode.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.agents.update(cx, |a, _| {
                                if let Some(s) = a.session_mut(&id) {
                                    s.skip_confirmed = true;
                                }
                                a.set_mode(&id, &mode);
                            })
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }
}
