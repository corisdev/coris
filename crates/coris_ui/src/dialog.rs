//! Dialogs of `Dialogs.dc.html` that the git panel needs: the destructive
//! level (Discard changes) and the error level (a git call that failed).
//!
//! Built on the component library's dialog, which the window's root renders.
//! Element ids follow `013-dialogs`: `dialog` for the box, `dialog-cancel`
//! and `dialog-confirm` for its buttons, `dialog-details` for the toggle of
//! the error output. Enter runs the default button and Escape cancels; the
//! default of the destructive level is Cancel.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::theme::{self, color, size};
use crate::widgets::{Fonts, icon};

pub type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// "Discard changes in 1 file?": the safe choice is the default.
pub struct Destructive {
    pub title: SharedString,
    /// Names shown in the code font before `consequence`.
    pub names: Vec<SharedString>,
    pub consequence: SharedString,
    /// The button that destroys, named after what it destroys.
    pub confirm: SharedString,
    pub on_confirm: Action,
}

/// "Save changes to <file>?": Save is the default; Cancel and Escape leave
/// everything as it is.
pub struct SaveChanges {
    pub name: SharedString,
    pub on_save: Action,
    pub on_discard: Action,
}

/// What failed, what to do next, and git's output under Details.
pub struct Failure {
    pub title: SharedString,
    pub message: SharedString,
    pub details: SharedString,
    /// A next step git named, such as "Pull and retry".
    pub next: Option<(SharedString, Action)>,
}

pub fn destructive(d: Destructive, window: &mut Window, cx: &mut App) {
    let Destructive {
        title,
        names,
        consequence,
        confirm,
        on_confirm,
    } = d;
    let cancel_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, cx| {
        let mut body = div().flex().flex_wrap().gap_x(size(theme::SPACE_4));
        for name in &names {
            body = body.child(
                div()
                    .font_family(Fonts::mono(cx))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(name.clone()),
            );
        }
        let body = body.child(consequence.clone());
        let on_confirm = on_confirm.clone();
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", confirm.clone(), theme::DANGER)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    on_confirm(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Destructive,
            title.clone(),
            body.into_any_element(),
            footer,
        )
        // Enter confirms the dialog: here that is Cancel.
        .on_ok(|_, _, _| true)
    });
}

/// "Close terminal? <program> is still running."
pub fn close_terminal(program: String, on_confirm: Action, window: &mut Window, cx: &mut App) {
    destructive(
        Destructive {
            title: "Close terminal?".into(),
            names: vec![program.into()],
            consequence: " is still running.".into(),
            confirm: "Close".into(),
            on_confirm,
        },
        window,
        cx,
    );
}

/// "Quit Coris? N terminals have a running program."
pub fn quit_with_terminals(count: usize, on_confirm: Action, window: &mut Window, cx: &mut App) {
    let consequence = if count == 1 {
        "1 terminal has a running program.".to_string()
    } else {
        format!("{count} terminals have a running program.")
    };
    destructive(
        Destructive {
            title: "Quit Coris?".into(),
            names: Vec::new(),
            consequence: consequence.into(),
            confirm: "Quit".into(),
            on_confirm,
        },
        window,
        cx,
    );
}

/// The warning before git first writes in a folder that is not trusted:
/// "Trust and continue" runs `on_confirm`; Cancel is the default.
pub fn trust_git(folder: SharedString, on_confirm: Action, window: &mut Window, cx: &mut App) {
    let cancel_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, _| {
        let body = div().child(
            "Git runs this repository\u{2019}s hooks and the programs its config names, \
             such as core.fsmonitor and filters. Only do this for folders you trust.",
        );
        let on_confirm = on_confirm.clone();
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button(
                "dialog-confirm",
                "Trust and continue".into(),
                theme::ELEVATED,
            )
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
            .on_click(move |_: &ClickEvent, window, cx| {
                window.close_dialog(cx);
                on_confirm(window, cx);
            })
            .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Warning,
            format!("Trust {folder} and run git?").into(),
            body.into_any_element(),
            footer,
        )
        // Enter confirms the dialog: here that is Cancel.
        .on_ok(|_, _, _| true)
    });
}

pub fn save_changes(d: SaveChanges, window: &mut Window, cx: &mut App) {
    let SaveChanges {
        name,
        on_save,
        on_discard,
    } = d;
    window.open_dialog(cx, move |dialog, _, _| {
        let body = div().child(
            "You have unsaved edits in this tab. They are lost if you close it without saving.",
        );
        let discard = on_discard.clone();
        let save = on_save.clone();
        let enter = on_save.clone();
        let footer = vec![
            button(
                "dialog-discard",
                "Don\u{2019}t save".into(),
                theme::ELEVATED,
            )
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
            .on_click(move |_: &ClickEvent, window, cx| {
                window.close_dialog(cx);
                discard(window, cx);
            })
            .into_any_element(),
            div().flex_1().into_any_element(),
            button("dialog-cancel", "Cancel".into(), theme::ELEVATED)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .border_color(color(theme::BORDER_STRONG))
                .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
                .into_any_element(),
            button("dialog-confirm", "Save".into(), theme::PRIMARY)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    save(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Warning,
            format!("Save changes to {name}?").into(),
            body.into_any_element(),
            footer,
        )
        // Enter runs the default button.
        .on_ok(move |_, window, cx| {
            enter(window, cx);
            true
        })
    });
}

/// "Switch to <branch>?": git refused because local changes collide.
pub struct SwitchRefused {
    pub branch: SharedString,
    /// Colliding files, as paths.
    pub files: Vec<SharedString>,
    pub on_stash: Action,
    pub on_migrate: Action,
    /// Runs after the second, destructive confirmation.
    pub on_force: Action,
}

/// The four choices when a switch would overwrite local changes: Cancel
/// (the default), Stash & Switch, Migrate Changes, Force Switch.
pub fn switch_refused(d: SwitchRefused, window: &mut Window, cx: &mut App) {
    let SwitchRefused {
        branch,
        files,
        on_stash,
        on_migrate,
        on_force,
    } = d;
    let cancel_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, cx| {
        let mono = Fonts::mono(cx);
        let mut list = div().flex().flex_col().mt(size(theme::SPACE_6));
        for file in files.iter().take(10) {
            list = list.child(
                div()
                    .font_family(mono.clone())
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(file.clone()),
            );
        }
        if files.len() > 10 {
            list = list.child(
                div()
                    .text_color(color(theme::MUTED))
                    .child(format!("and {} more", files.len() - 10)),
            );
        }
        let body = div()
            .flex()
            .flex_col()
            .child("Your local changes would be overwritten:")
            .child(list);
        let (stash, migrate, force) = (on_stash.clone(), on_migrate.clone(), on_force.clone());
        let count = files.len();
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-stash", "Stash & Switch".into(), theme::ELEVATED)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .border_color(color(theme::BORDER_STRONG))
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    stash(window, cx);
                })
                .into_any_element(),
            button("dialog-migrate", "Migrate Changes".into(), theme::ELEVATED)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .border_color(color(theme::BORDER_STRONG))
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    migrate(window, cx);
                })
                .into_any_element(),
            button("dialog-force", "Force Switch".into(), theme::ELEVATED)
                .text_color(color(theme::DANGER))
                .border_color(color(theme::BORDER_STRONG))
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    let files = if count == 1 { "file" } else { "files" };
                    destructive(
                        Destructive {
                            title: format!("Discard local changes to {count} {files}?").into(),
                            names: Vec::new(),
                            consequence: "This can't be undone.".into(),
                            confirm: "Discard and switch".into(),
                            on_confirm: force.clone(),
                        },
                        window,
                        cx,
                    );
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH_WIDE,
            Level::Warning,
            format!("Switch to {branch}?").into(),
            body.into_any_element(),
            footer,
        )
        // Enter confirms the dialog: here that is Cancel.
        .on_ok(|_, _, _| true)
    });
}

pub fn failure(f: Failure, window: &mut Window, cx: &mut App) {
    let Failure {
        title,
        message,
        details,
        next,
    } = f;
    let open = Rc::new(Cell::new(false));
    let close_focus = cx.focus_handle();
    let next_focus = cx.focus_handle();
    let has_next = next.is_some();
    let focus_next = next_focus.clone();
    let on_ok = next.as_ref().map(|(_, action)| action.clone());
    window.open_dialog(cx, move |dialog, _, cx| {
        let is_open = open.get();
        let toggle = open.clone();
        let copied = details.clone();
        let output = div()
            .mt(size(theme::SPACE_12))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER))
            .bg(color(theme::SUNKEN))
            .overflow_hidden()
            .child(
                div()
                    .h(size(theme::CONTROL_HEIGHT))
                    .px(size(theme::SPACE_10))
                    .flex()
                    .items_center()
                    .text_size(size(theme::TEXT_SM))
                    .when(is_open, |this| {
                        this.border_b_1().border_color(color(theme::BORDER))
                    })
                    .child(
                        div()
                            .id("dialog-details")
                            .cursor_pointer()
                            .text_color(color(theme::MUTED))
                            .child(if is_open {
                                "▾ Details"
                            } else {
                                "▸ Details"
                            })
                            .on_click(move |_, window, _| {
                                toggle.set(!toggle.get());
                                window.refresh();
                            })
                            .test_support(),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("dialog-copy")
                            .cursor_pointer()
                            .text_color(color(theme::PRIMARY))
                            .child("Copy")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copied.to_string(),
                                ));
                            }),
                    ),
            )
            .when(is_open, |this| {
                this.child(
                    div()
                        .px(size(theme::SPACE_10))
                        .py(size(theme::SPACE_8))
                        .font_family(Fonts::mono(cx))
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND))
                        .child(details.clone()),
                )
            });
        let body = div().flex().flex_col().child(message.clone()).child(output);
        let mut footer = vec![cancel_button("Close", &close_focus)];
        if let Some((label, action)) = &next {
            let action = action.clone();
            footer.push(
                button("dialog-confirm", label.clone(), theme::PRIMARY)
                    .track_focus(&next_focus)
                    .on_click(move |_: &ClickEvent, window, cx| {
                        window.close_dialog(cx);
                        action(window, cx);
                    })
                    .into_any_element(),
            );
        }
        let width = if is_open {
            theme::DIALOG_WIDTH_WIDE
        } else {
            theme::DIALOG_WIDTH
        };
        let on_ok = on_ok.clone();
        frame(
            dialog,
            width,
            Level::Error,
            title.clone(),
            body.into_any_element(),
            footer,
        )
        // Enter runs the next step when there is one, else closes.
        .on_ok(move |_, window, cx| {
            if let Some(action) = &on_ok {
                action(window, cx);
            }
            true
        })
    });
    if has_next {
        focus_next.focus(window, cx);
    }
}

#[derive(Clone, Copy)]
enum Level {
    Warning,
    Destructive,
    Error,
}

fn frame(
    dialog: Dialog,
    width: f32,
    level: Level,
    title: SharedString,
    body: AnyElement,
    footer: Vec<AnyElement>,
) -> Dialog {
    let glyph = match level {
        Level::Destructive | Level::Warning => IconName::TriangleAlert,
        Level::Error => IconName::CircleX,
    };
    let (badge, tint) = match level {
        Level::Warning => (theme::BANNER_WARNING, theme::WARNING),
        Level::Destructive | Level::Error => (theme::REMOVED_BACKGROUND, theme::DANGER),
    };
    dialog
        .w(size(width))
        .p_0()
        .close_button(false)
        .bg(color(theme::PANEL))
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_DIALOG))
        .child(
            // The library's dialog element carries the id `dialog`.
            div()
                .flex()
                .flex_col()
                .text_size(size(theme::TEXT_BASE))
                .text_color(color(theme::FOREGROUND))
                .child(
                    div()
                        .flex()
                        .gap(size(theme::SPACE_14))
                        .pt(size(theme::SPACE_18))
                        .px(size(theme::SPACE_18))
                        .pb(size(theme::SPACE_16))
                        .child(
                            div()
                                .size(size(theme::DIALOG_ICON_SIZE))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(color(badge))
                                .child(icon(glyph, theme::DIALOG_ICON_GLYPH, tint)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(size(theme::SPACE_6))
                                .child(
                                    div()
                                        .mt(size(theme::SPACE_4))
                                        .text_size(size(theme::TEXT_DIALOG_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(color(theme::FOREGROUND_BRIGHT))
                                        .child(title),
                                )
                                .child(body),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_10))
                        .py(size(theme::SPACE_14))
                        .px(size(theme::SPACE_18))
                        .border_t_1()
                        .border_color(color(theme::BORDER))
                        .child(div().flex_1())
                        .children(footer),
                ),
        )
}

/// The neutral button that closes the dialog and does nothing else; it
/// takes the focus when the dialog opens.
fn cancel_button(label: &'static str, focus: &FocusHandle) -> AnyElement {
    button("dialog-cancel", label.into(), theme::ELEVATED)
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .border_color(color(theme::BORDER_STRONG))
        .track_focus(focus)
        .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
        .into_any_element()
}

fn button(id: &'static str, label: SharedString, fill: u32) -> Button {
    Button::new(id)
        .label(label)
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(fill))
        .bg(color(fill))
        .text_color(color(theme::PANEL))
        .text_size(size(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
}
