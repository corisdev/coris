//! The two switches at the foot of the pull request's popover (`074` US5,
//! US7, US8; `PullRequest.dc.html` cards 5, 7, 10 to 12). What the row of
//! "Merge when ready" shows is decided in [`coris_git::github::merge`].

use std::path::Path;
use std::rc::Rc;

use coris_agent::{SessionId, SessionInfo};
use coris_git::github::merge::{Change, Row, UnderWay, row, waits_for, who_turned_off};
use coris_git::github::{CheckState, Impossible, Method, PullRequest, Trouble, Wait};
use gpui_kit::accesskit::Toggled;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, WeakEntity, Window, div,
};

use super::popover::{Open, action, trouble_action, trouble_words};
use super::{Shown, chip};
use crate::Shell;
use crate::chat::act;
use crate::dialog;
use crate::git_panel::BaseMerge;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// Where a switch is.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Place {
    on: bool,
    /// It can be pressed. It is reached with Tab either way, so that its
    /// reason is read (US7.11).
    works: bool,
}

/// Name and line, which wraps and is never cut (card 14), and what stands at
/// the end.
fn line(id: &'static str, name: &'static str, note: &str) -> Stateful<Div> {
    div()
        .id(id)
        .aria_label(format!("{name}. {note}"))
        .flex_shrink_0()
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_7))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(name),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(note.to_owned()),
                ),
        )
}

fn switch(id: &'static str, name: &str, note: &str, place: Place) -> Stateful<Div> {
    crate::general_view::switch(id.to_owned(), place.on)
        .role(Role::Switch)
        .aria_label(format!("{name}. {note}"))
        .aria_toggled(match place.on {
            true => Toggled::True,
            false => Toggled::False,
        })
        .tab_index(0)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(|s| s.border_color(color(theme::PRIMARY)))
        .when(place.works, |s| s.cursor_pointer())
        .when(!place.works, |s| s.opacity(theme::DIALOG_DISABLED_OPACITY))
}

/// What holds the merge, or what became of the switch: two lines and what
/// can be done.
fn below(
    id: impl Into<SharedString>,
    (icon, token): (Codicon, u32),
    title: String,
    note: String,
    help: Option<Stateful<Div>>,
) -> AnyElement {
    div()
        .id(id.into())
        .aria_label(format!("{title}. {note}"))
        .flex_shrink_0()
        .px(size(theme::SPACE_12))
        .pb(size(theme::SPACE_7))
        .flex()
        .items_start()
        .gap(size(theme::SPACE_10))
        .child(
            codicon(icon, theme::ICON_SIZE_SMALL, token)
                .flex_shrink_0()
                .mt(size(theme::SPACE_2)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(note),
                ),
        )
        .children(help.map(|h| h.test_support()))
        .test_support()
        .into_any_element()
}

/// Both rows, and what stands under them.
pub(super) fn switches(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    open: &Open,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let Some(row) = row(pr, shown.trouble.as_ref(), shown.under_way) else {
        return Vec::new();
    };
    let mut rows = vec![fixing_row(info, shown, pr, open, shell, cx)];
    rows.extend(merge_rows(info, shown, pr, row, open, shell, cx));
    let fixing = super::fixing::session_of(pr, cx).is_some();
    if fixing && pr.merge.on.is_some() {
        let says = "Both are on: the agent\u{2019}s fix can be merged without you looking at it.";
        rows.push(
            div()
                .id("pr-both-on")
                .aria_label(says)
                .flex_shrink_0()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_7))
                .flex()
                .items_start()
                .gap(size(theme::SPACE_10))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::WARNING))
                .child(
                    codicon(Codicon::Warning, theme::ICON_SIZE_SMALL, theme::WARNING)
                        .flex_shrink_0()
                        .mt(size(theme::SPACE_2)),
                )
                .child(div().min_w_0().child(says))
                .test_support()
                .into_any_element(),
        );
    }
    rows
}

const FIX: &str = "Fix failing checks";
const MERGE: &str = "Merge when ready";

fn fixing_row(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    open: &Open,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> AnyElement {
    let on = open.agents.read(cx).session(&info.id);
    let on = on
        .and_then(|s| s.fixing.as_ref())
        .filter(|on| on.rules.is_for(pr));
    let other = on.is_none() && super::fixing::session_of(pr, cx).is_some();
    let note = match on {
        Some(on) => on.text(),
        None if other => "On in another session of this branch".into(),
        None => "Off for every new pull request. Each try uses your plan".to_owned(),
    };
    let place = Place {
        on: on.is_some(),
        works: !other,
    };
    let merges = pr.merge.on.is_some() || shown.under_way == Some(UnderWay::TurningOn);
    let (id, of) = (info.id.clone(), pr.clone());
    let press = act(shell, move |this, window, cx| match place {
        Place { works: false, .. } => {}
        Place { on: true, .. } => this.turn_off_fixing(&id, cx),
        _ if merges => this.ask_fixing(&id, &of, window, cx),
        _ => this.turn_on_fixing(&id, &of, cx),
    });
    let tip = "Sends the end of the log of a failed check to the agent by itself, without you \
               reading it first, and asks it to push a fix. Up to 3 times. Edits, commands and \
               the push ask as the session\u{2019}s mode says.";
    line("pr-fixing", FIX, &note)
        .child(
            switch("pr-fixing-switch", FIX, &note, place)
                .on_click(press)
                .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

fn method_word(method: Method) -> &'static str {
    match method {
        Method::Squash => "squash",
        Method::Merge => "merge commit",
        Method::Rebase => "rebase",
    }
}

/// "On · squash · by reviewer-a · waits for 1 approval".
fn on_text(pr: &PullRequest, waits: &[Wait]) -> String {
    let mut parts = vec!["On".to_owned()];
    if let Some(auto) = &pr.merge.on {
        if !pr.merge.queue {
            parts.push(method_word(auto.method).into());
        }
        if let Some(by) = auto.by.as_ref().filter(|_| !auto.by_you) {
            parts.push(format!("by {by}"));
        }
    }
    let waits = waits_for(waits, &pr.base);
    if !waits.is_empty() {
        parts.push(format!("waits for {waits}"));
    }
    parts.join(" \u{b7} ")
}

/// "Merge when ready is on · waits for 2 checks": first in the popover, as
/// the switch can be scrolled out of sight.
pub(super) fn on_line(pr: &PullRequest) -> Option<String> {
    pr.merge.on.as_ref()?;
    let waits = waits_for(&pr.merge.waits, &pr.base);
    Some(match waits.as_str() {
        "" => format!("{MERGE} is on"),
        waits => format!("{MERGE} is on \u{b7} waits for {waits}"),
    })
}

fn open_page(id: &'static str, label: &str, url: String) -> Option<Stateful<Div>> {
    // The address is GitHub's word: only a web page is opened.
    url.starts_with("https://")
        .then(|| action(id, label).on_click(move |_, _, cx| cx.open_url(&url)))
}

/// Why there is nothing to switch on, and what helps.
fn reason(why: Impossible, pr: &PullRequest) -> (&'static str, Option<Stateful<Div>>) {
    let settings = format!("https://{}/{}/settings", pr.host, pr.repo);
    match why {
        Impossible::Draft => (
            "This is a draft. Mark it ready for review on GitHub first.",
            open_page("pr-merge-help", "Open on GitHub", pr.url.clone()),
        ),
        Impossible::NoAccess => (
            "You can\u{2019}t merge in this repository. Ask someone with write access.",
            None,
        ),
        Impossible::OffInRepository => (
            "Auto-merge is off in this repository. Someone who manages it can allow it.",
            open_page("pr-merge-help", "Open settings", settings),
        ),
        Impossible::Other => ("GitHub does not allow it for this pull request.", None),
    }
}

fn merge_rows(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    row: Row,
    open: &Open,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let id = &info.id;
    let ask = || {
        let (id, pr) = (id.clone(), pr.clone());
        act(shell, move |this, window, cx| {
            this.ask_merge(&id, &pr, window, cx)
        })
    };
    let dimmed = |note: &str, on: bool| {
        let place = Place { on, works: false };
        line("pr-merge", MERGE, note)
            .child(switch("pr-merge-switch", MERGE, note, place).test_support())
    };
    let mut under = Vec::new();
    let line = match &row {
        Row::Queued => {
            let note = format!("In the merge queue of {}", pr.base);
            line("pr-merge", MERGE, &note).children(
                open_page("pr-merge-help", "Open on GitHub", pr.url.clone())
                    .map(|h| h.test_support()),
            )
        }
        Row::UnderWay(UnderWay::TurningOn) => dimmed("Turning on\u{2026}", false),
        Row::UnderWay(UnderWay::TurningOff) => dimmed("Turning off\u{2026}", true),
        Row::UnderWay(UnderWay::Merging) => line("pr-merge", MERGE, "Merging\u{2026}"),
        Row::On { waits, .. } => {
            under = holds(info, pr, waits, open, shell, cx);
            let note = on_text(pr, waits);
            let place = Place {
                on: true,
                works: true,
            };
            let (root, off) = (info.workdir.dir().to_path_buf(), Change::turn_off(pr));
            line("pr-merge", MERGE, &note).child(
                switch("pr-merge-switch", MERGE, &note, place)
                    // Turning it off asks nothing (US7.9).
                    .on_click(act(shell, move |_, _, cx| {
                        let (root, off) = (root.clone(), off.clone());
                        cx.defer(move |cx| super::change(&root, off, cx));
                    }))
                    .test_support(),
            )
        }
        Row::Trouble(trouble) => {
            let note = match trouble {
                Trouble::Offline => format!("Offline. {}.", chip::last_read(pr)),
                _ => {
                    let (title, note) = trouble_words(trouble, Some(pr));
                    format!("{title}. {note}.")
                }
            };
            dimmed(&note, false)
                .children(trouble_action("pr-merge-help", trouble, shell).map(|h| h.test_support()))
        }
        Row::Impossible(why) => {
            let (note, help) = reason(*why, pr);
            dimmed(note, false).children(help.map(|h| h.test_support()))
        }
        Row::Unknown => dimmed(
            "GitHub is still working out whether it can be merged",
            false,
        ),
        Row::Ready => line("pr-merge", MERGE, "Ready \u{b7} nothing left to wait for").child(
            crate::mcp_popover::button("pr-merge-now".into(), "Merge Now\u{2026}", false)
                .role(Role::Button)
                .tab_index(0)
                .flex_shrink_0()
                .focus_visible(|b| b.border_color(color(theme::PRIMARY)))
                .on_click(ask())
                .test_support(),
        ),
        Row::Off => {
            let note = "Off \u{b7} GitHub merges it once checks and review pass";
            let place = Place {
                on: false,
                works: true,
            };
            line("pr-merge", MERGE, note).child(
                switch("pr-merge-switch", MERGE, note, place)
                    .on_click(ask())
                    .test_support(),
            )
        }
    };
    if let Some((what, why)) = &shown.refused {
        let title = match what {
            UnderWay::TurningOn => "Could not turn it on",
            UnderWay::TurningOff => "Could not turn it off",
            UnderWay::Merging => "Could not merge it",
        };
        let again = action("pr-merge-again", "Try again");
        let again = match (&row, what) {
            (Row::On { .. }, UnderWay::TurningOff) => {
                let (root, off) = (info.workdir.dir().to_path_buf(), Change::turn_off(pr));
                Some(again.on_click(act(shell, move |_, _, cx| {
                    let (root, off) = (root.clone(), off.clone());
                    cx.defer(move |cx| super::change(&root, off, cx));
                })))
            }
            // The question comes again, with what is now.
            (Row::Off | Row::Ready, _) => Some(again.on_click(ask())),
            _ => None,
        };
        under.push(below(
            "pr-merge-refused",
            (Codicon::Error, theme::DANGER),
            title.into(),
            format!("\u{201c}{why}\u{201d} Nothing was changed"),
            again,
        ));
    } else if matches!(row, Row::Off | Row::Ready)
        && let Some(why) = who_turned_off(pr)
    {
        let by_github = pr
            .merge
            .turned_off
            .as_ref()
            .is_some_and(|o| o.by.is_none() && !o.by_you);
        let (icon, title) = match by_github {
            true => ((Codicon::Info, theme::WARNING), "GitHub turned it off"),
            false => ((Codicon::CircleSlash, theme::MUTED), "Turned off"),
        };
        let again = (by_github && row == Row::Off)
            .then(|| action("pr-merge-on-again", "Turn on\u{2026}").on_click(ask()));
        under.push(below("pr-merge-went-off", icon, title.into(), why, again));
    }
    let mut rows = vec![line.test_support().into_any_element()];
    rows.append(&mut under);
    rows
}

/// What holds the merge while the switch stays on (US7.8).
fn holds(
    info: &SessionInfo,
    pr: &PullRequest,
    waits: &[Wait],
    open: &Open,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let id = &info.id;
    let mut rows = Vec::new();
    for (i, wait) in waits.iter().enumerate() {
        let key = format!("pr-hold-{i}");
        let (icon, title, note, help) = match wait {
            Wait::Check(name, CheckState::Failed) => {
                let check = pr.checks.iter().find(|c| c.name == *name);
                let add = check.map(|check| {
                    let (id, pr, check) = (id.clone(), pr.clone(), check.clone());
                    action(format!("{key}-help"), "Add to message")
                        .on_click(act(shell, move |this, window, cx| {
                            this.add_check(&id, &pr, &check, window, cx)
                        }))
                });
                (
                    (Codicon::Error, theme::DANGER),
                    format!("On \u{b7} {name} failed"),
                    "Stays on. Merges once the check passes",
                    add,
                )
            }
            Wait::Conflict => {
                let root = open.root.as_deref();
                let merge = root.and_then(|root| open.git.read(cx).base_merge(root));
                let (note, works) = match merge {
                    _ if info.state.is_live_turn() => (
                        "Stays on. The merge editor opens once the agent is done",
                        false,
                    ),
                    Some(BaseMerge::Changed) => (
                        "Stays on. Commit or stash your changes to resolve them here",
                        false,
                    ),
                    Some(_) => ("Stays on. Merges once they are resolved", true),
                    None => ("Stays on. Merges once they are resolved", false),
                };
                let title = format!("On \u{b7} conflicts with {}", pr.base);
                let (id, pr) = (id.clone(), pr.clone());
                let help = works.then(|| {
                    action(format!("{key}-help"), "Open Merge Editor")
                        .on_click(act(shell, move |this, window, cx| {
                            this.open_merge_editor(&id, &pr, window, cx)
                        }))
                });
                ((Codicon::Warning, theme::WARNING), title, note, help)
            }
            Wait::Changes => {
                let id = id.clone();
                let show = action(format!("{key}-help"), "Show")
                    .aria_label("Show the comments")
                    .on_click(act(shell, move |this, window, cx| {
                        this.show_comments(&id, window, cx)
                    }));
                (
                    (Codicon::CommentUnresolved, theme::AGENT),
                    "On \u{b7} changes requested".into(),
                    "Stays on. Merges once the review is approving",
                    Some(show),
                )
            }
            _ => continue,
        };
        rows.push(below(key, icon, title, note.into(), help));
    }
    rows
}

impl Shell {
    /// "Open Merge Editor": conflicts that are there open at once; else it
    /// asks before the base is merged into the branch (US7.8).
    fn open_merge_editor(
        &mut self,
        id: &SessionId,
        pr: &PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.agents.read(cx).session(id) else {
            return;
        };
        let dir = session.info.workdir.dir().to_path_buf();
        let Ok(root) = std::fs::canonicalize(&dir) else {
            return;
        };
        self.close_pull(id, window, cx);
        if self.git.update(cx, |git, cx| git.open_conflicts(&root, cx)) {
            return;
        }
        let Some(remote) = coris_git::github::base_remote(&root, pr) else {
            return crate::toast::show(
                crate::toast::Toast::note(format!("No remote here holds {}", pr.base)).detail(
                    format!("Add {} as a remote to merge it into the branch.", pr.repo),
                ),
                window,
                cx,
            );
        };
        let (git, base) = (self.git.clone(), pr.base.clone());
        dialog::warning(
            format!("Merge {} into {}?", pr.base, pr.head.branch).into(),
            Vec::new(),
            merge_text(&pr.base, &remote, &dir).into(),
            "Merge",
            Rc::new(move |window, cx| {
                let (remote, base) = (remote.clone(), base.clone());
                git.update(cx, |git, cx| {
                    git.merge_base(&root, remote, base, window, cx)
                });
            }),
            window,
            cx,
        );
    }
}

fn merge_text(base: &str, remote: &str, dir: &Path) -> String {
    format!(
        "Coris fetches {base} from {remote} and merges it in {}. The conflicts stay there, and \
         the merge editor opens. Nothing is pushed.",
        dir.display()
    )
}
