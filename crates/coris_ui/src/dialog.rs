//! Dialogs of `Dialogs.dc.html` that the git panel needs: the destructive
//! level (Discard changes), the error level (a git call that failed), and
//! the forms of the Git Graph's commit menu (Add Tag, Merge, Reset) built on
//! the same frame.
//!
//! Built on the component library's dialog, which the window's root renders.
//! Element ids follow `013-dialogs`: `dialog` for the box, `dialog-cancel`
//! and `dialog-confirm` for its buttons, `dialog-details` for the toggle of
//! the error output. Enter runs the default button and Escape cancels; the
//! default of the destructive level is Cancel.

use std::cell::Cell;
use std::rc::Rc;

use coris_git::{RemoteEdit, ResetMode, is_valid_branch_name, is_valid_tag_name};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{AppContext as _, base::Disableable as _};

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
/// Add Tag's callback: the name and the message (`None` when blank).
pub type TagAction = Rc<dyn Fn(String, Option<String>, &mut Window, &mut App)>;
/// Reset's callback: the chosen mode.
pub type ResetAction = Rc<dyn Fn(ResetMode, &mut Window, &mut App)>;
/// Rename Branch's callback: the new name.
pub type NameAction = Rc<dyn Fn(String, &mut Window, &mut App)>;
/// Add remote and Edit remote's callback.
pub type RemoteAction = Rc<dyn Fn(RemoteEdit, &mut Window, &mut App)>;
/// A step that may refuse: `false` when it did nothing.
type Attempt = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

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
    pub title: SharedString,
    pub body: SharedString,
    /// The default button's label.
    pub save: SharedString,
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

/// Help › About Coris (`035` FR-013): the name, the version and the
/// licence, with OK.
pub fn about(window: &mut Window, cx: &mut App) {
    let ok_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, _| {
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .child(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .child("Licensed under Apache-2.0.");
        let footer = vec![
            button("dialog-confirm", "OK".into(), theme::PRIMARY)
                .track_focus(&ok_focus)
                .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Info,
            "Coris".into(),
            body.into_any_element(),
            footer,
        )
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

fn agents_line(count: usize) -> String {
    if count == 1 {
        "1 agent session is running and will be stopped.".to_string()
    } else {
        format!("{count} agent sessions are running and will be stopped.")
    }
}

fn terminals_line(count: usize) -> String {
    if count == 1 {
        "1 terminal has a running program.".to_string()
    } else {
        format!("{count} terminals have a running program.")
    }
}

/// The running agent sessions and the terminals with a program, whichever
/// there are; empty when nothing runs.
fn running_lines(agents: usize, terminals: usize) -> String {
    [
        (agents > 0).then(|| agents_line(agents)),
        (terminals > 0).then(|| terminals_line(terminals)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

/// "Close window?" with the running agent sessions and the terminals with a
/// program of that window (`036` US4.1).
pub fn close_window(
    agents: usize,
    terminals: usize,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    destructive(
        Destructive {
            title: "Close window?".into(),
            names: Vec::new(),
            consequence: running_lines(agents, terminals).into(),
            confirm: "Close".into(),
            on_confirm,
        },
        window,
        cx,
    );
}

/// What Quit does once confirmed; the flag is the "Don't ask again" box.
pub type ConfirmQuit = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// "Quit Coris?" (`036` FR-007). With something still running it names
/// what, and it is always asked; with nothing running it offers "Don't ask
/// again" (`startup.confirm_quit`). `restart` names the version of
/// "Restart to update" (`045` FR-007): "Restart" in place of "Quit", the
/// version above what runs, and never "Don't ask again".
pub fn quit(
    agents: usize,
    terminals: usize,
    restart: Option<SharedString>,
    on_confirm: ConfirmQuit,
    window: &mut Window,
    cx: &mut App,
) {
    let running = running_lines(agents, terminals);
    let idle = running.is_empty();
    let offer_dont_ask = idle && restart.is_none();
    let consequence: SharedString = match (&restart, idle) {
        (Some(version), true) => format!("Coris will restart to install {version}.").into(),
        (Some(version), false) => {
            format!("Coris will restart to install {version}. {running}").into()
        }
        (None, true) => "Every window of Coris will close.".into(),
        (None, false) => running.into(),
    };
    let (title, verb): (SharedString, SharedString) = if restart.is_some() {
        ("Restart Coris?".into(), "Restart".into())
    } else {
        ("Quit Coris?".into(), "Quit".into())
    };
    let dont_ask = Rc::new(Cell::new(false));
    let cancel_focus = cx.focus_handle();
    let box_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, _| {
        let checked = dont_ask.get();
        let (click, flag) = (dont_ask.clone(), dont_ask.clone());
        let on_confirm = on_confirm.clone();
        let check_box = div()
            .id("dialog-dont-ask")
            .track_focus(&box_focus)
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .cursor_pointer()
            .child(
                div()
                    .size(size(theme::GRAPH_CHECKBOX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_CHECKBOX))
                    .border_1()
                    .border_color(color(if checked {
                        theme::fill(theme::PRIMARY)
                    } else {
                        theme::BORDER_STRONG
                    }))
                    .when(checked, |this| {
                        this.bg(color(theme::fill(theme::PRIMARY))).child(icon(
                            IconName::Check,
                            theme::SPACE_10,
                            theme::ON_FILL,
                        ))
                    }),
            )
            .child("Don't ask again")
            // Focusable, so Space ticks it as a click does.
            .on_click(move |_, window, _| {
                click.set(!click.get());
                window.refresh();
            })
            .test_support();
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_10))
            .child(consequence.clone())
            .when(offer_dont_ask, |this| this.child(check_box));
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", verb.clone(), theme::DANGER)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    on_confirm(offer_dont_ask && flag.get(), window, cx);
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

/// "Open <workspace>? N agent sessions are running and will be stopped."
/// (`027` US5.6): opening another workspace stops them as quitting does.
pub fn open_with_agents(
    workspace: &str,
    count: usize,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    destructive(
        Destructive {
            title: format!("Open {workspace}?").into(),
            names: Vec::new(),
            consequence: agents_line(count).into(),
            confirm: "Open".into(),
            on_confirm,
        },
        window,
        cx,
    );
}

/// An agent's permission request for a session no pane shows (`013`,
/// `027` US3.6): Open session, Deny, Allow once.
pub struct AgentPermission {
    pub title: SharedString,
    /// The command or the file, in the code font.
    pub detail: Option<SharedString>,
    pub on_open: Action,
    pub on_deny: Option<Action>,
    pub on_allow: Option<Action>,
}

pub fn agent_permission(d: AgentPermission, window: &mut Window, cx: &mut App) {
    let AgentPermission {
        title,
        detail,
        on_open,
        on_deny,
        on_allow,
    } = d;
    let open_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, cx| {
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .children(detail.clone().map(|text| {
                div()
                    .py(size(theme::SPACE_6))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::SUNKEN))
                    .font_family(Fonts::mono(cx))
                    .child(text)
            }));
        let (open, deny, allow) = (on_open.clone(), on_deny.clone(), on_allow.clone());
        let mut footer = vec![
            button(
                "dialog-open-session",
                "Open session".into(),
                theme::ELEVATED,
            )
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
            .track_focus(&open_focus)
            .on_click(move |_: &ClickEvent, window, cx| {
                window.close_dialog(cx);
                open(window, cx);
            })
            .into_any_element(),
        ];
        if let Some(deny) = deny {
            footer.push(
                button("dialog-deny", "Deny".into(), theme::ELEVATED)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .border_color(color(theme::BORDER_STRONG))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        window.close_dialog(cx);
                        deny(window, cx);
                    })
                    .into_any_element(),
            );
        }
        if let Some(allow) = allow {
            footer.push(
                button("dialog-allow", "Allow once".into(), theme::AGENT)
                    .on_click(move |_: &ClickEvent, window, cx| {
                        window.close_dialog(cx);
                        allow(window, cx);
                    })
                    .into_any_element(),
            );
        }
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Warning,
            title.clone(),
            body.into_any_element(),
            footer,
        )
        .on_ok(|_, _, _| true)
    });
}

/// The warning before git first writes in a folder that is not trusted:
/// "Trust and continue" runs `on_confirm`; Cancel is the default.
pub fn trust_git(folder: SharedString, on_confirm: Action, window: &mut Window, cx: &mut App) {
    trust(
        format!("Trust {folder} and run git?").into(),
        "Git runs this repository\u{2019}s hooks and the programs its config names, \
         such as core.fsmonitor and filters. Only do this for folders you trust.",
        on_confirm,
        window,
        cx,
    );
}

/// The warning before a task of a folder that is not trusted first runs
/// (`033` FR-007).
pub fn trust_task(folder: SharedString, on_confirm: Action, window: &mut Window, cx: &mut App) {
    trust(
        format!("Trust {folder} and run its tasks?").into(),
        "A task runs this folder\u{2019}s scripts and the programs they name. \
         Only do this for folders you trust.",
        on_confirm,
        window,
        cx,
    );
}

/// Refresh in folders that are not trusted, when a source is listed by its
/// build tool (`033` User Story 4, scenario 7).
pub fn trust_task_listing(
    folders: SharedString,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    trust(
        format!("Trust {folders} and list its tasks?").into(),
        "Listing these tasks runs the project\u{2019}s build scripts. \
         Only do this for folders you trust.",
        on_confirm,
        window,
        cx,
    );
}

/// Before a task that "asks first" runs (`033` FR-003): the command and
/// where it runs; Cancel is the default.
pub fn run_task(
    command: String,
    dir: String,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    destructive(
        Destructive {
            title: "Run this task?".into(),
            names: vec![command.into()],
            consequence: format!(" will run in {dir}.").into(),
            confirm: "Run".into(),
            on_confirm,
        },
        window,
        cx,
    );
}

/// The warning before code of a folder that is not trusted first runs:
/// "Trust and continue" runs `on_confirm`; Cancel is the default.
fn trust(
    title: SharedString,
    body: &'static str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    let cancel_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, _| {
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
            title.clone(),
            div().child(body).into_any_element(),
            footer,
        )
        // Enter confirms the dialog: here that is Cancel.
        .on_ok(|_, _, _| true)
    });
}

pub fn save_changes(d: SaveChanges, window: &mut Window, cx: &mut App) {
    let SaveChanges {
        title,
        body,
        save,
        on_save,
        on_discard,
    } = d;
    window.open_dialog(cx, move |dialog, _, _| {
        let body = div().child(body.clone());
        let save_label = save.clone();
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
            button("dialog-confirm", save_label, theme::PRIMARY)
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
            title.clone(),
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

/// Add Tag: a name and an optional message for the commit `short_id`.
pub struct AddTag {
    pub short_id: SharedString,
    /// Runs with the name and the message (`None` when blank).
    pub on_add: TagAction,
}

/// The name's problem as the field shows it, once there is a name.
fn tag_error(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    is_valid_tag_name(name).err().map(|e| e.to_string())
}

/// "Add tag at <short id>": a name (focused) and an optional message. Add
/// Tag is the default and stays disabled while the name is not valid.
pub fn add_tag(d: AddTag, window: &mut Window, cx: &mut App) {
    let AddTag { short_id, on_add } = d;
    let name = cx.new(|cx| InputState::new(window, cx).placeholder("Tag name"));
    let message = cx.new(|cx| {
        TextareaState::new(window, cx)
            .placeholder("Message (optional): an annotated tag when filled")
            .rows(3)
    });
    // Runs at most once: Enter in the field and the dialog's own Enter may
    // both arrive.
    let done = Rc::new(Cell::new(false));
    let submit: Attempt = {
        let (name, message, done) = (name.clone(), message.clone(), done.clone());
        Rc::new(move |window, cx| {
            let text = name.read(cx).value().trim().to_owned();
            if done.get() || is_valid_tag_name(&text).is_err() {
                return false;
            }
            done.set(true);
            let note = message.read(cx).value().trim().to_owned();
            window.close_dialog(cx);
            on_add(text, (!note.is_empty()).then_some(note), window, cx);
            true
        })
    };
    let on_enter = submit.clone();
    let typing = window.subscribe(
        &name,
        cx,
        move |_, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                on_enter(window, cx);
            }
            InputEvent::Change => window.refresh(),
            _ => {}
        },
    );
    let typing = Rc::new(typing);
    let cancel_focus = cx.focus_handle();
    let (field, note) = (name.clone(), message.clone());
    window.open_dialog(cx, move |dialog, _, cx| {
        let _keep = typing.clone();
        let text = field.read(cx).value().trim().to_owned();
        let error = tag_error(&text);
        let valid = is_valid_tag_name(&text).is_ok();
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(Input::new(&field).id("dialog-tag-name"))
            .child(
                div()
                    .id("dialog-tag-error")
                    .aria_label(error.clone().unwrap_or_default())
                    .min_h(size(theme::TEXT_SM))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .children(error)
                    .test_support(),
            )
            .child(
                div()
                    .id("dialog-tag-message")
                    .child(Textarea::new(&note))
                    .test_support(),
            );
        let add = submit.clone();
        let enter = submit.clone();
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", "Add Tag".into(), theme::PRIMARY)
                .disabled(!valid)
                .on_click(move |_: &ClickEvent, window, cx| {
                    add(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Info,
            format!("Add tag at {short_id}").into(),
            body.into_any_element(),
            footer,
        )
        // Enter adds the tag when the name is valid. `submit` closes this
        // dialog itself, before the write may open the trust dialog, so the
        // answer here is always "keep": closing again would close that one.
        .on_ok(move |_, window, cx| {
            enter(window, cx);
            false
        })
    });
    name.update(cx, |name, cx| name.focus(window, cx));
}

/// Rename Branch (`038`): the branch's new name.
pub struct RenameBranch {
    pub old: SharedString,
    pub on_rename: NameAction,
}

/// "Rename branch <old>": the name, filled in and selected. Rename is the
/// default and stays disabled while the name is not valid or unchanged.
pub fn rename_branch(d: RenameBranch, window: &mut Window, cx: &mut App) {
    let RenameBranch { old, on_rename } = d;
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Branch name")
            .default_value(old.clone())
    });
    let usable = {
        let old = old.clone();
        move |text: &str| text != old.as_ref() && is_valid_branch_name(text).is_ok()
    };
    // Runs at most once: Enter in the field and the dialog's own Enter may
    // both arrive.
    let done = Rc::new(Cell::new(false));
    let submit: Attempt = {
        let (name, done, usable) = (name.clone(), done.clone(), usable.clone());
        Rc::new(move |window, cx| {
            let text = name.read(cx).value().trim().to_owned();
            if done.get() || !usable(&text) {
                return false;
            }
            done.set(true);
            window.close_dialog(cx);
            on_rename(text, window, cx);
            true
        })
    };
    let on_enter = submit.clone();
    let typing = window.subscribe(
        &name,
        cx,
        move |_, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                on_enter(window, cx);
            }
            InputEvent::Change => window.refresh(),
            _ => {}
        },
    );
    let typing = Rc::new(typing);
    let cancel_focus = cx.focus_handle();
    let field = name.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let _keep = typing.clone();
        let text = field.read(cx).value().trim().to_owned();
        let error = is_valid_branch_name(&text).err().map(|e| e.to_string());
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(Input::new(&field).id("dialog-branch-name"))
            .child(
                div()
                    .id("dialog-branch-error")
                    .aria_label(error.clone().unwrap_or_default())
                    .min_h(size(theme::TEXT_SM))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .children(error)
                    .test_support(),
            );
        let (click, enter) = (submit.clone(), submit.clone());
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", "Rename".into(), theme::PRIMARY)
                .disabled(!usable(&text))
                .on_click(move |_: &ClickEvent, window, cx| {
                    click(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Info,
            format!("Rename branch {old}").into(),
            body.into_any_element(),
            footer,
        )
        // As Add Tag: `submit` closes this dialog itself.
        .on_ok(move |_, window, cx| {
            enter(window, cx);
            false
        })
    });
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}

/// Add remote (`current` is `None`) or Edit remote (`026` R8).
pub struct RemoteForm {
    pub current: Option<RemoteEdit>,
    pub on_save: RemoteAction,
}

/// Name, Fetch URL and Push URL; the primary button stays disabled while the
/// name or the fetch URL is blank. A blank push URL means "same as fetch".
pub fn remote_form(d: RemoteForm, window: &mut Window, cx: &mut App) {
    let RemoteForm { current, on_save } = d;
    let field =
        |placeholder: &'static str, value: Option<&str>, window: &mut Window, cx: &mut App| {
            let value = value.unwrap_or_default().to_owned();
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
    let name = field(
        "Name",
        current.as_ref().map(|c| c.name.as_str()),
        window,
        cx,
    );
    let fetch = field(
        "Fetch URL",
        current.as_ref().map(|c| c.fetch_url.as_str()),
        window,
        cx,
    );
    let push = field(
        "Same as fetch URL",
        current.as_ref().and_then(|c| c.push_url.as_deref()),
        window,
        cx,
    );
    let done = Rc::new(Cell::new(false));
    let read = {
        let (name, fetch, push) = (name.clone(), fetch.clone(), push.clone());
        move |cx: &App| {
            let text = |f: &gpui_kit::Entity<InputState>| f.read(cx).value().trim().to_owned();
            let push = text(&push);
            RemoteEdit {
                name: text(&name),
                fetch_url: text(&fetch),
                push_url: (!push.is_empty()).then_some(push),
            }
        }
    };
    // Runs at most once: Enter in a field and the dialog's own Enter may
    // both arrive.
    let submit: Attempt = {
        let read = read.clone();
        Rc::new(move |window, cx| {
            let edit = read(cx);
            if done.get() || edit.name.is_empty() || edit.fetch_url.is_empty() {
                return false;
            }
            done.set(true);
            window.close_dialog(cx);
            on_save(edit, window, cx);
            true
        })
    };
    let subscriptions: Vec<_> = [&name, &fetch, &push]
        .into_iter()
        .map(|state| {
            let on_enter = submit.clone();
            window.subscribe(
                state,
                cx,
                move |_, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        on_enter(window, cx);
                    }
                    InputEvent::Change => window.refresh(),
                    _ => {}
                },
            )
        })
        .collect();
    let subscriptions = Rc::new(subscriptions);
    let cancel_focus = cx.focus_handle();
    let (title, confirm): (SharedString, SharedString) = match &current {
        Some(c) => (format!("Edit remote {}", c.name).into(), "Save".into()),
        None => ("Add remote".into(), "Add remote".into()),
    };
    let fields = (name.clone(), fetch, push);
    window.open_dialog(cx, move |dialog, _, cx| {
        let _keep = subscriptions.clone();
        let edit = read(cx);
        let valid = !edit.name.is_empty() && !edit.fetch_url.is_empty();
        let labelled =
            |label: &'static str, id: &'static str, state: &gpui_kit::Entity<InputState>| {
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_4))
                    .child(
                        div()
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(label),
                    )
                    .child(Input::new(state).id(id))
            };
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .child(labelled("Name", "dialog-remote-name", &fields.0))
            .child(labelled("Fetch URL", "dialog-remote-fetch", &fields.1))
            .child(labelled("Push URL", "dialog-remote-push", &fields.2));
        let (click, enter) = (submit.clone(), submit.clone());
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", confirm.clone(), theme::PRIMARY)
                .disabled(!valid)
                .on_click(move |_: &ClickEvent, window, cx| {
                    click(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Info,
            title.clone(),
            body.into_any_element(),
            footer,
        )
        // `submit` closes this dialog before the write, which may open the
        // trust dialog; closing again here would close that one.
        .on_ok(move |_, window, cx| {
            enter(window, cx);
            false
        })
    });
    name.update(cx, |name, cx| name.focus(window, cx));
}

/// Merge: "Merge <short id> into <branch>?" with the commit's summary.
pub struct Merge {
    pub short_id: SharedString,
    /// The branch name, or "HEAD" when detached.
    pub branch: SharedString,
    pub summary: SharedString,
    pub on_merge: Action,
}

/// Merge is the default.
pub fn merge(d: Merge, window: &mut Window, cx: &mut App) {
    let Merge {
        short_id,
        branch,
        summary,
        on_merge,
    } = d;
    let cancel_focus = cx.focus_handle();
    let merge_focus = cx.focus_handle();
    let focus = merge_focus.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(
                div()
                    .font_family(Fonts::mono(cx))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(summary.clone()),
            )
            .child("A merge commit is created even when a fast-forward is possible.");
        let (click, enter) = (on_merge.clone(), on_merge.clone());
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", "Merge".into(), theme::PRIMARY)
                .track_focus(&merge_focus)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    click(window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Info,
            format!("Merge {short_id} into {branch}?").into(),
            body.into_any_element(),
            footer,
        )
        // Enter merges. This dialog closes first, since the merge may open
        // the trust dialog, which closing on return would close instead.
        .on_ok(move |_, window, cx| {
            window.close_dialog(cx);
            enter(window, cx);
            false
        })
    });
    focus.focus(window, cx);
}

/// Reset: the mode to reset the current branch to the commit with.
pub struct Reset {
    pub short_id: SharedString,
    /// The branch name, or "HEAD" when detached.
    pub branch: SharedString,
    pub on_reset: ResetAction,
}

/// Soft, Mixed (selected first) and Hard (in `danger`); Reset turns `danger`
/// while Hard is chosen. Cancel is the default.
pub fn reset(d: Reset, window: &mut Window, cx: &mut App) {
    let Reset {
        short_id,
        branch,
        on_reset,
    } = d;
    let mode = Rc::new(Cell::new(ResetMode::Mixed));
    let cancel_focus = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _, _| {
        let chosen = mode.get();
        let option =
            |id: &'static str, value: ResetMode, name: &'static str, note: &'static str| {
                let picked = chosen == value;
                let mode = mode.clone();
                let tint = if value == ResetMode::Hard {
                    theme::DANGER
                } else {
                    theme::FOREGROUND_BRIGHT
                };
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .py(size(theme::SPACE_4))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(size(theme::GRAPH_CHECKBOX))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(color(if picked {
                                theme::PRIMARY
                            } else {
                                theme::BORDER_STRONG
                            }))
                            .when(picked, |this| {
                                this.child(
                                    div()
                                        .size(size(theme::SPACE_6))
                                        .rounded_full()
                                        .bg(color(theme::PRIMARY)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(tint))
                            .child(name),
                    )
                    .child(div().text_color(color(theme::MUTED)).child(note))
                    .on_click(move |_: &ClickEvent, window, _| {
                        mode.set(value);
                        window.refresh();
                    })
                    .test_support()
            };
        let body = div()
            .flex()
            .flex_col()
            .child(option(
                "dialog-reset-soft",
                ResetMode::Soft,
                "Soft",
                "keep all changes, staged",
            ))
            .child(option(
                "dialog-reset-mixed",
                ResetMode::Mixed,
                "Mixed",
                "keep changes, unstaged",
            ))
            .child(option(
                "dialog-reset-hard",
                ResetMode::Hard,
                "Hard",
                "discard all changes to tracked files",
            ));
        let (on_reset, mode) = (on_reset.clone(), mode.clone());
        let fill = if chosen == ResetMode::Hard {
            theme::DANGER
        } else {
            theme::PRIMARY
        };
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            button("dialog-confirm", "Reset".into(), fill)
                .on_click(move |_: &ClickEvent, window, cx| {
                    window.close_dialog(cx);
                    on_reset(mode.get(), window, cx);
                })
                .into_any_element(),
        ];
        frame(
            dialog,
            theme::DIALOG_WIDTH,
            Level::Warning,
            format!("Reset {branch} to {short_id}?").into(),
            body.into_any_element(),
            footer,
        )
        // Enter confirms the dialog: here that is Cancel.
        .on_ok(|_, _, _| true)
    });
}

#[derive(Clone, Copy)]
enum Level {
    Info,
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
        Level::Info => IconName::Info,
        Level::Destructive | Level::Warning => IconName::TriangleAlert,
        Level::Error => IconName::CircleX,
    };
    let (badge, tint) = match level {
        Level::Info => (theme::BADGE_INFO, theme::PRIMARY),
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
        .border_color(color(theme::fill(fill)))
        .bg(color(theme::fill(fill)))
        .text_color(color(theme::ON_FILL))
        .text_size(size(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
}
