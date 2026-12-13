//! Composer: one rounded field with the session's agent, model and mode on
//! its bottom row (`027` contracts/ui.md, R15). ⏎ sends, ⇧⏎ adds a line;
//! while a turn runs, Send is Stop. The model and mode buttons open their
//! popups (`Main.dc.html` @ `c31c1b2`); ⇧⇥ switches to the next mode.
//! A slash, or the Commands button, opens the agent's commands and skills.

use coris_agent::{
    ConfigChoice, ConfigKind, ModeChoice, SessionId, SessionInfo, SessionState, SlashCommand,
    insert_command, matching_commands,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Position, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, ElementId, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    deferred, div,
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

gpui_kit::actions!(
    composer,
    [
        NextMode,
        CommandUp,
        CommandDown,
        PickCommand,
        CompleteCommand,
        CloseCommands
    ]
);

/// Shift Tab in the composer switches modes. Bound in the composer's own
/// context, after the input's bindings, so it wins over the input's
/// outdent there and nowhere else. While the commands menu is open, the
/// arrows move in it, ⏎ and ⇥ pick, Esc closes it.
pub fn init(cx: &mut gpui_kit::App) {
    use gpui_kit::KeyBinding;
    const MENU: Option<&str> = Some("Commands > Input");
    cx.bind_keys([
        KeyBinding::new("shift-tab", NextMode, Some("Composer > Input")),
        KeyBinding::new("up", CommandUp, MENU),
        KeyBinding::new("down", CommandDown, MENU),
        KeyBinding::new("enter", PickCommand, MENU),
        KeyBinding::new("tab", CompleteCommand, MENU),
        KeyBinding::new("escape", CloseCommands, MENU),
    ]);
}

/// The commands the menu lists: those the slash being typed matches, else
/// all of them.
pub(crate) fn listed_commands<'a>(info: &'a SessionInfo, text: &str) -> Vec<&'a SlashCommand> {
    matching_commands(&info.commands, text).unwrap_or_else(|| info.commands.iter().collect())
}

/// Which composer popup is open; one at a time (`Main.dc.html` @ `c31c1b2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMenu {
    Model,
    Mode,
    /// The session usage popover of the chat header (`4ec2942`), which
    /// shares the one-popup rule.
    Usage,
    /// The agent's commands and skills, opened by a slash or the Commands
    /// button.
    Commands,
}

pub fn render(
    info: &SessionInfo,
    input: &Entity<TextareaState>,
    menu: Option<ComposerMenu>,
    (pick, scroll): (usize, &gpui_kit::ScrollHandle),
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let id = info.id.clone();
    let commands_open = menu == Some(ComposerMenu::Commands);
    let live = info.state.is_live_turn();
    let reason = disabled_reason(&info.state);
    let hint = match &info.state {
        SessionState::Done => Some("Send a message to continue"),
        _ => reason,
    };
    let model = info
        .config
        .iter()
        .find(|c| c.kind == ConfigKind::Model)
        .cloned();
    let effort = info
        .config
        .iter()
        .find(|c| c.kind == ConfigKind::Effort)
        .cloned();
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
    let model_control = (model.is_some() || effort.is_some()).then(|| {
        let open = menu == Some(ComposerMenu::Model);
        let toggle = id.clone();
        let name = model
            .as_ref()
            .map_or_else(|| "Model".to_owned(), |m| m.current_name().to_owned());
        div()
            .relative()
            .child(
                control()
                    .id("composer-model")
                    .cursor_pointer()
                    .when(open, |c| c.bg(color(theme::ELEVATED)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .children(effort.as_ref().map(|e| {
                        div()
                            .text_color(color(theme::MUTED))
                            .child(e.current_name().to_owned())
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_composer_menu(&toggle, ComposerMenu::Model, cx)
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    popup("model-menu", theme::MODEL_MENU_WIDTH)
                        .left_0()
                        .child(model_menu(info, model.as_ref(), effort.as_ref(), cx))
                        .test_support(),
                ))
            })
    });
    let mode_control = (!modes.available.is_empty()).then(|| {
        let open = menu == Some(ComposerMenu::Mode);
        let toggle = id.clone();
        let current = modes.current_choice().cloned();
        let danger = current.as_ref().is_some_and(|m| m.skips_permissions);
        div()
            .relative()
            .child(
                control()
                    .id("composer-mode")
                    .cursor_pointer()
                    .when(open, |c| c.bg(color(theme::ELEVATED)))
                    .when(danger, |c| c.text_color(color(theme::DANGER)))
                    .child(letter(
                        current.as_ref().map_or("?".to_owned(), mode_letter),
                        theme::MUTED,
                    ))
                    .child(current.map_or_else(|| "Mode".to_owned(), |m| m.name))
                    .child(div().text_color(color(theme::MUTED)).child("\u{25be}"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_composer_menu(&toggle, ComposerMenu::Mode, cx)
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    popup("mode-menu", theme::MODE_MENU_WIDTH)
                        .right_0()
                        .child(mode_menu(info, cx))
                        .test_support(),
                ))
            })
    });
    let commands_control = (!info.commands.is_empty()).then(|| {
        let toggle = id.clone();
        div()
            .id("composer-commands")
            .size(size(theme::CONTROL_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(size(theme::RADIUS_BUTTON))
            .cursor_pointer()
            .aria_label("Commands")
            .when(commands_open, |c| c.bg(color(theme::ELEVATED)))
            .hover(|c| c.bg(color(theme::ELEVATED)))
            .child(icon(IconName::SquareSlash, theme::ICON_SIZE, theme::MUTED))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.toggle_commands(&toggle, window, cx)
            }))
            .test_support()
    });
    // The commands menu opens above the whole field, so the text being
    // typed stays in view while it filters.
    let commands_popup = commands_open.then(|| {
        let text = input.read(cx).value();
        deferred(
            popup("commands-menu", theme::COMMANDS_MENU_WIDTH)
                .left_0()
                .bottom_full()
                .mb(size(theme::COMPOSER_MENU_GAP))
                .child(commands_menu(info, &text, pick, scroll, cx))
                .test_support(),
        )
    });
    div()
        .id("composer")
        .w_full()
        .max_w(size(theme::CHAT_MAX_WIDTH))
        .flex_shrink_0()
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_18))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .rounded(size(theme::RADIUS_COMPOSER))
                .bg(color(theme::SUNKEN))
                .children(commands_popup)
                .child(
                    div()
                        .key_context(if commands_open {
                            "Composer Commands"
                        } else {
                            "Composer"
                        })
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
                        .children(commands_control)
                        .child(
                            control()
                                .id("composer-agent")
                                .bg(color(theme::ELEVATED))
                                .child(dot(theme::AGENT, theme::DOT_SIZE))
                                .child(info.agent_name.clone()),
                        )
                        .children(model_control)
                        .child(div().flex_1())
                        .children(hint.map(|hint| {
                            div()
                                .id("composer-hint")
                                .text_size(size(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(hint)
                                .test_support()
                        }))
                        .children(mode_control)
                        .child(send),
                ),
        )
        .test_support()
}

/// The frame of a composer popup, opening upward from its button.
fn popup(id: &'static str, width: f32) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .absolute()
        .bottom(size(theme::CONTROL_HEIGHT + theme::COMPOSER_MENU_GAP))
        .w(size(width))
        .py(size(theme::SPACE_6))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(size(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
}

/// A popup row: a name with the agent's line under it, a tick on the
/// current one.
fn menu_row(
    id: ElementId,
    lead: Option<gpui_kit::AnyElement>,
    name: String,
    hint: Option<String>,
    current: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_6))
        .cursor_pointer()
        .when(current, |r| r.bg(color(theme::SELECTED)))
        .hover(|r| r.bg(color(theme::BORDER_STRONG)))
        .children(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(name),
                )
                .children(hint.map(|hint| {
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(hint)
                })),
        )
        .child(
            div()
                .w(size(theme::SPACE_14))
                .text_color(color(theme::SUCCESS))
                .child(if current { "\u{2713}" } else { "" }),
        )
}

fn menu_heading(text: &'static str) -> gpui_kit::Div {
    div()
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_6))
        .text_size(size(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

fn menu_footer(text: String) -> gpui_kit::Div {
    div()
        .h(size(theme::COMPOSER_MENU_FOOTER_HEIGHT))
        .mt(size(theme::SPACE_4))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text)
}

fn model_menu(
    info: &SessionInfo,
    model: Option<&ConfigChoice>,
    effort: Option<&ConfigChoice>,
    cx: &mut Context<Shell>,
) -> gpui_kit::Div {
    let mut body = div().flex().flex_col();
    if let Some(model) = model {
        body = body.child(menu_heading("MODEL"));
        for (i, value) in model.values.iter().enumerate() {
            let (sid, option, picked) = (info.id.clone(), model.id.clone(), value.value.clone());
            body = body.child(
                menu_row(
                    ElementId::Name(format!("model-{i}").into()),
                    None,
                    value.name.clone(),
                    value.description.clone(),
                    value.value == model.current,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pick_config(&sid, &option, &picked, true, cx)
                }))
                .test_support(),
            );
        }
    }
    if let Some(effort) = effort {
        let at = effort
            .values
            .iter()
            .position(|v| v.value == effort.current)
            .unwrap_or(0);
        let mut track = div()
            .id("effort")
            .h(size(theme::EFFORT_TRACK_HEIGHT))
            .px(size(theme::SPACE_2))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_2))
            .rounded(size(theme::EFFORT_TRACK_HEIGHT / 2.))
            .bg(color(theme::SUNKEN))
            .border_1()
            .border_color(color(theme::BORDER_STRONG));
        for (i, value) in effort.values.iter().enumerate() {
            let (sid, option, picked) = (info.id.clone(), effort.id.clone(), value.value.clone());
            let (side, token) = match i.cmp(&at) {
                std::cmp::Ordering::Equal => (theme::EFFORT_DOT_CURRENT, theme::FOREGROUND_BRIGHT),
                std::cmp::Ordering::Less => (theme::EFFORT_DOT, theme::MUTED),
                std::cmp::Ordering::Greater => (theme::EFFORT_DOT, theme::SUBTLE),
            };
            track = track.child(
                div()
                    .id(ElementId::Name(format!("effort-{i}").into()))
                    .size(size(theme::EFFORT_STEP))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .aria_label(value.name.clone())
                    .child(div().size(size(side)).rounded_full().bg(color(token)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pick_config(&sid, &option, &picked, false, cx)
                    }))
                    .test_support(),
            );
        }
        if model.is_some() {
            body = body.child(
                div()
                    .h(size(1.))
                    .my(size(theme::SPACE_6))
                    .bg(color(theme::BORDER_STRONG)),
            );
        }
        body = body.child(
            div()
                .h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(effort.name.clone()),
                )
                .child(
                    div()
                        .text_color(color(theme::MUTED))
                        .child(format!("({})", effort.current_name())),
                )
                .child(div().flex_1())
                .child(track.test_support()),
        );
    }
    body.child(menu_footer(format!(
        "The list comes from {}. This session only.",
        info.agent_name
    )))
}

fn mode_menu(info: &SessionInfo, cx: &mut Context<Shell>) -> gpui_kit::Div {
    let mut body = div().flex().flex_col().child(
        div()
            .px(size(theme::SPACE_12))
            .pt(size(theme::SPACE_4))
            .pb(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .child(
                div()
                    .flex_1()
                    .text_size(size(theme::TEXT_XS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::MUTED))
                    .child("MODE"),
            )
            .child(keycap("Shift"))
            .child(keycap("Tab"))
            .child(
                div()
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("to switch"),
            ),
    );
    for (i, mode) in info.modes.available.iter().enumerate() {
        let (sid, mode_id) = (info.id.clone(), mode.id.clone());
        let lead = match mode_icon(mode) {
            Some(name) => icon(name, theme::MODE_ICON_SIZE, theme::MUTED).into_any_element(),
            None => letter(mode_letter(mode), theme::MUTED).into_any_element(),
        };
        body = body.child(
            menu_row(
                ElementId::Name(format!("mode-{i}").into()),
                Some(
                    div()
                        .pt(size(theme::SPACE_2))
                        .child(lead)
                        .into_any_element(),
                ),
                mode.name.clone(),
                mode.description.clone(),
                Some(&mode.id) == info.modes.current.as_ref(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.pick_mode(&sid, &mode_id, window, cx)
            }))
            .test_support(),
        );
    }
    body.child(menu_footer("This session only".into()))
}

/// The agent's commands and skills that match the slash being typed; the
/// highlighted row is what ⏎ picks.
fn commands_menu(
    info: &SessionInfo,
    text: &str,
    pick: usize,
    scroll: &gpui_kit::ScrollHandle,
    cx: &mut Context<Shell>,
) -> gpui_kit::Div {
    let listed = listed_commands(info, text);
    let mut rows = div()
        .id("commands-list")
        .max_h(size(theme::COMMANDS_MENU_MAX_HEIGHT))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col();
    if listed.is_empty() {
        rows = rows.child(
            div()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child("No command matches"),
        );
    }
    for (i, command) in listed.iter().enumerate() {
        let sid = info.id.clone();
        rows = rows.child(
            div()
                .id(ElementId::Name(format!("command-{i}").into()))
                .flex()
                .flex_col()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .cursor_pointer()
                .when(i == pick, |r| r.bg(color(theme::SELECTED)))
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .child(
                    div()
                        .flex()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(format!("/{}", command.name)),
                        )
                        .children(
                            command
                                .hint
                                .clone()
                                .map(|hint| div().text_color(color(theme::SUBTLE)).child(hint)),
                        ),
                )
                .when(!command.description.is_empty(), |r| {
                    r.child(
                        div()
                            .truncate()
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(command.description.clone()),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick_command(&sid, Some(i), window, cx);
                }))
                .test_support(),
        );
    }
    div()
        .flex()
        .flex_col()
        .child(menu_heading("COMMANDS"))
        .child(rows)
        .child(menu_footer(format!(
            "Commands and skills from {}. This session only.",
            info.agent_name
        )))
}

pub(crate) fn keycap(text: &'static str) -> gpui_kit::Div {
    div()
        .h(size(theme::KEYCAP_HEIGHT))
        .px(size(theme::SPACE_4))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::PANEL))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(size(theme::TEXT_XS))
        .child(text)
}

/// A letter in a ring: the mode button's mark, and the mark of a mode
/// without an icon.
fn letter(text: String, token: u32) -> gpui_kit::Div {
    div()
        .size(size(theme::MODE_LETTER_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(color(token))
        .text_size(size(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// The design's icons for the usual modes, found by the agent's id or name.
fn mode_icon(mode: &ModeChoice) -> Option<IconName> {
    let both = format!("{} {}", mode.id, mode.name).to_lowercase();
    if both.contains("plan") {
        Some(IconName::ClipboardList)
    } else if both.contains("accept") || both.contains("edit") {
        Some(IconName::Code)
    } else if both.contains("default") || both.contains("ask") {
        Some(IconName::Hand)
    } else {
        None
    }
}

/// The mode button's letter: "?" for asking, "E" for accepting edits, "P"
/// for planning, else the name's first letter.
fn mode_letter(mode: &ModeChoice) -> String {
    match mode_icon(mode) {
        Some(IconName::Hand) => "?".into(),
        Some(IconName::Code) => "E".into(),
        Some(IconName::ClipboardList) => "P".into(),
        _ => mode
            .name
            .chars()
            .next()
            .map_or("?".into(), |c| c.to_uppercase().collect()),
    }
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
    /// Opens `menu` for the session, or closes it when it is open; one
    /// popup at a time.
    pub(crate) fn toggle_composer_menu(
        &mut self,
        id: &SessionId,
        menu: ComposerMenu,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.menu = (s.menu != Some(menu)).then_some(menu);
            }
            cx.notify();
        });
    }

    /// Closes the session's popup; false when none was open.
    pub(crate) fn close_composer_menu(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        self.agents.update(cx, |a, cx| {
            let open = a.session_mut(id).and_then(|s| s.menu.take()).is_some();
            if open {
                cx.notify();
            }
            open
        })
    }

    /// The composer's text changed: a slash being typed opens the commands
    /// menu at its first row, other text closes it.
    pub(crate) fn composer_changed(
        &mut self,
        composer: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) {
        let text = composer.read(cx).value();
        self.agents.update(cx, |a, cx| {
            let Some(id) = a
                .sessions()
                .iter()
                .find(|s| s.composer == *composer)
                .map(|s| s.info.id.clone())
            else {
                return;
            };
            let Some(s) = a.session_mut(&id) else { return };
            let typing =
                !s.info.commands.is_empty() && matching_commands(&s.info.commands, &text).is_some();
            if typing {
                s.menu = Some(ComposerMenu::Commands);
                s.command_pick = 0;
                s.command_scroll.scroll_to_item(0);
                cx.notify();
            } else if s.menu == Some(ComposerMenu::Commands) {
                s.menu = None;
                cx.notify();
            }
        });
    }

    /// The Commands button: closes an open menu; else opens it, typing the
    /// slash into an empty composer.
    fn toggle_commands(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(composer) = self.agents.read(cx).session(id).map(|s| s.composer.clone()) else {
            return;
        };
        let open = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            let open = s.menu != Some(ComposerMenu::Commands);
            s.menu = open.then_some(ComposerMenu::Commands);
            s.command_pick = 0;
            cx.notify();
            Some(open)
        });
        composer.update(cx, |c, cx| {
            if open == Some(true) && c.value().is_empty() {
                c.set_value("/", window, cx);
                c.set_cursor_position(Position::new(0, 1), window, cx);
            }
            c.focus(window, cx);
        });
    }

    /// Moves the commands menu's highlight by `delta`, wrapping.
    pub(crate) fn move_command_pick(
        &mut self,
        id: &SessionId,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            let Some(s) = a.session_mut(id) else { return };
            let text = s.composer.read(cx).value();
            let count = listed_commands(&s.info, &text).len();
            if count == 0 {
                return;
            }
            s.command_pick = (s.command_pick as isize + delta).rem_euclid(count as isize) as usize;
            s.command_scroll.scroll_to_item(s.command_pick);
            cx.notify();
        });
    }

    /// Puts the listed command at `ix` (the highlighted one when `None`)
    /// into the composer, after a slash being typed is removed, and closes
    /// the menu; false when no command is listed there.
    pub(crate) fn pick_command(
        &mut self,
        id: &SessionId,
        ix: Option<usize>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let picked = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            s.menu = None;
            cx.notify();
            let text = s.composer.read(cx).value();
            let name = listed_commands(&s.info, &text)
                .get(ix.unwrap_or(s.command_pick))?
                .name
                .clone();
            Some((s.composer.clone(), insert_command(&text, &name), name))
        });
        let Some((composer, value, name)) = picked else {
            return false;
        };
        // The caret goes after "/name ", where the command's text starts.
        let caret = name.encode_utf16().count() as u32 + 2;
        composer.update(cx, |c, cx| {
            c.set_value(value, window, cx);
            c.set_cursor_position(Position::new(0, caret), window, cx);
        });
        true
    }

    /// A value of one of the agent's options; a model closes the menu, an
    /// effort step keeps it open.
    fn pick_config(
        &mut self,
        id: &SessionId,
        option: &str,
        value: &str,
        close: bool,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            a.set_config(id, option, value, cx);
            if close && let Some(s) = a.session_mut(id) {
                s.menu = None;
            }
            cx.notify();
        });
    }

    /// Shift Tab: the next of the agent's modes.
    pub(crate) fn next_mode(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let next = self
            .agents
            .read(cx)
            .session(id)
            .and_then(|s| s.info.modes.next().map(|m| m.id.clone()));
        match next {
            Some(mode) => {
                self.pick_mode(id, &mode, window, cx);
                true
            }
            None => false,
        }
    }

    /// Switches to `mode`; one that skips permissions is confirmed once per
    /// session (R6).
    pub(crate) fn pick_mode(
        &mut self,
        id: &SessionId,
        mode: &str,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            s.menu = None;
            cx.notify();
            let choice = s.info.modes.available.iter().find(|m| m.id == mode)?;
            Some((
                choice.name.clone(),
                choice.skips_permissions,
                s.skip_confirmed,
            ))
        });
        let Some((name, skips, confirmed)) = found else {
            return;
        };
        if !skips || confirmed {
            self.agents.update(cx, |a, cx| a.set_mode(id, mode, cx));
            return;
        }
        let shell = cx.entity().downgrade();
        let (id, mode) = (id.clone(), mode.to_owned());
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
                            this.agents.update(cx, |a, cx| {
                                if let Some(s) = a.session_mut(&id) {
                                    s.skip_confirmed = true;
                                }
                                a.set_mode(&id, &mode, cx);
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
