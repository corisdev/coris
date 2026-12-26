//! The dialogs of `Dialogs.dc.html` (`013-dialogs`): one frame in six
//! levels (info, confirm, warning, destructive, error, agent permission),
//! their variants, and the forms other specs built on the same frame (Add
//! Tag, Rename Branch, remotes, Merge, Reset).
//!
//! Built on the component library's dialog, which the window's root renders:
//! it is modal, keeps the focus inside and gives it back on close. Element
//! ids: `dialog` for the box, `dialog-cancel` and `dialog-confirm` for its
//! buttons, `dialog-details` for the toggle of the error output. The default
//! button has the focus when the dialog opens and Enter runs it; Escape
//! cancels. The default of the warning and destructive levels is Cancel.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use coris_agent::EndingTasks;
use coris_git::{RemoteEdit, ResetMode, is_valid_branch_name, is_valid_tag_name};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{AppContext as _, ElementId, base::Disableable as _};

use gpui_kit::component::FocusableExt as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledText, TestSupportExt as _, TextRun, Window, div, font,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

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
/// What a confirm dialog does once confirmed; the flag is its "Don't ask
/// again" box.
pub type Confirmed = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// How long the agent permission dialog ignores Enter after it opens: it
/// opens by itself, and a key typed for something else must not approve a
/// request (`013` FR-011a).
pub(crate) const PERMISSION_ENTER_DELAY: Duration = Duration::from_millis(500);

/// "Discard changes in 1 file?": the safe choice is the default.
pub struct Destructive {
    pub title: SharedString,
    /// Names shown in the code font before `consequence`.
    pub names: Vec<SharedString>,
    pub consequence: SharedString,
    /// The button that destroys, named after what it destroys.
    pub confirm: SharedString,
    pub on_confirm: Action,
    /// The typed confirmation: the name to type, exactly, before `confirm`
    /// works. For loss beyond the working tree.
    pub typed: Option<SharedString>,
}

/// Something happened and nothing is at risk: one primary action, and
/// "Later" when the action can wait.
pub struct Info {
    pub title: SharedString,
    pub lines: Vec<SharedString>,
    pub primary: (SharedString, Action),
    pub later: Option<SharedString>,
}

/// A choice with a side effect: the primary action is the default.
pub struct Confirm {
    pub title: SharedString,
    pub body: SharedString,
    pub confirm: SharedString,
    /// Offer "Don't ask again"; its state is `on_confirm`'s flag.
    pub dont_ask: bool,
    pub on_confirm: Confirmed,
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
    destructive_with(d, None, window, cx);
}

/// The most of a task's name in a question: a command can be a whole
/// script.
const TASK_NAME_CHARS: usize = 60;

/// "5 background tasks will stop: a, b, c and 2 more." (`073`), on a line
/// of its own.
fn tasks_line(tasks: &EndingTasks, cx: &App) -> AnyElement {
    let count = tasks.names.len() + tasks.more;
    let before = if count == 1 {
        "1 background task will stop: ".to_owned()
    } else {
        format!("{count} background tasks will stop: ")
    };
    let names: Vec<String> = tasks
        .names
        .iter()
        .map(|name| match name.char_indices().nth(TASK_NAME_CHARS) {
            Some((end, _)) => format!("{}\u{2026}", &name[..end]),
            None => name.clone(),
        })
        .collect();
    let names = SharedString::from(names.join(", "));
    let after = match tasks.more {
        0 => ".".to_owned(),
        more => format!(" and {more} more."),
    };
    div()
        .id("dialog-tasks")
        .aria_label(format!("{before}{names}{after}"))
        .child(named_text(&before, &[names], &after, cx))
        .test_support()
        .into_any_element()
}

/// [`destructive`] for what also stops background tasks: it names them.
pub fn destructive_with(
    d: Destructive,
    tasks: Option<EndingTasks>,
    window: &mut Window,
    cx: &mut App,
) {
    let Destructive {
        title,
        names,
        consequence,
        confirm,
        on_confirm,
        typed,
    } = d;
    let [cancel_focus, confirm_focus] = handles(cx);
    let field = typed
        .as_ref()
        .map(|_| cx.new(|cx| InputState::new(window, cx)));
    // The button follows the field as it is typed in.
    let typing = field.as_ref().map(|field| {
        Rc::new(
            window.subscribe(field, cx, |_, event: &InputEvent, window, _| {
                if matches!(event, InputEvent::Change) {
                    window.refresh();
                }
            }),
        )
    });
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let _keep = typing.clone();
            let matches = match (&typed, &field) {
                (Some(name), Some(field)) => field.read(cx).value().as_ref() == name.as_ref(),
                _ => true,
            };
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_8))
                .when(!names.is_empty() || !consequence.is_empty(), |body| {
                    let text = format!("{} {consequence}", names.join(" "));
                    body.child(
                        div()
                            .id("dialog-text")
                            .aria_label(text.trim().replace("  ", " "))
                            .child(named_text("", &names, &consequence, cx))
                            .test_support(),
                    )
                })
                .children(tasks.as_ref().map(|tasks| tasks_line(tasks, cx)))
                .when_some(field.clone(), |this, field| {
                    this.child(
                        div()
                            .mt(size(theme::SPACE_12))
                            .mb(size(theme::SPACE_6))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("Type the branch name to confirm"),
                    )
                    .child(
                        div()
                            .id("dialog-typed")
                            .h(size(theme::DIALOG_INPUT_HEIGHT))
                            .font_family(Fonts::mono(cx))
                            .child(Input::new(&field))
                            .test_support(),
                    )
                });
            let on_confirm = on_confirm.clone();
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", confirm.clone(), theme::DANGER)
                        .disabled(!matches)
                        .when(!matches, |this| {
                            this.opacity(theme::DIALOG_DISABLED_OPACITY)
                                .cursor_default()
                        })
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            on_confirm(window, cx);
                        }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Destructive,
                    title: title.clone(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter runs the default: here that is Cancel. Closed here, not by
            // answering `true`: the library then loses the focus to return.
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
    );
}

/// "Log out of Claude Code?" (`085` US3.5): it reaches past Coris, and
/// `working` sessions may stop.
pub fn log_out(agent: &str, working: usize, on_confirm: Action, window: &mut Window, cx: &mut App) {
    let sessions = match working {
        0 => String::new(),
        1 => "1 session is working and may stop with an error. ".into(),
        n => format!("{n} sessions are working and may stop with an error. "),
    };
    destructive(
        Destructive {
            title: format!("Log out of {agent}?").into(),
            names: Vec::new(),
            consequence: format!(
                "This logs out the account of {agent} on this computer, also in your terminal \
                 and other apps. {sessions}Your sessions stay."
            )
            .into(),
            confirm: "Log Out".into(),
            on_confirm,
            typed: None,
        },
        window,
        cx,
    );
}

/// Something happened; nothing is at risk.
pub fn info(d: Info, window: &mut Window, cx: &mut App) {
    let Info {
        title,
        lines,
        primary: (label, action),
        later,
    } = d;
    let [later_focus, primary_focus] = handles(cx);
    open(
        &primary_focus.clone(),
        window,
        cx,
        move |dialog, window, _| {
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .children(lines.clone());
            let (click, enter) = (action.clone(), action.clone());
            let mut footer = Vec::new();
            if let Some(later) = &later {
                footer.push((
                    later_focus.clone(),
                    button("dialog-cancel", later.clone(), theme::ELEVATED)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(|_: &ClickEvent, window, cx| close(window, cx)),
                ));
            }
            footer.push((
                primary_focus.clone(),
                button("dialog-confirm", label.clone(), theme::PRIMARY).on_click(
                    move |_: &ClickEvent, window, cx| {
                        close(window, cx);
                        click(window, cx);
                    },
                ),
            ));
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Info,
                    title: title.clone(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter runs the primary action. This dialog closes first: the
            // action may open another, which closing on return would close.
            .on_ok(move |_, window, cx| {
                close(window, cx);
                enter(window, cx);
                false
            })
        },
    );
}

/// Files with what happened to each, one per line (`072` R11). The list
/// scrolls.
pub fn listed_files(
    title: SharedString,
    lines: Vec<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let [_, ok_focus] = handles(cx);
    open(&ok_focus.clone(), window, cx, move |dialog, window, _| {
        let body = div()
            .id("dialog-files")
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .max_h(size(theme::DIALOG_LIST_HEIGHT))
            .overflow_y_scroll()
            .children(lines.clone())
            .test_support();
        let ok = button("dialog-confirm", "OK".into(), theme::PRIMARY)
            .on_click(|_: &ClickEvent, window, cx| close(window, cx));
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Info,
                title: title.clone(),
                body: body.into_any_element(),
                footer_left: None,
                footer: vec![(ok_focus.clone(), ok)],
            },
            window,
        )
    });
}

/// "Install the 'coris' command?" (`058`, macOS): `path` is the link's.
pub fn install_command(path: String, on_confirm: Confirmed, window: &mut Window, cx: &mut App) {
    let path = [path.into()];
    confirm_with(
        "Install the 'coris' command?".into(),
        move |cx| {
            named_text(
                "Coris will create ",
                &path,
                ", a link to this copy of Coris. macOS asks for your password next.",
                cx,
            )
            .into_any_element()
        },
        "Continue".into(),
        false,
        on_confirm,
        window,
        cx,
    );
}

/// "'coris' already points to another copy" (`058` US4.1).
pub fn replace_command(
    link: String,
    target: String,
    this: String,
    on_confirm: Confirmed,
    window: &mut Window,
    cx: &mut App,
) {
    let (link, target, this) = ([link.into()], [target.into()], [this.into()]);
    confirm_with(
        "'coris' already points to another copy".into(),
        move |cx| {
            div()
                .flex()
                .flex_col()
                .child(named_text("", &link, " \u{2192}", cx))
                .child(named_text("", &target, "", cx))
                .child(named_text("This copy: ", &this, "", cx))
                .into_any_element()
        },
        "Replace".into(),
        false,
        on_confirm,
        window,
        cx,
    );
}

/// A choice with a side effect the user may not expect.
pub fn confirm(d: Confirm, window: &mut Window, cx: &mut App) {
    let body = d.body;
    confirm_with(
        d.title,
        move |_| div().child(body.clone()).into_any_element(),
        d.confirm,
        d.dont_ask,
        d.on_confirm,
        window,
        cx,
    );
}

fn confirm_with(
    title: SharedString,
    body: impl Fn(&App) -> AnyElement + 'static,
    confirm: SharedString,
    dont_ask: bool,
    on_confirm: Confirmed,
    window: &mut Window,
    cx: &mut App,
) {
    let flag = Rc::new(Cell::new(false));
    let [cancel_focus, confirm_focus] = handles(cx);
    let box_focus = cx.focus_handle().tab_stop(true);
    open(
        &confirm_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let (click, enter) = (on_confirm.clone(), on_confirm.clone());
            let (clicked, entered) = (flag.clone(), flag.clone());
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", confirm.clone(), theme::PRIMARY).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(clicked.get(), window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Confirm,
                    title: title.clone(),
                    body: body(cx),
                    footer_left: dont_ask.then(|| check_box(&flag, &box_focus)),
                    footer,
                },
                window,
            )
            // As `info`: close first, then act.
            .on_ok(move |_, window, cx| {
                close(window, cx);
                enter(entered.get(), window, cx);
                false
            })
        },
    );
}

/// Help › About Coris (`035` FR-013): the name, the version and the
/// licence, with OK.
pub fn about(window: &mut Window, cx: &mut App) {
    info(
        Info {
            title: "Coris".into(),
            lines: vec![
                format!("Version {}", env!("CARGO_PKG_VERSION")).into(),
                "Licensed under Apache-2.0.".into(),
            ],
            primary: ("OK".into(), Rc::new(|_, _| {})),
            later: None,
        },
        window,
        cx,
    );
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
            typed: None,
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

/// What stops when a window or all of Coris goes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Running {
    /// The agent sessions open with their agent.
    pub agents: usize,
    /// Those with a turn.
    pub working: usize,
    /// Background tasks (`073`).
    pub tasks: usize,
    /// Terminals with a program.
    pub terminals: usize,
}

impl Running {
    pub fn is_empty(&self) -> bool {
        self.agents + self.tasks + self.terminals == 0
    }

    pub fn add(&mut self, other: Running) {
        self.agents += other.agents;
        self.working += other.working;
        self.tasks += other.tasks;
        self.terminals += other.terminals;
    }
}

/// "2 sessions are working and 3 background tasks run. All of them will
/// stop." (`073`)
fn tasks_and_sessions_line(working: usize, tasks: usize) -> String {
    let run = match tasks {
        1 => "1 background task runs".to_owned(),
        _ => format!("{tasks} background tasks run"),
    };
    match (working, tasks) {
        (0, 1) => format!("{run} and will stop."),
        (0, _) => format!("{run}. All of them will stop."),
        (1, 1) => format!("1 session is working and {run}. Both will stop."),
        (1, _) => format!("1 session is working and {run}. All of them will stop."),
        _ => format!("{working} sessions are working and {run}. All of them will stop."),
    }
}

/// What runs, whichever there is; empty when nothing runs. With background
/// tasks the sessions named are those at work: the others lose nothing.
fn running_lines(running: Running) -> String {
    let Running {
        agents,
        working,
        tasks,
        terminals,
    } = running;
    [
        (tasks > 0).then(|| tasks_and_sessions_line(working, tasks)),
        (tasks == 0 && agents > 0).then(|| agents_line(agents)),
        (terminals > 0).then(|| terminals_line(terminals)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

/// "Close window?" with what runs in that window (`036` US4.1).
pub fn close_window(running: Running, on_confirm: Action, window: &mut Window, cx: &mut App) {
    destructive(
        Destructive {
            title: "Close window?".into(),
            names: Vec::new(),
            consequence: running_lines(running).into(),
            confirm: "Close".into(),
            on_confirm,
            typed: None,
        },
        window,
        cx,
    );
}

/// "Quit Coris?" (`036` FR-007). With something still running it names
/// what, in the destructive level, and it is always asked. With nothing
/// running nothing is lost: the confirm level, with "Don't ask again"
/// (`startup.confirm_quit`). `restart` names the version of "Restart to
/// update" (`045` FR-007): "Restart" in place of "Quit", the version above
/// what runs, and never "Don't ask again".
pub fn quit(
    running: Running,
    restart: Option<SharedString>,
    on_confirm: Confirmed,
    window: &mut Window,
    cx: &mut App,
) {
    let running = running_lines(running);
    let (title, verb): (SharedString, SharedString) = if restart.is_some() {
        ("Restart Coris?".into(), "Restart".into())
    } else {
        ("Quit Coris?".into(), "Quit".into())
    };
    if running.is_empty() {
        let body: SharedString = match &restart {
            Some(version) => format!("Coris will restart to install {version}.").into(),
            None => "Every window of Coris will close.".into(),
        };
        confirm(
            Confirm {
                title,
                body,
                confirm: verb,
                dont_ask: restart.is_none(),
                on_confirm,
            },
            window,
            cx,
        );
        return;
    }
    let consequence: SharedString = match &restart {
        Some(version) => format!("Coris will restart to install {version}. {running}").into(),
        None => running.into(),
    };
    destructive(
        Destructive {
            title,
            names: Vec::new(),
            consequence,
            confirm: verb,
            on_confirm: Rc::new(move |window, cx| on_confirm(false, window, cx)),
            typed: None,
        },
        window,
        cx,
    );
}

/// "Open <workspace>? N agent sessions are running and will be stopped."
/// (`027` US5.6): opening another workspace stops them as quitting does.
pub fn open_with_agents(
    workspace: &str,
    running: Running,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    destructive(
        Destructive {
            title: format!("Open {workspace}?").into(),
            names: Vec::new(),
            consequence: running_lines(running).into(),
            confirm: "Open".into(),
            on_confirm,
            typed: None,
        },
        window,
        cx,
    );
}

/// An agent's permission request for a session no pane shows (`013`
/// US3.5, `027` US3.6): Open session, Deny, Allow once.
pub struct AgentPermission {
    /// "<agent> wants to run a command".
    pub title: SharedString,
    /// The asking session's title, and its folder.
    pub session: SharedString,
    pub folder: SharedString,
    /// The command or the file, in the code font.
    pub detail: Option<SharedString>,
    pub on_open: Action,
    pub on_deny: Option<Action>,
    pub on_allow: Option<Action>,
}

pub fn agent_permission(d: AgentPermission, window: &mut Window, cx: &mut App) {
    let AgentPermission {
        title,
        session,
        folder,
        detail,
        on_open,
        on_deny,
        on_allow,
    } = d;
    let [deny_focus, allow_focus] = handles(cx);
    let open_focus = cx.focus_handle().tab_stop(true);
    let default = match (&on_allow, &on_deny) {
        (Some(_), _) => allow_focus.clone(),
        (None, Some(_)) => deny_focus.clone(),
        (None, None) => open_focus.clone(),
    };
    let opened = cx.background_executor().now();
    open(&default, window, cx, move |dialog, window, cx| {
        let mono = Fonts::mono(cx);
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_10))
            .child(named_text(
                &format!("In \u{201c}{session}\u{201d} \u{b7} "),
                std::slice::from_ref(&folder),
                ". The session is waiting for your answer.",
                cx,
            ))
            .children(detail.clone().map(|text| {
                div()
                    .py(size(theme::SPACE_6))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER))
                    .bg(color(theme::SUNKEN))
                    .font_family(mono)
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(text)
            }));
        let (open, deny, allow) = (on_open.clone(), on_deny.clone(), on_allow.clone());
        let enter = on_allow.clone();
        let link = div()
            .id("dialog-open-session")
            .track_focus(&open_focus)
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::PRIMARY))
            .child("Open session")
            .on_click(move |_, window, cx| {
                close(window, cx);
                open(window, cx);
            })
            .test_support();
        let mut footer = Vec::new();
        if let Some(deny) = deny {
            footer.push((
                deny_focus.clone(),
                button("dialog-deny", "Deny".into(), theme::ELEVATED)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .border_color(color(theme::BORDER_STRONG))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        close(window, cx);
                        deny(window, cx);
                    }),
            ));
        }
        if let Some(allow) = allow {
            footer.push((
                allow_focus.clone(),
                button("dialog-allow", "Allow once".into(), theme::AGENT).on_click(
                    move |_: &ClickEvent, window, cx| {
                        close(window, cx);
                        allow(window, cx);
                    },
                ),
            ));
        }
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Permission,
                title: title.clone(),
                body: body.into_any_element(),
                footer_left: Some(link.into_any_element()),
                footer,
            },
            window,
        )
        // Enter allows once, but not in the first moments: the dialog opened
        // by itself, perhaps under a key meant for another field.
        .on_ok(move |_, window, cx| {
            if cx.background_executor().now().duration_since(opened) < PERMISSION_ENTER_DELAY {
                return false;
            }
            close(window, cx);
            if let Some(allow) = &enter {
                allow(window, cx);
            }
            false
        })
    });
}

/// The agent's plan, or a request about its plan mode, in a session no pane
/// shows (`069` US2.2): it leads there and answers nothing.
pub struct AgentPlan {
    /// "<agent> has a plan", or the request's own title.
    pub title: SharedString,
    pub session: SharedString,
    pub folder: SharedString,
    /// The plan's title; `None` for a request without a plan.
    pub plan: Option<SharedString>,
    pub on_open: Action,
}

pub fn agent_plan(d: AgentPlan, window: &mut Window, cx: &mut App) {
    let AgentPlan {
        title,
        session,
        folder,
        plan,
        on_open,
    } = d;
    let [later_focus, open_focus] = handles(cx);
    let opened = cx.background_executor().now();
    open(
        &open_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .child(named_text(
                    &format!("In \u{201c}{session}\u{201d} \u{b7} "),
                    std::slice::from_ref(&folder),
                    ". The session is waiting for your answer.",
                    cx,
                ))
                .children(plan.clone().map(|title| {
                    div()
                        .id("dialog-plan-title")
                        .aria_label(title.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(title)
                        .test_support()
                }));
            let label = match plan {
                Some(_) => "Read plan",
                None => "Open session",
            };
            let (click, enter) = (on_open.clone(), on_open.clone());
            let footer = vec![
                cancel_button("Later", &later_focus),
                (
                    open_focus.clone(),
                    button("dialog-read-plan", label.into(), theme::AGENT).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Plan,
                    title: title.clone(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Not in the first moments: the dialog opened by itself, perhaps
            // under a key meant for another field.
            .on_ok(move |_, window, cx| {
                if cx.background_executor().now().duration_since(opened) < PERMISSION_ENTER_DELAY {
                    return false;
                }
                close(window, cx);
                enter(window, cx);
                false
            })
        },
    );
}

/// "Approve without sending 2 comments?", or before a choice after which
/// the agent asks nothing (`069` US1.6, US4.6). Enter cancels.
pub struct ApprovePlan {
    pub title: SharedString,
    pub consequence: SharedString,
    pub risky: bool,
    /// Whether the request still waits: the dialog closes when it does not.
    pub waits: Rc<dyn Fn(&App) -> bool>,
    pub on_confirm: Action,
}

pub fn approve_plan(d: ApprovePlan, window: &mut Window, cx: &mut App) {
    let ApprovePlan {
        title,
        consequence,
        risky,
        waits,
        on_confirm,
    } = d;
    let [cancel_focus, confirm_focus] = handles(cx);
    // Closed once: it is still drawn while it fades out.
    let closing = Rc::new(Cell::new(false));
    let close_once = move |window: &mut Window, cx: &mut App| {
        if !closing.replace(true) {
            close(window, cx);
        }
    };
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            if !waits(cx) {
                let close = close_once.clone();
                window.defer(cx, move |window, cx| close(window, cx));
            }
            let (level, fill) = match risky {
                true => (Level::Destructive, theme::DANGER),
                false => (Level::Plan, theme::AGENT),
            };
            let (cancel, enter, confirmed) =
                (close_once.clone(), close_once.clone(), close_once.clone());
            let on_confirm = on_confirm.clone();
            let (focus, later) = cancel_button("Cancel", &cancel_focus);
            let footer = vec![
                (
                    focus,
                    later.on_click(move |_: &ClickEvent, window, cx| cancel(window, cx)),
                ),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", "Approve".into(), fill).on_click(
                        move |_: &ClickEvent, window, cx| {
                            confirmed(window, cx);
                            on_confirm(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level,
                    title: title.clone(),
                    body: div().child(consequence.clone()).into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(move |_, window, cx| {
                enter(window, cx);
                false
            })
        },
    );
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

/// "Trust web?" (`085` US4.3), before a folder that is not trusted is added
/// to a session.
pub fn trust_folder(
    folder: &str,
    agent: &str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    warning(
        format!("Trust {folder}?").into(),
        Vec::new(),
        format!(
            "{agent} may run hooks and load skills from this folder, as it does from the \
             session\u{2019}s own. Add it only if you trust its code."
        )
        .into(),
        "Trust and Add",
        on_confirm,
        window,
        cx,
    );
}

/// The question before an agent starts in a folder for its draft (`085`
/// US1.2).
pub fn trust_draft_folder(
    folder: &str,
    agent: &str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    warning(
        format!("Trust {folder}?").into(),
        Vec::new(),
        format!(
            "{agent} starts in this folder and may run its hooks and load its skills. \
             Trust it only if you trust its code."
        )
        .into(),
        "Trust Folder",
        on_confirm,
        window,
        cx,
    );
}

/// "Add Now" (`085` US4.4): the folders of a session change without waiting
/// for `tasks`, which end. `what` is "Add web", `confirm` the button.
pub fn folders_now(
    what: &str,
    confirm: &'static str,
    tasks: Option<EndingTasks>,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    destructive_with(
        Destructive {
            title: format!("{what} now?").into(),
            names: Vec::new(),
            consequence: "The agent starts again for it, and what it runs in the background ends. \
                          The conversation is kept."
                .into(),
            confirm: confirm.into(),
            on_confirm,
            typed: None,
        },
        tasks,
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

/// The warning before a file of a folder that is not trusted first runs
/// (`071` US4.7).
pub fn trust_file(
    folder: SharedString,
    file: &str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    trust(
        format!("Trust {folder} and run {file}?").into(),
        "The file runs in the terminal with your access to files and the network. \
         Only do this for folders you trust.",
        on_confirm,
        window,
        cx,
    );
}

/// Before a file outside the workspace runs, each time: there is no folder
/// to trust (`071` R13).
pub fn run_outside_file(path: String, on_confirm: Action, window: &mut Window, cx: &mut App) {
    warning(
        "Run this file?".into(),
        vec![path.into()],
        " is in no folder of this workspace. It runs with your access to files and the network."
            .into(),
        "Run",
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
    warning(
        "Run this task?".into(),
        vec![command.into()],
        format!(" will run in {dir}.").into(),
        "Run",
        on_confirm,
        window,
        cx,
    );
}

/// "Run tests after each turn in <folder>?" (`082` US2.2): what will run
/// without a question from then on; Cancel is the default.
pub fn tests_after_turn(
    folder: SharedString,
    commands: Vec<SharedString>,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    let [cancel_focus, confirm_focus] = handles(cx);
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let mono = cx.global::<Fonts>().mono.clone();
            let on_confirm = on_confirm.clone();
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .child(
                    "Tests are code, and an agent may have written them. They will run after \
                     each turn without asking you.",
                )
                .when(!commands.is_empty(), |body| {
                    body.child(
                        div()
                            .id("dialog-commands")
                            .aria_label(commands.join("\n"))
                            .flex()
                            .flex_col()
                            .p(size(theme::SPACE_8))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::SUNKEN))
                            .font_family(mono)
                            .text_size(theme::code(theme::TEXT_SM))
                            .children(commands.iter().map(|c| div().child(c.clone())))
                            .test_support(),
                    )
                });
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", "Turn On".into(), theme::PRIMARY).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            on_confirm(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Warning,
                    title: format!("Run tests after each turn in {folder}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
    );
}

/// "Turn on language servers for <folder>?" (`019` US1.3): the programs
/// that would start; "Trust and turn on" runs `on_confirm`, which trusts
/// the folder; Cancel is the default.
pub fn trust_lsp(
    folder: &str,
    programs: Vec<SharedString>,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    let (lead, after) = match programs.len() {
        0 => ("", "Language servers run code from the folder."),
        1 => ("This starts ", ", which runs code from the folder."),
        _ => ("This starts ", ", which run code from the folder."),
    };
    warning_with(
        format!("Turn on language servers for {folder}?").into(),
        lead,
        programs,
        format!("{after} Only do this for folders you trust.").into(),
        "Trust and turn on",
        on_confirm,
        window,
        cx,
    );
}

/// "Format <folder> with Prettier?" (`086` US3.4), before a formatter is
/// turned on in a folder that is not trusted.
pub fn trust_formatter(
    folder: &str,
    formatter: &str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    warning(
        format!("Format {folder} with {formatter}?").into(),
        Vec::new(),
        format!(
            "Saving a file then runs the {formatter} installed in this project. Its \
             configuration and plugins are code from the repository. Only do this for folders \
             you trust."
        )
        .into(),
        "Trust and turn on",
        on_confirm,
        window,
        cx,
    );
}

/// "Trust and start “name”?" (`051` US4.1): what the server runs or where
/// it connects, and where it is saved; "Trust and start" runs `on_trust`,
/// "Open config" `on_open_config`; Cancel is the default.
pub struct TrustMcp {
    pub name: SharedString,
    /// The command with its arguments, or the URL.
    pub target: SharedString,
    pub remote: bool,
    /// The settings file, as the footer of Settings writes it.
    pub saved_to: SharedString,
    /// What to mind about a browser (`088` FR-006).
    pub caution: Option<&'static str>,
    pub on_trust: Action,
    pub on_open_config: Action,
}

/// Text beside a yellow warning sign.
pub(crate) fn caution_line(id: &'static str, text: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_MCP_ADD))
        .text_color(color(theme::FOREGROUND))
        .child(div().flex_none().pt(size(theme::SPACE_2)).child(codicon(
            Codicon::Warning,
            theme::ICON_SIZE_SMALL,
            theme::WARNING,
        )))
        .child(div().flex_1().min_w_0().child(text))
        .aria_label(text)
        .test_support()
}

pub fn trust_mcp(d: TrustMcp, window: &mut Window, cx: &mut App) {
    let TrustMcp {
        name,
        target,
        remote,
        saved_to,
        caution,
        on_trust,
        on_open_config,
    } = d;
    let [cancel_focus, trust_focus, config_focus] = handles(cx);
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let mono = cx.global::<Fonts>().mono.clone();
            let lead = if remote {
                "Coris will connect to this server and send it what agents ask of its tools:"
            } else {
                "Coris will run this command on your computer, with your access to files and \
                 the network:"
            };
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_8))
                .child(lead)
                .child(
                    div()
                        .id("dialog-mcp-target")
                        .py(size(theme::SPACE_6))
                        .px(size(theme::SPACE_10))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(theme::BORDER))
                        .bg(color(theme::SUNKEN))
                        .font_family(mono)
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(target.clone())
                        .aria_label(target.clone())
                        .test_support(),
                )
                .child(format!(
                    "Agents in this workspace can then call its tools. Each call still goes \
                     through Permissions. Saved to {saved_to}."
                ))
                .children(caution.map(|text| caution_line("dialog-mcp-caution", text)));
            let config = on_open_config.clone();
            let link = div()
                .id("dialog-open-config")
                .track_focus(&config_focus)
                .cursor_pointer()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::PRIMARY))
                .child("Open config")
                .on_click(move |_, window, cx| {
                    close(window, cx);
                    config(window, cx);
                })
                .test_support();
            let trust = on_trust.clone();
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    trust_focus.clone(),
                    button("dialog-confirm", "Trust and start".into(), theme::PRIMARY).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            trust(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Warning,
                    title: format!("Trust and start \u{201c}{name}\u{201d}?").into(),
                    body: body.into_any_element(),
                    footer_left: Some(link.into_any_element()),
                    footer,
                },
                window,
            )
            // Enter runs the default: Cancel.
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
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
    warning(
        title,
        Vec::new(),
        body.into(),
        "Trust and continue",
        on_confirm,
        window,
        cx,
    );
}

/// A risk the user can accept: Cancel is the default and the accepting
/// button is neutral.
pub(crate) fn warning(
    title: SharedString,
    names: Vec<SharedString>,
    text: SharedString,
    confirm: &'static str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    warning_with(title, "", names, text, confirm, on_confirm, window, cx);
}

/// [`warning`] with text before the names.
#[allow(clippy::too_many_arguments)]
fn warning_with(
    title: SharedString,
    lead: &'static str,
    names: Vec<SharedString>,
    text: SharedString,
    confirm: &'static str,
    on_confirm: Action,
    window: &mut Window,
    cx: &mut App,
) {
    let [cancel_focus, confirm_focus] = handles(cx);
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let on_confirm = on_confirm.clone();
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", confirm.into(), theme::ELEVATED)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            on_confirm(window, cx);
                        }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Warning,
                    title: title.clone(),
                    body: named_text(lead, &names, &text, cx).into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter runs the default: here that is Cancel. Closed here, not by
            // answering `true`: the library then loses the focus to return.
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
    );
}

pub fn save_changes(d: SaveChanges, window: &mut Window, cx: &mut App) {
    let SaveChanges {
        title,
        body,
        save,
        on_save,
        on_discard,
    } = d;
    let [discard_focus, cancel_focus, save_focus] = handles(cx);
    open(&save_focus.clone(), window, cx, move |dialog, window, _| {
        let discard = on_discard.clone();
        let (click, enter) = (on_save.clone(), on_save.clone());
        // The choice that loses work sits apart, away from the default.
        let dont_save = ringed(
            (
                discard_focus.clone(),
                button(
                    "dialog-discard",
                    "Don\u{2019}t save".into(),
                    theme::ELEVATED,
                )
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .border_color(color(theme::BORDER_STRONG))
                .on_click(move |_: &ClickEvent, window, cx| {
                    close(window, cx);
                    discard(window, cx);
                }),
            ),
            window,
        );
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            (
                save_focus.clone(),
                button("dialog-confirm", save.clone(), theme::PRIMARY).on_click(
                    move |_: &ClickEvent, window, cx| {
                        close(window, cx);
                        click(window, cx);
                    },
                ),
            ),
        ];
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Warning,
                title: title.clone(),
                body: div().child(body.clone()).into_any_element(),
                footer_left: Some(dont_save),
                footer,
            },
            window,
        )
        // Enter runs the default button, Save. As `info`: close first.
        .on_ok(move |_, window, cx| {
            close(window, cx);
            enter(window, cx);
            false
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
    let [cancel_focus, stash_focus, migrate_focus, force_focus] = handles(cx);
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let mono = Fonts::mono(cx);
            let mut list = div().flex().flex_col().mt(size(theme::SPACE_6));
            for file in files.iter().take(10) {
                list = list.child(
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_BASE))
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
                (
                    stash_focus.clone(),
                    button("dialog-stash", "Stash & Switch".into(), theme::ELEVATED)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            stash(window, cx);
                        }),
                ),
                (
                    migrate_focus.clone(),
                    button("dialog-migrate", "Migrate Changes".into(), theme::ELEVATED)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            migrate(window, cx);
                        }),
                ),
                (
                    force_focus.clone(),
                    button("dialog-force", "Force Switch".into(), theme::ELEVATED)
                        .text_color(color(theme::DANGER))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            let files = if count == 1 { "file" } else { "files" };
                            destructive(
                                Destructive {
                                    title: format!("Discard local changes to {count} {files}?")
                                        .into(),
                                    names: Vec::new(),
                                    consequence: "This can't be undone.".into(),
                                    confirm: "Discard and switch".into(),
                                    on_confirm: force.clone(),
                                    typed: None,
                                },
                                window,
                                cx,
                            );
                        }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Warning,
                    title: format!("Switch to {branch}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter runs the default: here that is Cancel. Closed here, not by
            // answering `true`: the library then loses the focus to return.
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
    );
}

pub fn failure(f: Failure, window: &mut Window, cx: &mut App) {
    let Failure {
        title,
        message,
        details,
        next,
    } = f;
    let expanded = Rc::new(Cell::new(false));
    let close_focus = cx.focus_handle();
    let next_focus = cx.focus_handle();
    let has_next = next.is_some();
    let default = if has_next {
        next_focus.clone()
    } else {
        close_focus.clone()
    };
    let on_ok = next.as_ref().map(|(_, action)| action.clone());
    open(&default, window, cx, move |dialog, window, cx| {
        let is_open = expanded.get();
        let toggle = expanded.clone();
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
                    .text_size(theme::text(theme::TEXT_SM))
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
                            })
                            .test_support(),
                    ),
            )
            .when(is_open, |this| {
                // As received: one line per output line, never reflowed.
                this.child(
                    div()
                        .id("dialog-output")
                        .max_h(size(theme::DIALOG_DETAILS_MAX_HEIGHT))
                        .overflow_scroll()
                        .px(size(theme::SPACE_10))
                        .py(size(theme::SPACE_8))
                        .font_family(Fonts::mono(cx))
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND))
                        .children(details.lines().map(|line| {
                            div()
                                .whitespace_nowrap()
                                .child(if line.is_empty() { " " } else { line }.to_owned())
                        }))
                        .test_support(),
                )
            });
        let body = div().flex().flex_col().child(message.clone()).child(output);
        let mut footer = vec![cancel_button("Close", &close_focus)];
        if let Some((label, action)) = &next {
            let action = action.clone();
            footer.push((
                next_focus.clone(),
                button("dialog-confirm", label.clone(), theme::PRIMARY).on_click(
                    move |_: &ClickEvent, window, cx| {
                        close(window, cx);
                        action(window, cx);
                    },
                ),
            ));
        }
        let width = if is_open {
            theme::DIALOG_WIDTH_WIDE
        } else {
            theme::DIALOG_WIDTH
        };
        let on_ok = on_ok.clone();
        frame(
            dialog,
            Frame {
                width,
                level: Level::Error,
                title: title.clone(),
                body: body.into_any_element(),
                footer_left: None,
                footer,
            },
            window,
        )
        // Enter runs the next step when there is one, else closes. As
        // `info`: close first, then act.
        .on_ok(move |_, window, cx| {
            close(window, cx);
            if let Some(action) = &on_ok {
                action(window, cx);
            }
            false
        })
    });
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
            close(window, cx);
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
    let [cancel_focus, confirm_focus] = handles(cx);
    let (field, note) = (name.clone(), message.clone());
    window.open_dialog(cx, move |dialog, window, cx| {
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
                    .text_size(theme::text(theme::TEXT_SM))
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
            (
                confirm_focus.clone(),
                button("dialog-confirm", "Add Tag".into(), theme::PRIMARY)
                    .disabled(!valid)
                    .when(!valid, |this| this.cursor_default())
                    .on_click(move |_: &ClickEvent, window, cx| {
                        add(window, cx);
                    }),
            ),
        ];
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Info,
                title: format!("Add tag at {short_id}").into(),
                body: body.into_any_element(),
                footer_left: None,
                footer,
            },
            window,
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
            close(window, cx);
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
    let [cancel_focus, confirm_focus] = handles(cx);
    let field = name.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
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
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .children(error)
                    .test_support(),
            );
        let (click, enter) = (submit.clone(), submit.clone());
        let footer = vec![
            cancel_button("Cancel", &cancel_focus),
            (
                confirm_focus.clone(),
                button("dialog-confirm", "Rename".into(), theme::PRIMARY)
                    .disabled(!usable(&text))
                    .when(!usable(&text), |this| this.cursor_default())
                    .on_click(move |_: &ClickEvent, window, cx| {
                        click(window, cx);
                    }),
            ),
        ];
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Info,
                title: format!("Rename branch {old}").into(),
                body: body.into_any_element(),
                footer_left: None,
                footer,
            },
            window,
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
            close(window, cx);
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
    let [cancel_focus, confirm_focus] = handles(cx);
    let (title, confirm): (SharedString, SharedString) = match &current {
        Some(c) => (format!("Edit remote {}", c.name).into(), "Save".into()),
        None => ("Add remote".into(), "Add remote".into()),
    };
    let fields = (name.clone(), fetch, push);
    window.open_dialog(cx, move |dialog, window, cx| {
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
                            .text_size(theme::text(theme::TEXT_SM))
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
            (
                confirm_focus.clone(),
                button("dialog-confirm", confirm.clone(), theme::PRIMARY)
                    .disabled(!valid)
                    .when(!valid, |this| this.cursor_default())
                    .on_click(move |_: &ClickEvent, window, cx| {
                        click(window, cx);
                    }),
            ),
        ];
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH,
                level: Level::Info,
                title: title.clone(),
                body: body.into_any_element(),
                footer_left: None,
                footer,
            },
            window,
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
    let [cancel_focus, merge_focus] = handles(cx);
    open(
        &merge_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .child(
                    div()
                        .font_family(Fonts::mono(cx))
                        .text_size(theme::code(theme::TEXT_BASE))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(summary.clone()),
                )
                .child("A merge commit is created even when a fast-forward is possible.");
            let (click, enter) = (on_merge.clone(), on_merge.clone());
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    merge_focus.clone(),
                    button("dialog-confirm", "Merge".into(), theme::PRIMARY).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Info,
                    title: format!("Merge {short_id} into {branch}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter merges. This dialog closes first, since the merge may open
            // the trust dialog, which closing on return would close instead.
            .on_ok(move |_, window, cx| {
                close(window, cx);
                enter(window, cx);
                false
            })
        },
    );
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
    let [cancel_focus, confirm_focus] = handles(cx);
    open(
        &cancel_focus.clone(),
        window,
        cx,
        move |dialog, window, _| {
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
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", "Reset".into(), fill).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            on_reset(mode.get(), window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH,
                    level: Level::Warning,
                    title: format!("Reset {branch} to {short_id}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            // Enter runs the default: here that is Cancel. Closed here, not by
            // answering `true`: the library then loses the focus to return.
            .on_ok(|_, window, cx| {
                close(window, cx);
                false
            })
        },
    );
}

/// One file a restore changes, as the dialog lists it (`064` US3.2).
#[derive(Clone)]
pub struct RestoreFile {
    pub path: SharedString,
    /// "+38", "+5 −2", "new", "deleted".
    pub size: SharedString,
}

/// What the user ticked in the restore dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreChoice {
    pub conversation: bool,
    pub code: bool,
    /// The files changed by hand too (US3.6).
    pub by_hand: bool,
}

pub type RestoreAction = Rc<dyn Fn(RestoreChoice, &mut Window, &mut App)>;

/// Restore checkpoint (`064` US3).
pub struct RestoreCheckpoint {
    /// "4:41 PM".
    pub time: SharedString,
    /// Offered only when the agent can cut its conversation (US3.8).
    pub conversation: bool,
    /// The files the agent changed after the checkpoint.
    pub files: Vec<RestoreFile>,
    /// The files changed otherwise, in yellow, unticked (US3.6).
    pub by_hand: Vec<RestoreFile>,
    /// A turn runs: it is stopped first (US3.9).
    pub running: bool,
    /// The names of the folders added to the session, which it leaves alone
    /// (`085` FR-018).
    pub untouched: Option<String>,
    pub on_restore: RestoreAction,
}

/// "Restore to the checkpoint at <time>?": Conversation and Code ticked,
/// the files with their sizes, the warning that commands are not undone,
/// and a main button that follows the ticks.
pub fn restore_checkpoint(d: RestoreCheckpoint, window: &mut Window, cx: &mut App) {
    let RestoreCheckpoint {
        time,
        conversation,
        files,
        by_hand,
        running,
        untouched,
        on_restore,
    } = d;
    let has_code = !files.is_empty() || !by_hand.is_empty();
    let conv_tick = Rc::new(Cell::new(conversation));
    let code_tick = Rc::new(Cell::new(has_code));
    let hand_tick = Rc::new(Cell::new(false));
    let [cancel_focus, confirm_focus] = handles(cx);
    open(
        &confirm_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let choice = RestoreChoice {
                conversation: conversation && conv_tick.get(),
                code: has_code && code_tick.get(),
                by_hand: has_code && code_tick.get() && hand_tick.get(),
            };
            let label = match (choice.conversation, choice.code) {
                (true, true) => "Restore both",
                (true, false) => "Restore conversation",
                (false, true) => "Restore code",
                (false, false) => "Restore",
            };
            let none = !choice.conversation && !choice.code;
            let mono = cx.global::<Fonts>().mono.clone();
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .when(conversation, |b| {
                    b.child(tick(
                        "dialog-restore-conversation",
                        "Conversation",
                        div()
                            .child(
                                "Remove everything after this message. It stays as an earlier attempt.",
                            )
                            .into_any_element(),
                        &conv_tick,
                    ))
                })
                .when(has_code, |b| {
                    let list = if files.is_empty() {
                        div()
                            .child("No file the agent changed")
                            .into_any_element()
                    } else {
                        file_list(&files, theme::FOREGROUND_BRIGHT, &mono)
                    };
                    b.child(tick("dialog-restore-code", "Code", list, &code_tick))
                })
                .when(has_code && !by_hand.is_empty(), |b| {
                    b.child(div().pl(size(theme::SPACE_24)).child(tick(
                        "dialog-restore-by-hand",
                        "Changed by hand",
                        file_list(&by_hand, theme::WARNING, &mono),
                        &hand_tick,
                    )))
                })
                .children(untouched.as_ref().map(|names| {
                    let text = format!("Checkpoints do not cover {names}: nothing changes there.");
                    div()
                        .id("dialog-restore-folders")
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .aria_label(text.clone())
                        .child(text)
                        .test_support()
                }))
                .child(
                    div()
                        .id("dialog-restore-warning")
                        .flex()
                        .items_start()
                        .gap(size(theme::SPACE_8))
                        .p(size(theme::SPACE_8))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .bg(color(theme::WARNING_TINT))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::WARNING))
                        .child(codicon(Codicon::Warning, theme::ICON_SIZE_SMALL, theme::WARNING))
                        .child(if running {
                            "The running turn is stopped first. Commands the agent ran \
                             (installs, migrations, pushes) are not undone."
                        } else {
                            "Commands the agent ran (installs, migrations, pushes) are not undone."
                        })
                        .test_support(),
                );
            let (click, enter) = (on_restore.clone(), on_restore.clone());
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", label.into(), theme::PRIMARY)
                        .disabled(none)
                        .when(none, |this| this.cursor_default())
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(choice, window, cx);
                        }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Warning,
                    title: format!("Restore to the checkpoint at {time}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(move |_, window, cx| {
                if !none {
                    close(window, cx);
                    enter(choice, window, cx);
                }
                false
            })
        },
    );
}

/// "Run these commands from .coris/worktree.toml?" (`065` US1.6): the
/// commands in the code font; Skip is the default and goes on without
/// them.
pub fn approve_commands(
    commands: Vec<SharedString>,
    on_run: Action,
    on_skip: Action,
    window: &mut Window,
    cx: &mut App,
) {
    let [skip_focus, run_focus] = handles(cx);
    open(
        &skip_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let mono = cx.global::<Fonts>().mono.clone();
            let (run, skip) = (on_run.clone(), on_skip.clone());
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .child(
                    "They come from the repository and run on this computer, in each new \
                 worktree and from Run. You are asked again when they change.",
                )
                .child(
                    div()
                        .id("dialog-commands")
                        .flex()
                        .flex_col()
                        .p(size(theme::SPACE_8))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .bg(color(theme::SUNKEN))
                        .font_family(mono)
                        .text_size(theme::code(theme::TEXT_SM))
                        .children(commands.iter().map(|c| div().child(c.clone())))
                        .test_support(),
                );
            let footer = vec![
                (
                    skip_focus.clone(),
                    button("dialog-skip", "Skip".into(), theme::ELEVATED)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .border_color(color(theme::BORDER_STRONG))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            skip(window, cx);
                        }),
                ),
                (
                    run_focus.clone(),
                    button("dialog-confirm", "Run".into(), theme::PRIMARY).on_click(
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            run(window, cx);
                        },
                    ),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Warning,
                    title: "Run these commands from .coris/worktree.toml?".into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
        },
    );
}

/// What Archive does, as ticked (`065` US3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveChoice {
    pub remove_worktree: bool,
    pub delete_branch: bool,
    /// The running commands to stop, by index in [`ArchiveSession::runs`].
    pub stop: Vec<usize>,
}

pub type ArchiveAction = Rc<dyn Fn(ArchiveChoice, &mut Window, &mut App)>;

pub struct ArchiveSession {
    pub title: SharedString,
    pub branch: SharedString,
    pub base: SharedString,
    /// "2 hours ago" when merged; `None` when not merged.
    pub merged: Option<SharedString>,
    /// The pull request that merged it (`074`).
    pub pull: Option<u64>,
    /// The pull request GitHub merges by itself, also without the session.
    pub awaited: Option<u64>,
    /// The commits a merged pull request did not take.
    pub left: usize,
    /// The worktree's path and size, when it is still there.
    pub worktree: Option<(SharedString, SharedString)>,
    /// Files with changes in the worktree, lost when it is removed.
    pub changed: usize,
    /// "api :8081" for each running command.
    pub runs: Vec<SharedString>,
    /// The background tasks that stop with the session (`073` FR-007).
    pub tasks: Option<EndingTasks>,
    pub on_archive: ArchiveAction,
}

/// "Archive “<title>”?" (`065` US3.2–3.4).
pub fn archive_session(d: ArchiveSession, window: &mut Window, cx: &mut App) {
    let ArchiveSession {
        title,
        branch,
        base,
        merged,
        pull,
        awaited,
        left,
        worktree,
        changed,
        runs,
        tasks,
        on_archive,
    } = d;
    // Uncommitted changes are kept unless the user ticks their loss.
    let remove = Rc::new(Cell::new(worktree.is_some() && changed == 0));
    let delete = Rc::new(Cell::new(merged.is_some()));
    let stops: Vec<Rc<Cell<bool>>> = runs.iter().map(|_| Rc::new(Cell::new(true))).collect();
    let [cancel_focus, confirm_focus] = handles(cx);
    open(
        &confirm_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let choice = ArchiveChoice {
                remove_worktree: worktree.is_some() && remove.get(),
                delete_branch: merged.is_some() && delete.get(),
                stop: stops
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.get())
                    .map(|(i, _)| i)
                    .collect(),
            };
            let mono = cx.global::<Fonts>().mono.clone();
            let code = |text: &SharedString| {
                div()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(text.clone())
            };
            let line = match &merged {
                Some(when) => div()
                    .id("dialog-archive-merged")
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_4))
                    .child(code(&branch))
                    .child("was merged into")
                    .child(code(&base))
                    .children(pull.map(|n| format!("in #{n}")))
                    .child(format!("{when}."))
                    .test_support(),
                None => div()
                    .id("dialog-archive-not-merged")
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_4))
                    .text_color(color(theme::WARNING))
                    .child(code(&branch))
                    .child("is not merged into")
                    .child(code(&base))
                    .child(match left {
                        0 => ". The branch is kept.".to_owned(),
                        1 => ": 1 commit is only here. The branch is kept.".into(),
                        n => format!(": {n} commits are only here. The branch is kept."),
                    })
                    .test_support(),
            };
            let mut body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .child(line);
            if let Some((path, size_text)) = &worktree {
                let note = if changed > 0 {
                    format!(
                        "{path} \u{b7} {size_text} \u{b7} {changed} file{} with changes would be lost",
                        if changed == 1 { "" } else { "s" }
                    )
                } else {
                    format!("{path} \u{b7} {size_text}")
                };
                body = body.child(tick(
                    "dialog-archive-worktree",
                    "Remove the worktree",
                    div().child(note).into_any_element(),
                    &remove,
                ));
            }
            if merged.is_some() {
                body = body.child(tick(
                    "dialog-archive-branch",
                    "Delete the branch",
                    div().child("Merged, so nothing is lost").into_any_element(),
                    &delete,
                ));
            }
            for (i, (run, flag)) in runs.iter().zip(&stops).enumerate() {
                body = body.child(tick(
                    ElementId::Name(format!("dialog-archive-stop-{i}").into()),
                    format!("Stop {run}"),
                    div().into_any_element(),
                    flag,
                ));
            }
            body = body.children(awaited.map(|n| {
                let says =
                    format!("Merge when ready stays on: GitHub merges #{n} without this session.");
                div()
                    .id("dialog-archive-awaited")
                    .aria_label(says.clone())
                    .child(says)
                    .test_support()
            }));
            body = body.children(tasks.as_ref().map(|tasks| tasks_line(tasks, cx)));
            let (click, enter) = (on_archive.clone(), on_archive.clone());
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", "Archive".into(), theme::PRIMARY).on_click({
                        let choice = choice.clone();
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(choice.clone(), window, cx);
                        }
                    }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Confirm,
                    title: format!("Archive \u{201c}{title}\u{201d}?").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(move |_, window, cx| {
                close(window, cx);
                enter(choice.clone(), window, cx);
                false
            })
        },
    );
}

/// A part in the dialog of "Archive Parts…" (`090`).
pub struct ArchivePart {
    /// "Refund endpoint: worktree and branch".
    pub label: SharedString,
    pub note: SharedString,
    /// There is something to remove.
    pub can: bool,
    /// Ticked at first: nothing would be lost.
    pub ticked: bool,
}

pub type ArchivePartsAction = Rc<dyn Fn(Vec<bool>, &mut Window, &mut App)>;

/// "Archive the 3 parts?": one tick for what goes with each.
pub fn archive_parts(
    parts: Vec<ArchivePart>,
    on_archive: ArchivePartsAction,
    window: &mut Window,
    cx: &mut App,
) {
    let ticks: Vec<Rc<Cell<bool>>> = (parts.iter())
        .map(|p| Rc::new(Cell::new(p.can && p.ticked)))
        .collect();
    let [cancel_focus, confirm_focus] = handles(cx);
    let (title, confirm) = match parts.len() {
        1 => ("Archive the part?".to_owned(), "Archive 1 Part".to_owned()),
        n => (
            format!("Archive the {n} parts?"),
            format!("Archive {n} Parts"),
        ),
    };
    open(
        &confirm_focus.clone(),
        window,
        cx,
        move |dialog, window, _| {
            let choice: Vec<bool> = ticks.iter().map(|t| t.get()).collect();
            let mut body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .child("Their transcripts stay under Done. Tick what to remove as well.");
            for (i, (part, flag)) in parts.iter().zip(&ticks).enumerate() {
                let id = ElementId::Name(format!("dialog-part-{}", i + 1).into());
                let note = div()
                    .id(ElementId::Name(
                        format!("dialog-part-note-{}", i + 1).into(),
                    ))
                    .aria_label(part.note.clone())
                    .child(part.note.clone())
                    .test_support()
                    .into_any_element();
                body = body.child(match part.can {
                    true => tick(id, part.label.clone(), note, flag),
                    false => div()
                        .id(id)
                        .child(part.label.clone())
                        .child(note)
                        .into_any_element(),
                });
            }
            let (click, enter) = (on_archive.clone(), on_archive.clone());
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", confirm.clone().into(), theme::PRIMARY).on_click({
                        let choice = choice.clone();
                        move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(choice.clone(), window, cx);
                        }
                    }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Confirm,
                    title: title.clone().into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(move |_, window, cx| {
                close(window, cx);
                enter(choice.clone(), window, cx);
                false
            })
        },
    );
}

/// "payments.rs +38 · orders.rs +13 · refund.rs new".
fn file_list(files: &[RestoreFile], tint: u32, mono: &SharedString) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_x(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_SM))
        .children(files.iter().enumerate().map(|(i, f)| {
            div()
                .flex()
                .gap(size(theme::SPACE_4))
                .when(i > 0, |b| {
                    b.child(div().text_color(color(theme::SUBTLE)).child("·"))
                })
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(tint))
                        .child(f.path.clone()),
                )
                .child(
                    div()
                        .text_color(color(if f.size.starts_with('+') {
                            theme::SUCCESS
                        } else {
                            theme::MUTED
                        }))
                        .child(f.size.clone()),
                )
        }))
        .into_any_element()
}

/// A tick with its label and a line under it; `flag` holds its state.
fn tick(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    note: AnyElement,
    flag: &Rc<Cell<bool>>,
) -> AnyElement {
    let label: SharedString = label.into();
    let checked = flag.get();
    let flag = flag.clone();
    div()
        .id(id.into())
        .aria_label(label.clone())
        .flex()
        .items_start()
        .gap(size(theme::SPACE_10))
        .cursor_pointer()
        .child(
            div()
                .mt(size(theme::SPACE_2))
                .size(size(theme::GRAPH_CHECKBOX))
                .flex_shrink_0()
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
                .bg(color(if checked {
                    theme::fill(theme::PRIMARY)
                } else {
                    theme::SUNKEN
                }))
                .when(checked, |this| {
                    this.child(codicon(Codicon::Check, theme::SPACE_10, theme::ON_FILL))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_2))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(note),
                ),
        )
        .on_click(move |_, window, _| {
            flag.set(!flag.get());
            window.refresh();
        })
        .test_support()
        .into_any_element()
}

/// What Fork session was asked with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkChoice {
    pub name: String,
    pub agent: String,
    pub branch: String,
    /// "Bring the conversation up to here".
    pub bring: bool,
}

pub type ForkAction = Rc<dyn Fn(ForkChoice, &mut Window, &mut App)>;

/// Fork from here (`064` US4).
pub struct ForkSession {
    /// The session's title.
    pub title: SharedString,
    /// The installed agents `(id, name)`, the session's own first.
    pub agents: Vec<(String, SharedString)>,
    /// The session's agent can continue the conversation itself.
    pub continues: bool,
    /// "Checkpoint 4:52 PM · after “Use 422…”".
    pub from: SharedString,
    /// The suggested branch name.
    pub branch: SharedString,
    /// Whether a branch name is taken.
    pub taken: Rc<dyn Fn(&str) -> bool>,
    pub on_fork: ForkAction,
}

/// "Fork “<title>”": Name, Agent, From and Branch, the tick that brings
/// the conversation, and Fork session, disabled while the branch is not
/// usable.
pub fn fork_session(d: ForkSession, window: &mut Window, cx: &mut App) {
    let ForkSession {
        title,
        agents,
        continues,
        from,
        branch,
        taken,
        on_fork,
    } = d;
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Name")
            .default_value(format!("{title} \u{b7} fork"))
    });
    let branch_field = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Branch")
            .default_value(branch.clone())
    });
    let agent = Rc::new(std::cell::RefCell::new(
        agents.first().map(|a| a.0.clone()).unwrap_or_default(),
    ));
    let bring = Rc::new(Cell::new(true));
    let refresh = |window: &mut Window, cx: &mut App, state: &gpui_kit::Entity<InputState>| {
        window.subscribe(state, cx, |_, event: &InputEvent, window, _| {
            if matches!(event, InputEvent::Change) {
                window.refresh();
            }
        })
    };
    let typing = Rc::new((
        refresh(window, cx, &name),
        refresh(window, cx, &branch_field),
    ));
    let [cancel_focus, confirm_focus] = handles(cx);
    let (name_field, own) = (name.clone(), agents.first().map(|a| a.0.clone()));
    open(
        &confirm_focus.clone(),
        window,
        cx,
        move |dialog, window, cx| {
            let _keep = typing.clone();
            let picked = agent.borrow().clone();
            let picked_name = agents
                .iter()
                .find(|a| a.0 == picked)
                .map(|a| a.1.clone())
                .unwrap_or_default();
            let same = own.as_deref() == Some(picked.as_str()) && continues;
            let branch_text = coris_agent::without_accents(branch_field.read(cx).value().trim());
            let name_text = name_field.read(cx).value().trim().to_owned();
            let error = if branch_text.is_empty() {
                Some("Name the branch".to_owned())
            } else if let Err(e) = is_valid_branch_name(&branch_text) {
                Some(e.to_string())
            } else if taken(&branch_text) {
                Some(format!(
                    "A branch named \u{201c}{branch_text}\u{201d} already exists"
                ))
            } else {
                None
            };
            let usable = error.is_none() && !name_text.is_empty();
            let mono = cx.global::<Fonts>().mono.clone();
            let row = |label: &'static str, field: AnyElement| {
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .child(
                        div()
                            .w(size(64.))
                            .flex_shrink_0()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(label),
                    )
                    .child(div().flex_1().min_w_0().child(field))
            };
            let segments = div()
                .flex()
                .gap(size(theme::SPACE_4))
                .children(agents.iter().map(|(id, label)| {
                    let on = *id == picked;
                    let (agent, id) = (agent.clone(), id.clone());
                    div()
                        .id(SharedString::from(format!("dialog-fork-agent-{id}")))
                        .aria_label(label.clone())
                        .h(size(theme::CONTROL_HEIGHT))
                        .px(size(theme::SPACE_10))
                        .flex()
                        .items_center()
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(if on {
                            theme::PRIMARY
                        } else {
                            theme::BORDER_STRONG
                        }))
                        .bg(color(if on { theme::ELEVATED } else { theme::SUNKEN }))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(if on {
                            theme::FOREGROUND_BRIGHT
                        } else {
                            theme::MUTED
                        }))
                        .cursor_pointer()
                        .child(label.clone())
                        .on_click(move |_, window, _| {
                            *agent.borrow_mut() = id.clone();
                            window.refresh();
                        })
                        .test_support()
                }));
            let hint = if same {
                format!("{picked_name} continues the same conversation in the fork.")
            } else {
                format!("{picked_name} starts fresh with a written summary of the conversation.")
            };
            let body = div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .child(row(
                    "Name",
                    Input::new(&name_field)
                        .id("dialog-fork-name")
                        .into_any_element(),
                ))
                .child(row("Agent", segments.into_any_element()))
                .child(row(
                    "From",
                    div()
                        .id("dialog-fork-from")
                        .aria_label(from.clone())
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND))
                        .child(from.clone())
                        .test_support()
                        .into_any_element(),
                ))
                .child(row(
                    "Branch",
                    div()
                        .flex()
                        .flex_col()
                        .gap(size(theme::SPACE_4))
                        .child(
                            Input::new(&branch_field)
                                .id("dialog-fork-branch")
                                .font_family(mono.clone()),
                        )
                        .child(
                            div()
                                .id("dialog-fork-branch-note")
                                .aria_label(error.clone().unwrap_or_default())
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(if error.is_some() {
                                    theme::DANGER
                                } else {
                                    theme::MUTED
                                }))
                                .child(error.clone().unwrap_or_else(|| "new worktree".into()))
                                .test_support(),
                        )
                        .into_any_element(),
                ))
                .child(tick(
                    "dialog-fork-bring",
                    "Bring the conversation up to here",
                    div().child(hint).into_any_element(),
                    &bring,
                ));
            let choice = ForkChoice {
                name: name_text,
                agent: picked,
                branch: branch_text,
                bring: bring.get(),
            };
            let (click, enter) = (on_fork.clone(), on_fork.clone());
            let (clicked, entered) = (choice.clone(), choice);
            let footer = vec![
                cancel_button("Cancel", &cancel_focus),
                (
                    confirm_focus.clone(),
                    button("dialog-confirm", "Fork session".into(), theme::PRIMARY)
                        .disabled(!usable)
                        .when(!usable, |this| this.cursor_default())
                        .on_click(move |_: &ClickEvent, window, cx| {
                            close(window, cx);
                            click(clicked.clone(), window, cx);
                        }),
                ),
            ];
            frame(
                dialog,
                Frame {
                    width: theme::DIALOG_WIDTH_WIDE,
                    level: Level::Info,
                    title: format!("Fork \u{201c}{title}\u{201d}").into(),
                    body: body.into_any_element(),
                    footer_left: None,
                    footer,
                },
                window,
            )
            .on_ok(move |_, window, cx| {
                if usable {
                    close(window, cx);
                    enter(entered.clone(), window, cx);
                }
                false
            })
        },
    );
}

/// Create Pull Request (`031` US2.2): the head, "into" and the base, the
/// title and body fields, Cancel and "Create pull request". The state lives
/// in `view`; Cancel and Escape close it and stop its draft.
pub fn pull_request(
    view: gpui_kit::Entity<crate::pull_request::PullRequest>,
    window: &mut Window,
    cx: &mut App,
) {
    let refresh = Rc::new(window.observe(&view, cx, |_, window, _| window.refresh()));
    let [cancel_focus, confirm_focus] = handles(cx);
    let title_field = view.read(cx).title.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let _keep = refresh.clone();
        let pr = view.read(cx);
        let fonts = cx.global::<Fonts>();
        let mono = fonts.mono.clone();
        let base_label = if pr.form.base.is_empty() {
            "\u{2026}".to_owned()
        } else {
            pr.form.base.clone()
        };
        let top = div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .id("pr-head")
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(pr.form.head.clone())
                    .test_support(),
            )
            .child(div().text_color(color(theme::MUTED)).child("into"))
            .child({
                let view = view.clone();
                div()
                    .id("pr-base")
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_4))
                    .px(size(theme::SPACE_6))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .cursor_pointer()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(format!("{base_label} \u{25BE}"))
                    .on_click(move |_, _, cx| {
                        view.update(cx, |pr, cx| {
                            pr.choosing_base = !pr.choosing_base;
                            cx.notify();
                        })
                    })
                    .test_support()
            });
        let bases = pr.choosing_base.then(|| {
            div()
                .id("pr-bases")
                .flex()
                .flex_col()
                .max_h(size(theme::SPACE_10 * 16.))
                .overflow_y_scroll()
                .border_1()
                .border_color(color(theme::BORDER))
                .rounded(size(theme::RADIUS_BUTTON))
                .children(pr.form.bases.iter().map(|base| {
                    let (view, pick) = (view.clone(), base.clone());
                    div()
                        .id(SharedString::from(format!("pr-base-{base}")))
                        .px(size(theme::SPACE_8))
                        .py(size(theme::SPACE_4))
                        .cursor_pointer()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .hover(|s| s.bg(color(theme::ELEVATED)))
                        .when(*base == pr.form.base, |this| {
                            this.text_color(color(theme::FOREGROUND_BRIGHT))
                        })
                        .child(base.clone())
                        .on_click(move |_, window, cx| {
                            view.update(cx, |pr, cx| pr.change_base(&pick, window, cx))
                        })
                        .test_support()
                }))
        });
        let note = pr.note.clone().map(|note| {
            div()
                .id("pr-note")
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::SUBTLE))
                .child(note)
                .test_support()
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .child(top)
            .children(bases)
            .children(note)
            .child(Input::new(&pr.title).id("pr-title"))
            .child(div().id("pr-body").child(Textarea::new(&pr.body)));
        let can_create = pr.can_create(cx);
        let (cancel_view, create_view) = (view.clone(), view.clone());
        let footer = vec![
            (
                cancel_focus.clone(),
                button("dialog-cancel", "Cancel".into(), theme::ELEVATED)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .border_color(color(theme::BORDER_STRONG))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        cancel_view.update(cx, |pr, cx| pr.close(cx));
                        close(window, cx);
                    }),
            ),
            (
                confirm_focus.clone(),
                button(
                    "dialog-confirm",
                    "Create pull request".into(),
                    theme::PRIMARY,
                )
                .disabled(!can_create)
                .when(!can_create, |this| this.cursor_default())
                .on_click(move |_: &ClickEvent, window, cx| {
                    let made = create_view.update(cx, |pr, cx| pr.create(cx));
                    if let Err(reason) = made {
                        failure(
                            Failure {
                                title: "Cannot create the pull request".into(),
                                message: reason.into(),
                                details: SharedString::default(),
                                next: None,
                            },
                            window,
                            cx,
                        );
                    }
                }),
            ),
        ];
        let escape_view = view.clone();
        frame(
            dialog,
            Frame {
                width: theme::DIALOG_WIDTH_WIDE,
                level: Level::Info,
                title: "Create pull request".into(),
                body: body.into_any_element(),
                footer_left: None,
                footer,
            },
            window,
        )
        // Escape stops the draft; Enter in the title does not create.
        .on_close(move |_, window, cx| {
            escape_view.update(cx, |pr, cx| pr.close(cx));
            closed(window, cx);
        })
        .on_ok(|_, _, _| false)
    });
    title_field.update(cx, |title, cx| title.focus(window, cx));
}

#[derive(Clone, Copy)]
pub(crate) enum Level {
    Info,
    Confirm,
    Warning,
    Destructive,
    Error,
    Permission,
    /// About the agent's plan (`069`).
    Plan,
}

/// What `frame` lays out.
pub(crate) struct Frame {
    pub width: f32,
    pub level: Level,
    pub title: SharedString,
    pub body: AnyElement,
    /// What sits apart on the left of the footer: a check box, "Don't
    /// save", "Open session".
    pub footer_left: Option<AnyElement>,
    /// The buttons on the right, each with the focus handle its ring follows.
    pub footer: Vec<(FocusHandle, Button)>,
}

/// Opens a dialog with the focus on its default button.
fn open(
    default: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
) {
    window.open_dialog(cx, build);
    default.focus(window, cx);
}

/// Closes the dialog on top, for a dialog whose work ends elsewhere.
pub(crate) fn close_top(window: &mut Window, cx: &mut App) {
    close(window, cx);
}

/// Closes the dialog on top and lets what waited for it go on.
fn close(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
    closed(window, cx);
}

/// After a dialog closed: a permission request that waited for it may open
/// its own (`013` FR-008c).
pub(crate) fn closed(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    window.defer(cx, move |window, cx| {
        let shell = crate::windows::Windows::shells(cx)
            .into_iter()
            .find(|(open, _)| *open == handle);
        if let Some((_, shell)) = shell {
            shell.update(cx, |shell, cx| shell.next_permission(window, cx));
        }
    });
}

pub(crate) fn handles<const N: usize>(cx: &mut App) -> [FocusHandle; N] {
    std::array::from_fn(|_| cx.focus_handle())
}

/// A dialog's sentence with names in the code font: `before`, the names,
/// then `after`. One text, so it wraps as a sentence does.
fn named_text(before: &str, names: &[SharedString], after: &str, cx: &App) -> StyledText {
    let fonts = cx.global::<Fonts>();
    let named = names.join(" ");
    // A space after the names, unless there are none or punctuation follows.
    let joint = if named.is_empty() || after.starts_with([' ', '.', ',']) {
        ""
    } else {
        " "
    };
    let run = |len, family: &SharedString, token| TextRun {
        len,
        font: font(family.clone()),
        color: color(token).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = [
        run(before.len(), &fonts.ui, theme::FOREGROUND),
        run(named.len(), &fonts.mono, theme::FOREGROUND_BRIGHT),
        run(joint.len() + after.len(), &fonts.ui, theme::FOREGROUND),
    ];
    StyledText::new(format!("{before}{named}{joint}{after}"))
        .with_runs(runs.into_iter().filter(|run| run.len > 0).collect())
}

/// "Don't ask again", for the left of a footer; `flag` holds its state.
fn check_box(flag: &Rc<Cell<bool>>, focus: &FocusHandle) -> AnyElement {
    let checked = flag.get();
    let flag = flag.clone();
    div()
        .id("dialog-dont-ask")
        .track_focus(focus)
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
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
                    theme::SUBTLE
                }))
                .bg(color(if checked {
                    theme::fill(theme::PRIMARY)
                } else {
                    theme::SUNKEN
                }))
                .when(checked, |this| {
                    this.child(codicon(Codicon::Check, theme::SPACE_10, theme::ON_FILL))
                }),
        )
        .child("Don\u{2019}t ask again")
        // Focusable, so Space ticks it as a click does.
        .on_click(move |_, window, _| {
            flag.set(!flag.get());
            window.refresh();
        })
        .test_support()
        .into_any_element()
}

pub(crate) fn frame(dialog: Dialog, frame: Frame, window: &Window) -> Dialog {
    let Frame {
        width,
        level,
        title,
        body,
        footer_left,
        footer,
    } = frame;
    // No "Don't ask again" where work is lost (`013` FR-006).
    debug_assert!(!(matches!(level, Level::Destructive) && footer_left.is_some()));
    // One shape per level: color is never the only signal.
    let glyph = match level {
        Level::Info => Codicon::Info,
        Level::Confirm => Codicon::Question,
        Level::Warning => Codicon::Warning,
        Level::Destructive => Codicon::Warning,
        Level::Error => Codicon::Error,
        Level::Permission => Codicon::Terminal,
        Level::Plan => Codicon::Checklist,
    };
    let (badge, tint) = match level {
        Level::Info | Level::Confirm => (theme::PRIMARY_TINT, theme::PRIMARY),
        Level::Warning => (theme::WARNING_TINT, theme::WARNING),
        Level::Destructive | Level::Error => (theme::REMOVED_BACKGROUND, theme::DANGER),
        Level::Permission | Level::Plan => (theme::APPROVAL_BACKGROUND, theme::AGENT),
    };
    let outline = match level {
        Level::Permission | Level::Plan => theme::APPROVAL_BORDER,
        _ => theme::BORDER_STRONG,
    };
    dialog
        .w(size(width))
        .p_0()
        .close_button(false)
        .bg(color(theme::PANEL))
        .border_color(color(outline))
        .rounded(size(theme::RADIUS_DIALOG))
        // Escape, and Enter where it only closes, end here.
        .on_close(|_, window, cx| closed(window, cx))
        .child(
            // The library's `dialog` is the whole layer; this is the box.
            div()
                .id("dialog-box")
                .flex()
                .flex_col()
                .text_size(theme::text(theme::TEXT_BASE))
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
                                .child(codicon(glyph, theme::DIALOG_ICON_GLYPH, tint)),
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
                                        .text_size(theme::text(theme::TEXT_DIALOG_TITLE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(color(theme::FOREGROUND_BRIGHT))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .line_height(theme::line(
                                            theme::DIALOG_LINE_HEIGHT,
                                            theme::TEXT_BASE,
                                        ))
                                        .child(body),
                                ),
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
                        .children(footer_left)
                        .child(div().flex_1())
                        .children(footer.into_iter().map(|button| ringed(button, window))),
                )
                .test_support(),
        )
}

/// A footer button with the focus ring of the design around it while it
/// has the focus: 2 px of `primary`, 2 px away, taking no room.
fn ringed((focus, button): (FocusHandle, Button), window: &Window) -> AnyElement {
    let focused = focus.is_focused(window);
    let away = size(-2. * theme::FOCUS_RING);
    div()
        .relative()
        .flex_shrink_0()
        .child(button.track_focus(&focus).focus_ring(false))
        .when(focused, |this| {
            this.child(
                div()
                    .id("dialog-ring")
                    .absolute()
                    .top(away)
                    .left(away)
                    .right(away)
                    .bottom(away)
                    .rounded(size(theme::RADIUS_BUTTON + 2. * theme::FOCUS_RING))
                    .border_2()
                    .border_color(color(theme::PRIMARY))
                    .test_support(),
            )
        })
        .into_any_element()
}

/// The neutral button that closes the dialog and does nothing else.
fn cancel_button(label: &'static str, focus: &FocusHandle) -> (FocusHandle, Button) {
    (
        focus.clone(),
        button("dialog-cancel", label.into(), theme::ELEVATED)
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
            .on_click(|_: &ClickEvent, window, cx| close(window, cx)),
    )
}

pub(crate) fn button(id: &'static str, label: SharedString, fill: u32) -> Button {
    Button::new(id)
        .label(label)
        .cursor_pointer()
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::fill(fill)))
        .bg(color(theme::fill(fill)))
        .text_color(color(theme::ON_FILL))
        .text_size(theme::text(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle, px};

    use super::*;
    use crate::git_panel::tests::{click, present, with};

    fn window(cx: &mut TestAppContext) -> WindowHandle<Root> {
        crate::tests::open(cx, 1440., 900.).0
    }

    fn show(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        f: impl FnOnce(&mut Window, &mut App),
    ) {
        with(cx, window, f);
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, window: WindowHandle<Root>, key: &'static str) {
        with(cx, window, |w, cx| w.press(key, cx));
        cx.run_until_parked();
    }

    /// A callback that counts its runs.
    fn counter() -> (Rc<Cell<u32>>, Action) {
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        (count, Rc::new(move |_, _| seen.set(seen.get() + 1)))
    }

    /// Whether the focus ring is around the button `id`.
    fn ring_on(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &'static str) -> bool {
        with(cx, window, |w, _| {
            let (Some(ring), Some(button)) = (w.try_find("dialog-ring"), w.try_find(id)) else {
                return false;
            };
            ring.bounds().contains(&button.bounds().center())
        })
    }

    fn sample_destructive(on_confirm: Action, typed: Option<&'static str>) -> Destructive {
        Destructive {
            title: "Discard changes in 3 files?".into(),
            names: vec!["orders.rs".into()],
            consequence: " go back to the last commit.".into(),
            confirm: "Discard 3 files".into(),
            on_confirm,
            typed: typed.map(Into::into),
        }
    }

    fn sample_failure(next: Option<Action>) -> Failure {
        Failure {
            title: "Push failed".into(),
            message: "Pull first, then push again.".into(),
            details: "! [rejected]  agent/refund -> agent/refund\nhint: Updates were rejected"
                .into(),
            next: next.map(|action| ("Pull and retry".into(), action)),
        }
    }

    #[test]
    fn what_runs_is_told_with_its_numbers() {
        let line = |agents, working, tasks, terminals| {
            running_lines(Running {
                agents,
                working,
                tasks,
                terminals,
            })
        };
        assert_eq!(line(0, 0, 0, 0), "");
        assert_eq!(
            line(2, 1, 0, 1),
            "2 agent sessions are running and will be stopped. 1 terminal has a running program."
        );
        assert_eq!(line(1, 0, 1, 0), "1 background task runs and will stop.");
        assert_eq!(
            line(3, 0, 2, 0),
            "2 background tasks run. All of them will stop."
        );
        assert_eq!(
            line(1, 1, 1, 0),
            "1 session is working and 1 background task runs. Both will stop."
        );
        assert_eq!(
            line(4, 2, 3, 0),
            "2 sessions are working and 3 background tasks run. All of them will stop."
        );
    }

    #[gpui_kit::test]
    fn the_overlay_is_black_at_half(cx: &mut TestAppContext) {
        let window = window(cx);
        let overlay = with(cx, window, |_, cx| {
            use gpui_kit::component::ActiveTheme as _;
            cx.theme().overlay
        });
        assert_eq!(overlay, gpui_kit::hsla(0., 0., 0., 0.5));
    }

    #[gpui_kit::test]
    fn each_level_has_its_buttons_and_only_confirm_offers_dont_ask(cx: &mut TestAppContext) {
        let window = window(cx);
        let (_, action) = counter();
        show(cx, window, |w, cx| {
            info(
                Info {
                    title: "Claude Code was updated".into(),
                    lines: vec!["Version 2.4 is installed.".into()],
                    primary: ("Restart 2 sessions".into(), action),
                    later: Some("Later".into()),
                },
                w,
                cx,
            )
        });
        assert!(present(cx, window, "dialog"));
        assert!(present(cx, window, "dialog-cancel"));
        assert!(ring_on(cx, window, "dialog-confirm"));
        assert!(!present(cx, window, "dialog-dont-ask"));
        press(cx, window, "escape");
        assert!(!present(cx, window, "dialog-confirm"));

        for dont_ask in [true, false] {
            show(cx, window, move |w, cx| {
                confirm(
                    Confirm {
                        title: "Switch to main?".into(),
                        body: "Switching pauses the session.".into(),
                        confirm: "Pause and switch".into(),
                        dont_ask,
                        on_confirm: Rc::new(|_, _, _| {}),
                    },
                    w,
                    cx,
                )
            });
            assert_eq!(present(cx, window, "dialog-dont-ask"), dont_ask);
            press(cx, window, "escape");
        }

        let (_, action) = counter();
        show(cx, window, |w, cx| {
            destructive(sample_destructive(action, None), w, cx)
        });
        assert!(present(cx, window, "dialog-confirm"));
        assert!(!present(cx, window, "dialog-dont-ask"));
        assert!(ring_on(cx, window, "dialog-cancel"));
    }

    #[gpui_kit::test]
    fn confirm_reports_the_box_on_confirm_and_nothing_on_cancel(cx: &mut TestAppContext) {
        let window = window(cx);
        let seen: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let open = |cx: &mut TestAppContext, seen: Rc<Cell<Option<bool>>>| {
            show(cx, window, move |w, cx| {
                confirm(
                    Confirm {
                        title: "Quit Coris?".into(),
                        body: "Every window of Coris will close.".into(),
                        confirm: "Quit".into(),
                        dont_ask: true,
                        on_confirm: Rc::new(move |flag, _, _| seen.set(Some(flag))),
                    },
                    w,
                    cx,
                )
            });
        };
        open(cx, seen.clone());
        click(cx, window, "dialog-dont-ask");
        click(cx, window, "dialog-cancel");
        assert_eq!(seen.get(), None);

        open(cx, seen.clone());
        click(cx, window, "dialog-confirm");
        assert_eq!(seen.get(), Some(false));

        open(cx, seen.clone());
        click(cx, window, "dialog-dont-ask");
        press(cx, window, "enter");
        assert_eq!(seen.get(), Some(true));
        assert!(!present(cx, window, "dialog-confirm"));
    }

    #[gpui_kit::test]
    fn enter_runs_the_default_and_escape_cancels(cx: &mut TestAppContext) {
        let window = window(cx);
        // (opens the dialog, whether Enter runs its action)
        type Open = fn(Action, &mut Window, &mut App);
        let cases: [(&str, Open, bool); 6] = [
            (
                "info",
                |action, w, cx| {
                    info(
                        Info {
                            title: "Updated".into(),
                            lines: Vec::new(),
                            primary: ("Restart".into(), action),
                            later: Some("Later".into()),
                        },
                        w,
                        cx,
                    )
                },
                true,
            ),
            (
                "confirm",
                |action, w, cx| {
                    confirm(
                        Confirm {
                            title: "Switch?".into(),
                            body: "".into(),
                            confirm: "Pause and switch".into(),
                            dont_ask: false,
                            on_confirm: Rc::new(move |_, w, cx| action(w, cx)),
                        },
                        w,
                        cx,
                    )
                },
                true,
            ),
            (
                "warning",
                |action, w, cx| trust_git("infra".into(), action, w, cx),
                false,
            ),
            (
                "destructive",
                |action, w, cx| destructive(sample_destructive(action, None), w, cx),
                false,
            ),
            (
                "error",
                |action, w, cx| failure(sample_failure(Some(action)), w, cx),
                true,
            ),
            (
                "unsaved",
                |action, w, cx| {
                    save_changes(
                        SaveChanges {
                            title: "Save changes to orders.rs?".into(),
                            body: "They are lost if you close it without saving.".into(),
                            save: "Save".into(),
                            on_save: action,
                            on_discard: Rc::new(|_, _| panic!("not discarded")),
                        },
                        w,
                        cx,
                    )
                },
                true,
            ),
        ];
        for (name, open, enter_runs) in cases {
            let (count, action) = counter();
            show(cx, window, move |w, cx| open(action, w, cx));
            assert!(present(cx, window, "dialog"), "{name} opens");
            press(cx, window, "enter");
            assert!(
                !present(cx, window, "dialog-cancel"),
                "{name}: Enter closes"
            );
            assert_eq!(count.get(), u32::from(enter_runs), "{name}: Enter");

            let (count, action) = counter();
            show(cx, window, move |w, cx| open(action, w, cx));
            press(cx, window, "escape");
            assert!(
                !present(cx, window, "dialog-cancel"),
                "{name}: Escape closes"
            );
            assert_eq!(count.get(), 0, "{name}: Escape runs nothing");
        }
        // An error with no next step: Enter closes it.
        show(cx, window, |w, cx| failure(sample_failure(None), w, cx));
        assert!(ring_on(cx, window, "dialog-cancel"));
        press(cx, window, "enter");
        assert!(!present(cx, window, "dialog-cancel"));
    }

    #[gpui_kit::test]
    fn tab_moves_the_ring_between_the_dialogs_own_buttons(cx: &mut TestAppContext) {
        let window = window(cx);
        let (count, action) = counter();
        show(cx, window, |w, cx| {
            destructive(sample_destructive(action, None), w, cx)
        });
        assert!(ring_on(cx, window, "dialog-cancel"));
        press(cx, window, "tab");
        assert!(ring_on(cx, window, "dialog-confirm"));
        press(cx, window, "tab");
        assert!(ring_on(cx, window, "dialog-cancel"), "Tab wraps inside");
        press(cx, window, "shift-tab");
        assert!(ring_on(cx, window, "dialog-confirm"));
        // Enter is the default's, wherever the focus is: Cancel.
        press(cx, window, "enter");
        assert_eq!(count.get(), 0);
        assert!(!present(cx, window, "dialog-confirm"));
    }

    /// `016` US3.7: with less motion a dialog and a toast are where they stay
    /// in their first frame, and a closed dialog is gone in the next.
    #[gpui_kit::test]
    fn nothing_slides_with_less_motion(cx: &mut TestAppContext) {
        let window = window(cx);
        cx.update(|cx| cx.set_reduce_motion(true));
        let (_, action) = counter();
        with(cx, window, |w, cx| {
            destructive(sample_destructive(action, None), w, cx);
            crate::toast::show(crate::toast::Toast::error("Push failed"), w, cx);
        });
        let places = |cx: &mut TestAppContext| {
            with(cx, window, |w, _| {
                ["dialog", "toasts"].map(|id| w.find(id).bounds())
            })
        };
        let first = places(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(places(cx), first);
        with(cx, window, |w, cx| w.click("dialog-cancel", cx));
        assert!(!present(cx, window, "dialog"));
    }

    #[gpui_kit::test]
    fn focus_returns_to_where_it_was(cx: &mut TestAppContext) {
        let window = window(cx);
        click(cx, window, "new-session");
        let before = with(cx, window, |w, cx| w.focused(cx));
        assert!(before.is_some());
        let (count, action) = counter();
        show(cx, window, |w, cx| {
            destructive(sample_destructive(action, None), w, cx)
        });
        assert_ne!(with(cx, window, |w, cx| w.focused(cx)), before);
        // Enter answers the dialog, not the field that had the focus.
        press(cx, window, "enter");
        assert_eq!(count.get(), 0);
        assert!(present(cx, window, "new-session-draft"));
        // The focus comes back when the dialog's exit transition ends.
        crate::agent_sessions::window_tests::wait_until(cx, "the focus to return", |cx| {
            with(cx, window, |w, cx| w.focused(cx)) == before
        });

        // The same through a button.
        let (_, action) = counter();
        show(cx, window, |w, cx| {
            destructive(sample_destructive(action, None), w, cx)
        });
        click(cx, window, "dialog-cancel");
        crate::agent_sessions::window_tests::wait_until(cx, "the focus to return", |cx| {
            with(cx, window, |w, cx| w.focused(cx)) == before
        });
    }

    #[gpui_kit::test]
    fn the_typed_confirmation_needs_the_exact_name(cx: &mut TestAppContext) {
        let window = window(cx);
        for (typed, works) in [
            ("", false),
            ("agent/Axum", false),
            ("agent/axum ", false),
            ("agent/axu", false),
            ("agent/axum", true),
        ] {
            let (count, action) = counter();
            show(cx, window, |w, cx| {
                destructive(sample_destructive(action, Some("agent/axum")), w, cx)
            });
            click(cx, window, "dialog-typed");
            with(cx, window, |w, cx| w.input(typed, cx));
            cx.run_until_parked();
            click(cx, window, "dialog-confirm");
            assert_eq!(count.get(), u32::from(works), "typed {typed:?}");
            if !works {
                press(cx, window, "escape");
            }
            assert!(!present(cx, window, "dialog-typed"));
        }
        // A matching name does not make Enter destroy: Cancel is the default.
        let (count, action) = counter();
        show(cx, window, |w, cx| {
            destructive(sample_destructive(action, Some("agent/axum")), w, cx)
        });
        click(cx, window, "dialog-typed");
        with(cx, window, |w, cx| w.input("agent/axum", cx));
        cx.run_until_parked();
        press(cx, window, "enter");
        assert_eq!(count.get(), 0);
        assert!(!present(cx, window, "dialog-typed"));
    }

    #[gpui_kit::test]
    fn error_details_widen_the_dialog_and_copy_the_output(cx: &mut TestAppContext) {
        let window = window(cx);
        show(cx, window, |w, cx| failure(sample_failure(None), w, cx));
        let width = |cx: &mut TestAppContext| {
            // The box, with its outline of 1 on each side.
            with(cx, window, |w, _| {
                w.find("dialog-box").bounds().size.width + px(2.)
            })
        };
        assert_eq!(width(cx), px(theme::DIALOG_WIDTH));
        click(cx, window, "dialog-details");
        assert_eq!(width(cx), px(theme::DIALOG_WIDTH_WIDE));
        assert!(present(cx, window, "dialog-output"));
        click(cx, window, "dialog-copy");
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(
            copied.as_deref(),
            Some("! [rejected]  agent/refund -> agent/refund\nhint: Updates were rejected")
        );
        click(cx, window, "dialog-details");
        assert_eq!(width(cx), px(theme::DIALOG_WIDTH));
    }

    #[gpui_kit::test]
    fn dont_save_discards_and_escape_does_neither(cx: &mut TestAppContext) {
        let window = window(cx);
        let open = |cx: &mut TestAppContext, save: Action, discard: Action| {
            show(cx, window, move |w, cx| {
                save_changes(
                    SaveChanges {
                        title: "Save changes to orders.rs?".into(),
                        body: "They are lost if you close it without saving.".into(),
                        save: "Save".into(),
                        on_save: save,
                        on_discard: discard,
                    },
                    w,
                    cx,
                )
            });
        };
        let ((saved, save), (discarded, discard)) = (counter(), counter());
        open(cx, save.clone(), discard.clone());
        assert!(ring_on(cx, window, "dialog-confirm"));
        click(cx, window, "dialog-discard");
        assert_eq!((saved.get(), discarded.get()), (0, 1));
        open(cx, save, discard);
        press(cx, window, "escape");
        assert_eq!((saved.get(), discarded.get()), (0, 1));
        assert!(!present(cx, window, "dialog-discard"));
    }
}
