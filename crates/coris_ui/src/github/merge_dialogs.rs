//! The two dialogs before Coris changes anything on GitHub (`074` US7, US8;
//! `PullRequest.dc.html` cards 8, 9 and 12). What they ask, and whether a
//! press still means what was shown, is decided in
//! [`coris_git::github::merge`]; the pull request is read again at the
//! press.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use coris_agent::SessionId;
use coris_git::github::merge::{Kind, Press, Question, ask};
use coris_git::github::{Check, CheckState, Decision, PullRequest, Trouble, Wait};
use gpui_kit::accesskit::Toggled;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::{Dialog, DialogId};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, div,
};

use super::github;
use crate::Shell;
use crate::dialog::{self, Frame, Level, PERMISSION_ENTER_DELAY};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// The dialog that is open for a pull request, and its window: there is one
/// for all windows.
pub(super) struct Asking {
    window: AnyWindowHandle,
    dialog: WeakEntity<MergeDialog>,
}

pub(crate) struct MergeDialog {
    question: Question,
    root: PathBuf,
    /// Nothing is decided right after it opened or changed.
    since: Instant,
    /// The pull request is read again.
    checking: bool,
    /// Why that did not work.
    trouble: Option<String>,
    closed: bool,
    id: Option<DialogId>,
    cancel: FocusHandle,
    confirm: FocusHandle,
    method: FocusHandle,
}

impl Shell {
    /// Asks before the pull request of `id` is merged, now or once it is
    /// ready. Nothing has changed on GitHub yet (US7.2).
    pub(super) fn ask_merge(
        &mut self,
        id: &SessionId,
        pr: &PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.agents.read(cx).session(id) else {
            return;
        };
        let root = session.info.workdir.dir().to_path_buf();
        let fixing = super::fixing::session_of(pr, cx).is_some();
        let Some(question) = ask(pr, fixing) else {
            return;
        };
        let asking = github(cx).and_then(|g| g.asking.get(&pr.id));
        if let Some((other, dialog)) = asking.map(|a| (a.window, a.dialog.clone()))
            && dialog.upgrade().is_some_and(|d| !d.read(cx).closed)
        {
            cx.defer(move |cx| {
                other
                    .update(cx, |_, window, _| window.activate_window())
                    .ok();
            });
            return;
        }
        let [cancel, confirm] = dialog::handles(cx);
        let view = cx.new(|cx| MergeDialog {
            question,
            root,
            since: cx.background_executor().now(),
            checking: false,
            trouble: None,
            closed: false,
            id: None,
            cancel: cancel.clone(),
            confirm,
            method: cx.focus_handle(),
        });
        if let Some(github) = github(cx) {
            let asking = Asking {
                window: window.window_handle(),
                dialog: view.downgrade(),
            };
            github.asking.insert(pr.id.clone(), asking);
        }
        let refresh = Rc::new(window.observe(&view, cx, |_, window, _| window.refresh()));
        let drawn = view.clone();
        let opened = window.open_dialog(cx, move |dialog, window, cx| {
            let _keep = refresh.clone();
            draw(&drawn, dialog, window, cx)
        });
        view.update(cx, |view, _| view.id = Some(opened));
        cancel.focus(window, cx);
    }

    /// "Turn on Fix failing checks too?" (US8.1).
    pub(super) fn ask_fixing(
        &mut self,
        id: &SessionId,
        pr: &PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let (id, of) = (id.clone(), pr.clone());
        dialog::warning(
            "Turn on Fix failing checks too?".into(),
            Vec::new(),
            unseen(pr).into(),
            "Turn On",
            Rc::new(move |_, cx| {
                shell
                    .update(cx, |shell, cx| shell.turn_on_fixing(&id, &of, cx))
                    .ok();
            }),
            window,
            cx,
        );
    }
}

/// What both switches together mean.
fn unseen(pr: &PullRequest) -> String {
    format!(
        "The agent\u{2019}s fix can then be merged into {} without you looking at it.",
        pr.base
    )
}

/// Closes it; nothing was sent.
fn leave(view: &Entity<MergeDialog>, window: &mut Window, cx: &mut App) {
    let id = view.update(cx, |view, _| {
        view.closed = true;
        view.id
    });
    if let Some(id) = id {
        window.close_dialog_by_id(id, cx);
    }
    dialog::closed(window, cx);
}

/// The button: reads the pull request again, and sends the change only when
/// it still is what the dialog shows (US7.4).
fn press(view: &Entity<MergeDialog>, window: &mut Window, cx: &mut App) {
    let now = cx.background_executor().now();
    let (root, waits) = {
        let view = view.read(cx);
        let early = now.duration_since(view.since) < PERMISSION_ENTER_DELAY;
        (view.root.clone(), early || view.checking || view.closed)
    };
    if waits {
        return;
    }
    let read = super::fresh(&root, cx);
    view.update(cx, |view, cx| {
        (view.checking, view.trouble) = (read.is_some(), None);
        if read.is_none() {
            view.trouble = Some(super::words(&Trouble::NoGh));
        }
        cx.notify();
    });
    let Some(read) = read else {
        return;
    };
    let weak = view.downgrade();
    window
        .spawn(cx, async move |cx| {
            let fresh = read.await;
            // Cancel was pressed meanwhile: nothing is sent.
            let Some(view) = weak.upgrade() else {
                return;
            };
            cx.update(|window, cx| {
                if !view.read(cx).closed {
                    decide(&view, fresh, window, cx);
                }
            })
            .ok();
        })
        .detach();
}

fn decide(
    view: &Entity<MergeDialog>,
    fresh: Result<Option<PullRequest>, Trouble>,
    window: &mut Window,
    cx: &mut App,
) {
    let fresh = match fresh {
        Ok(fresh) => fresh,
        Err(why) => {
            return view.update(cx, |view, cx| {
                view.checking = false;
                view.trouble = Some(super::words(&why));
                cx.notify();
            });
        }
    };
    let fixing = fresh
        .as_ref()
        .and_then(|pr| super::fixing::session_of(pr, cx));
    let pressed = match &fresh {
        Some(pr) => view.read(cx).question.press(pr, fixing.is_some()),
        None => Press::Over,
    };
    let root = view.read(cx).root.clone();
    match pressed {
        Press::Go(change) => {
            leave(view, window, cx);
            super::change(&root, change, cx);
        }
        Press::Again(question) => {
            let cancel = view.update(cx, |view, cx| {
                view.question = *question;
                view.checking = false;
                view.since = cx.background_executor().now();
                cx.notify();
                view.cancel.clone()
            });
            cancel.focus(window, cx);
            super::check_now(&root, cx);
        }
        Press::Over => {
            leave(view, window, cx);
            super::check_now(&root, cx);
        }
    }
}

fn draw(view: &Entity<MergeDialog>, dialog: Dialog, window: &mut Window, cx: &mut App) -> Dialog {
    let state = view.read(cx);
    let question = &state.question;
    let pr = question.shown();
    let now = question.kind() == Kind::Now;
    let title = match now {
        true => format!("Merge #{} into {} now?", pr.number, pr.base),
        false => format!("Merge #{} once it is ready?", pr.number),
    };
    let label = match (state.checking, now, pr.merge.queue) {
        (true, ..) => "Checking\u{2026}",
        (_, false, _) => "Merge When Ready",
        (_, _, true) => "Add to Merge Queue",
        _ => "Merge Now",
    };
    let mut body = div().flex().flex_col().gap(size(theme::SPACE_10));
    if question.changed() {
        body = body.child(note(
            "merge-changed",
            Some((Codicon::Info, theme::PRIMARY)),
            "This has changed since you opened it.".into(),
        ));
    }
    if let Some(why) = &state.trouble {
        body = body.child(note(
            "merge-trouble",
            Some((Codicon::Error, theme::DANGER)),
            format!("{why}. Nothing was changed."),
        ));
    }
    body = match now {
        true => merge_now(body, question),
        false => body.child(what(pr, cx)),
    };
    body = body.children(method(view, state, window));
    if !now {
        body = body
            .child(waits(pr))
            .child(note(
                "merge-then",
                None,
                "GitHub then merges it by itself, also while Coris is closed. \
                 What is pushed until then goes in too."
                    .into(),
            ))
            .when(question.fixing(), |b| {
                let icon = Some((Codicon::Warning, theme::WARNING));
                b.child(note("merge-unseen", icon, unseen(pr)))
            });
    }
    let (cancel, confirm) = (state.cancel.clone(), state.confirm.clone());
    let [on_cancel, on_press, on_enter, on_close] = std::array::from_fn(|_| view.clone());
    let neutral = |button: Button| {
        button
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
    };
    let footer = vec![
        (
            cancel.clone(),
            neutral(dialog::button(
                "dialog-cancel",
                "Cancel".into(),
                theme::ELEVATED,
            ))
            .on_click(move |_: &ClickEvent, window, cx| leave(&on_cancel, window, cx)),
        ),
        (
            confirm.clone(),
            neutral(dialog::button(
                "dialog-confirm",
                label.into(),
                theme::ELEVATED,
            ))
            .on_click(move |_: &ClickEvent, window, cx| press(&on_press, window, cx)),
        ),
    ];
    dialog::frame(
        dialog,
        Frame {
            width: theme::DIALOG_WIDTH,
            level: Level::Warning,
            title: title.into(),
            body: body.into_any_element(),
            footer_left: None,
            footer,
        },
        window,
    )
    .on_close(move |_, window, cx| {
        on_close.update(cx, |view, _| view.closed = true);
        dialog::closed(window, cx);
    })
    // Enter presses what has the focus, never the merge by itself.
    .on_ok(move |_, window, cx| {
        if confirm.is_focused(window) {
            press(&on_enter, window, cx);
        } else if cancel.is_focused(window) {
            leave(&on_enter, window, cx);
        }
        false
    })
}

/// A line, with an icon where it warns.
fn note(id: &'static str, icon: Option<(Codicon, u32)>, text: String) -> AnyElement {
    div()
        .id(id)
        .aria_label(text.clone())
        .flex()
        .items_start()
        .gap(size(theme::SPACE_8))
        .children(icon.map(|(icon, token)| {
            codicon(icon, theme::ICON_SIZE_SMALL, token)
                .flex_shrink_0()
                .mt(size(theme::SPACE_2))
        }))
        .child(div().min_w_0().child(text))
        .test_support()
        .into_any_element()
}

/// The title, and which branch goes into which.
fn what(pr: &PullRequest, cx: &App) -> AnyElement {
    let mono = Fonts::mono(cx);
    let branch = |name: &str| {
        div()
            .min_w_0()
            .font_family(mono.clone())
            .text_size(theme::code(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(name.to_owned())
    };
    div()
        .id("merge-what")
        .aria_label(format!("{}. {} into {}", pr.title, pr.head.branch, pr.base))
        .child(
            div()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(pr.title.clone()),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_4))
                .child(branch(&pr.head.branch))
                .child("into")
                .child(branch(&pr.base)),
        )
        .test_support()
        .into_any_element()
}

/// Why nothing is waited for, and what GitHub does not wait for (US7.7).
fn merge_now(mut body: gpui_kit::Div, question: &Question) -> gpui_kit::Div {
    let pr = question.shown();
    let mut open = question.not_waited().peekable();
    if open.peek().is_none() {
        let passed = pr.count(CheckState::Passed) > 0;
        let approved = pr.review.decision == Decision::Approved;
        let why = match (passed, approved) {
            (true, true) => "Checks passed and it is approved, so GitHub does not wait.",
            (true, false) => "Checks passed, so GitHub does not wait.",
            (false, true) => "It is approved, so GitHub does not wait.",
            (false, false) => "Nothing is left to wait for.",
        };
        return body.child(note(
            "merge-why",
            None,
            format!("{why} This cannot be undone here."),
        ));
    }
    let does = |check: &Check| match check.state {
        CheckState::Failed if check.cancelled => "was cancelled",
        CheckState::Failed => "failed",
        CheckState::Running => "still runs",
        _ => "has not started",
    };
    for (i, check) in open.enumerate() {
        let text = format!(
            "{} {}. GitHub does not require it for {}, so it will not wait or stop.",
            check.name,
            does(check),
            pr.base
        );
        let icon = Some((Codicon::Warning, theme::WARNING));
        body = body.child(
            div()
                .id(SharedString::from(format!("merge-not-waited-{i}")))
                .aria_label(text.clone())
                .child(note("merge-not-waited", icon, text))
                .test_support(),
        );
    }
    body.child(note(
        "merge-why",
        None,
        "This cannot be undone here.".into(),
    ))
}

/// The methods to choose from with ← and →; one alone is a line of text, and
/// a merge queue chooses by itself (US7.3).
fn method(view: &Entity<MergeDialog>, state: &MergeDialog, window: &Window) -> Option<AnyElement> {
    let question = &state.question;
    if question.shown().merge.queue {
        return Some(note(
            "merge-method",
            None,
            "GitHub adds it to the merge queue, which chooses the method.".into(),
        ));
    }
    let methods = question.methods().to_vec();
    let chosen = question.method();
    let label = |text: String| div().text_color(color(theme::MUTED)).child(text);
    match methods.as_slice() {
        [] => return None,
        [one] => {
            return Some(note(
                "merge-method",
                None,
                format!("Method: {}", one.label()),
            ));
        }
        _ => {}
    }
    let at = methods.iter().position(|m| Some(*m) == chosen);
    let (keys, all) = (view.clone(), methods.clone());
    let segment = |i: usize| {
        let (method, active) = (methods[i], Some(i) == at);
        let view = view.clone();
        div()
            .id(SharedString::from(format!("merge-method-{i}")))
            .role(Role::RadioButton)
            .aria_label(method.label())
            .aria_toggled(match active {
                true => Toggled::True,
                false => Toggled::False,
            })
            .h(theme::room(theme::GENERAL_SEGMENT_HEIGHT, theme::TEXT_SM))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .text_size(theme::text(theme::TEXT_SM))
            .cursor_pointer()
            .when(i > 0, |s| {
                s.border_l_1().border_color(color(theme::BORDER_STRONG))
            })
            .when(active, |s| {
                s.bg(color(theme::SELECTED))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
            })
            .when(!active, |s| s.text_color(color(theme::MUTED)))
            .child(method.label())
            .on_click(move |_, _, cx| choose(&view, method, cx))
            .test_support()
    };
    let focused = state.method.is_focused(window);
    let group = div()
        .id("merge-method")
        .role(Role::RadioGroup)
        .aria_label("Method")
        .track_focus(&state.method.clone().tab_stop(true))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let by = match event.keystroke.key.as_str() {
                "left" => all.len() - 1,
                "right" => 1,
                _ => return,
            };
            cx.stop_propagation();
            choose(&keys, all[(at.unwrap_or(0) + by) % all.len()], cx);
        })
        .flex()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(match focused {
            true => theme::PRIMARY,
            false => theme::BORDER_STRONG,
        }))
        .overflow_hidden()
        .children((0..methods.len()).map(segment))
        .test_support();
    // Where room is short the choice goes under its label (card 14).
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(size(theme::SPACE_10))
            .child(label("Method".into()))
            .child(group)
            .into_any_element(),
    )
}

fn choose(view: &Entity<MergeDialog>, method: coris_git::github::Method, cx: &mut App) {
    view.update(cx, |view, cx| {
        if !view.checking {
            view.question.choose(method);
            cx.notify();
        }
    });
}

/// "GITHUB STILL WAITS FOR", one line for each kind.
fn waits(pr: &PullRequest) -> AnyElement {
    let base = &pr.base;
    let of = |state: CheckState| {
        let names = pr.merge.waits.iter().filter_map(move |w| match w {
            Wait::Check(name, now) if *now == state => Some(name.as_str()),
            _ => None,
        });
        names.collect::<Vec<_>>().join(", ")
    };
    let mut rows: Vec<(Codicon, u32, String)> = Vec::new();
    for (state, says, icon, token) in [
        (CheckState::Failed, "failed", Codicon::Error, theme::DANGER),
        (
            CheckState::Running,
            "running",
            Codicon::Loading,
            theme::WARNING,
        ),
        (
            CheckState::Waiting,
            "waiting to start",
            Codicon::CircleLarge,
            theme::MUTED,
        ),
    ] {
        let names = of(state);
        if !names.is_empty() {
            rows.push((icon, token, format!("{names} \u{b7} {says}")));
        }
    }
    let plural = |n: u64| if n == 1 { "" } else { "s" };
    rows.extend(pr.merge.waits.iter().filter_map(|wait| {
        Some(match wait {
            Wait::Check(..) => return None,
            Wait::Approvals(n) => {
                let text = format!("{n} approving review{}", plural(*n));
                (Codicon::CommentUnresolved, theme::AGENT, text)
            }
            Wait::Changes => (
                Codicon::CommentUnresolved,
                theme::AGENT,
                "The requested changes".into(),
            ),
            Wait::Conversations(n) => {
                let text = format!("{n} open comment{}", plural(*n as u64));
                (Codicon::CommentUnresolved, theme::AGENT, text)
            }
            Wait::Conflict => {
                let text = format!("Conflicts with {base}");
                (Codicon::Warning, theme::WARNING, text)
            }
            Wait::Behind => {
                let text = format!("An update from {base}");
                (Codicon::GitMerge, theme::MUTED, text)
            }
            Wait::Rules => {
                let text = format!("The rules of {base}");
                (Codicon::Info, theme::MUTED, text)
            }
        })
    }));
    let spoken: Vec<&str> = rows.iter().map(|(.., text)| text.as_str()).collect();
    let spoken = spoken.join("; ");
    div()
        .id("merge-waits")
        .aria_label(spoken)
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6))
        .child(
            div()
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::MUTED))
                .child("GITHUB STILL WAITS FOR"),
        )
        .children(rows.into_iter().map(|(icon, token, text)| {
            div()
                .flex()
                .items_start()
                .gap(size(theme::SPACE_8))
                .child(
                    codicon(icon, theme::ICON_SIZE_SMALL, token)
                        .flex_shrink_0()
                        .mt(size(theme::SPACE_2)),
                )
                .child(div().min_w_0().child(text))
        }))
        .test_support()
        .into_any_element()
}
