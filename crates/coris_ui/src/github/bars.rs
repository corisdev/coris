//! What stands over the message box about the branch's pull request
//! (`074` US4, US6, US7; `PullRequest.dc.html` cards 6, 10 and 13): that
//! GitHub turned "Merge when ready" off, that it is over, or what is missing
//! to see it. One at a time.

use std::rc::Rc;

use coris_agent::pull_request::SavedState;
use coris_agent::{SessionId, SessionInfo, SessionWorkdir};
use coris_git::github::merge::{ask, who_turned_off};
use coris_git::github::{PrState, PullRequest, Trouble};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, div,
};

use super::popover::{action, icon_button, lines, trouble_action, trouble_words};
use super::{GitHub, Shown};
use crate::Shell;
use crate::chat::act;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// The hint's name among those the user closed for good.
pub(crate) const HINT: &str = "github";

impl Shell {
    /// × on the hint: it is closed on this computer.
    fn close_github_hint(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.state.close_hint(HINT) {
            eprintln!("coris: could not save that the hint is closed: {e}");
        }
        cx.defer(|cx| {
            if cx.has_global::<GitHub>() {
                cx.global_mut::<GitHub>().hint_closed = true;
                cx.refresh_windows();
            }
        });
    }

    /// × on the bar of a pull request that is over.
    fn put_away(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(saved) = a.session_mut(id).and_then(|s| s.info.pull_request.as_mut()) {
                saved.put_away = Some(saved.state);
                a.mark_dirty(id);
                cx.notify();
            }
        });
    }

    /// × on the bar that GitHub turned "Merge when ready" off.
    fn forget_turned_off(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            let session = a.session_mut(id);
            if let Some(saved) = session.and_then(|s| s.info.pull_request.as_mut()) {
                saved.went_off = false;
                a.mark_dirty(id);
                cx.notify();
            }
        });
    }

    /// "Show": the commit graph on the session's branch.
    fn show_branch(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.agents.read(cx).session(id).map(|s| s.info.clone()) else {
            return;
        };
        let repos = &self.git.read(cx).repos;
        let repo = repos.iter().position(|r| r.folder == info.folder);
        self.show_graph(window, cx);
        if let Some(repo) = repo {
            let branch = info.workdir.branch().map(|b| vec![b.to_owned()]);
            self.graph_open_repo(repo, branch, cx);
        }
    }
}

/// The bar of `info`, if there is something to say.
pub(crate) fn bar(info: &SessionInfo, cx: &mut Context<Shell>) -> Option<AnyElement> {
    if info.done || info.read_only {
        return None;
    }
    let shown = super::shown(info.workdir.dir(), cx)?;
    let shell = cx.entity().downgrade();
    let bar = match &shown.pr {
        Some(pr) if !pr.is_open() => over(info, &shown, pr, &shell)?,
        Some(pr) => turned_off(info, pr, &shell)?,
        None => hint(shown.trouble.as_ref()?, &shell, cx)?,
    };
    Some(
        div()
            .w_full()
            .max_w(theme::chat_width())
            .px(size(theme::SPACE_24))
            .pb(size(theme::SPACE_8))
            .child(bar)
            .into_any_element(),
    )
}

fn card(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .py(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
}

fn row(icon: Codicon, token: u32, title: String, note: Option<String>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .child(codicon(icon, theme::ICON_SIZE_SMALL, token).flex_shrink_0())
        .child(lines(title, note))
}

/// GitHub, not a person, turned "Merge when ready" off (US7.10).
fn turned_off(
    info: &SessionInfo,
    pr: &Rc<PullRequest>,
    shell: &WeakEntity<Shell>,
) -> Option<AnyElement> {
    info.pull_request.as_ref().filter(|s| s.went_off)?;
    let why = who_turned_off(pr)?;
    let title = format!("GitHub turned off Merge when ready for #{}", pr.number);
    let (id, close, of) = (info.id.clone(), info.id.clone(), pr.clone());
    // Only where there is something to turn on: the popover says the rest.
    let on = ask(pr, false).map(|_| {
        action("pr-turned-off-on", "Turn on\u{2026}")
            .on_click(act(shell, move |this, window, cx| {
                this.ask_merge(&id, &of, window, cx)
            }))
            .test_support()
    });
    Some(
        card("pr-turned-off", format!("{title}. {why}"))
            .child(
                row(Codicon::Warning, theme::WARNING, title, Some(why))
                    .children(on)
                    .child(
                        icon_button("pr-turned-off-close", "Close", Codicon::Close)
                            .on_click(act(shell, move |this, _, cx| {
                                this.forget_turned_off(&close, cx)
                            }))
                            .test_support(),
                    ),
            )
            .test_support()
            .into_any_element(),
    )
}

fn over(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    shell: &WeakEntity<Shell>,
) -> Option<AnyElement> {
    let put_away = info.pull_request.as_ref().and_then(|s| s.put_away);
    if put_away == Some(SavedState::from(pr.state)) {
        return None;
    }
    let merged = pr.state == PrState::Merged;
    let title = match merged {
        true => format!("#{} was merged into {}", pr.number, pr.base),
        false => format!("#{} was closed without merging", pr.number),
    };
    let left = shown.left.filter(|n| merged && *n > 0);
    let worktree = matches!(&info.workdir, SessionWorkdir::Worktree { .. });
    let archive = worktree && merged && info.workdir.dir().is_dir();
    let (icon, token) = super::chip::state_icon(pr.state);
    let (close, open, show) = (info.id.clone(), info.id.clone(), info.id.clone());
    let first = row(
        icon,
        token,
        title.clone(),
        (archive && left.is_none()).then(|| "Its worktree can go".into()),
    )
    .when(archive, |r| {
        r.child(
            crate::mcp_popover::button("pr-archive".into(), "Archive\u{2026}", false)
                .role(Role::Button)
                .tab_index(0)
                .flex_shrink_0()
                .on_click(act(shell, move |this, window, cx| {
                    this.archive_session(&open, window, cx)
                }))
                .test_support(),
        )
    })
    .child(
        icon_button("pr-bar-close", "Close", Codicon::Close)
            .on_click(act(shell, move |this, _, cx| this.put_away(&close, cx)))
            .test_support(),
    );
    let left = left.map(|n| {
        let title = match n {
            1 => "1 commit is only here".to_owned(),
            n => format!("{n} commits are only here"),
        };
        let note = format!(
            "Pushed after the merge, or not pushed. {} not in {}",
            if n == 1 { "It is" } else { "They are" },
            pr.base
        );
        row(Codicon::Info, theme::PRIMARY, title.clone(), Some(note))
            .id("pr-left-over")
            .aria_label(title)
            .child(
                action("pr-left-show", "Show")
                    .on_click(act(shell, move |this, window, cx| {
                        this.show_branch(&show, window, cx)
                    }))
                    .test_support(),
            )
            .test_support()
    });
    Some(
        card("pr-over", title)
            .child(first)
            .children(left)
            .test_support()
            .into_any_element(),
    )
}

/// Only what the user can do something about, and only until it is closed.
fn hint(trouble: &Trouble, shell: &WeakEntity<Shell>, cx: &App) -> Option<AnyElement> {
    let closed = cx.try_global::<GitHub>().is_none_or(|g| g.hint_closed);
    let help = trouble_action("github-hint-action", trouble, shell).filter(|_| !closed)?;
    let (title, note) = trouble_words(trouble, None);
    let (icon, token) = match trouble {
        Trouble::NoGh => (Codicon::GitPullRequest, theme::PRIMARY),
        _ => (Codicon::Warning, theme::WARNING),
    };
    Some(
        card("github-hint", format!("{title}. {note}"))
            .child(
                row(icon, token, title, Some(note))
                    .child(help.test_support())
                    .child(
                        icon_button("github-hint-close", "Do not show again", Codicon::Close)
                            .on_click(act(shell, |this, _, cx| this.close_github_hint(cx)))
                            .test_support(),
                    ),
            )
            .test_support()
            .into_any_element(),
    )
}
