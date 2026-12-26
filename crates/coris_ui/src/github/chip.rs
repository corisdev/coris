//! The pull request's chip in the session header and in the sidebar
//! (`074` US1; `PullRequest.dc.html` cards 1 and 6).

use coris_agent::SessionInfo;
use coris_git::github::{Mark, PrState, PullRequest};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, Stateful, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, div,
};

use super::Shown;
use crate::Shell;
use crate::agent_sessions::AgentSessions;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::worktree_run::ago;

/// What the header shows of a session's pull request, when it has one.
pub(crate) fn of(info: &SessionInfo, cx: &App) -> Option<Shown> {
    if info.done || info.read_only {
        return None;
    }
    super::shown(info.workdir.dir(), cx).filter(|s| s.pr.is_some())
}

pub(super) fn state_icon(state: PrState) -> (Codicon, u32) {
    match state {
        PrState::Open => (Codicon::GitPullRequest, theme::SUCCESS),
        PrState::Draft => (Codicon::GitPullRequestDraft, theme::MUTED),
        PrState::Merged => (Codicon::GitMerge, theme::PURPLE),
        PrState::Closed => (Codicon::GitPullRequestClosed, theme::DANGER),
    }
}

/// "Pull request 128, a check failed, merge when ready is on".
pub(super) fn words(pr: &PullRequest) -> String {
    let mut words = vec![format!("Pull request {}", pr.number)];
    match pr.state {
        PrState::Open => {}
        PrState::Draft => words.push("draft".into()),
        PrState::Merged => words.push("merged".into()),
        PrState::Closed => words.push("closed".into()),
    }
    let mark = pr.mark().map(|mark| match mark {
        Mark::Failed => "a check failed",
        Mark::Conflict => "conflicts with the base branch",
        Mark::Changes => "changes requested or open comments",
        Mark::Running => "checks running",
        Mark::Passed => "checks passed",
    });
    words.extend(mark.map(str::to_owned));
    if pr.merge.on.is_some() {
        words.push("merge when ready is on".into());
    }
    words.join(", ")
}

/// "Last read 14 minutes ago".
pub(super) fn last_read(pr: &PullRequest) -> String {
    format!("Last read {}", ago((pr.read_at / 1000) as i64))
}

/// In the header of the session: opens its popover, or closes it.
pub(crate) fn in_header(
    agents: &Entity<AgentSessions>,
    info: &SessionInfo,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let agents = agents.read(cx);
    let open = agents.pull.as_ref().is_some_and(|p| p.is_of(&info.id));
    let focus = agents.pull_chip.clone()?;
    let (id, back) = (info.id.clone(), focus.clone());
    let chip = chip("pr-chip", &of(info, cx)?)?
        .track_focus(&focus)
        .aria_expanded(open)
        .when(open, |c| c.bg(color(theme::ELEVATED)))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if !this.close_pull(&id, window, cx) {
                this.open_pull(&id, back.clone(), window, cx);
            }
        }));
    Some(chip.test_support().into_any_element())
}

/// In the session's row in the sidebar: opens the session and the popover.
pub(crate) fn in_row(info: &SessionInfo, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let id = info.id.clone();
    let name = ElementId::Name(format!("pr-chip-{}", id.0).into());
    let chip = chip(name, &of(info, cx)?)?
        .tab_index(0)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.open_pull_of_row(&id, window, cx);
        }));
    Some(chip.test_support().into_any_element())
}

/// The chip; the caller says what a press does.
fn chip(id: impl Into<gpui_kit::ElementId>, shown: &Shown) -> Option<Stateful<Div>> {
    let pr = shown.pr.clone()?;
    let old = shown.trouble.is_some();
    let tint = |token: u32| if old { theme::SUBTLE } else { token };
    let glyph = |icon, token| codicon(icon, theme::ICON_SIZE_SMALL - 1., tint(token));
    let (icon, token) = state_icon(pr.state);
    let mark: Option<AnyElement> = pr.mark().map(|mark| match mark {
        Mark::Failed => glyph(Codicon::Error, theme::DANGER).into_any_element(),
        Mark::Conflict => glyph(Codicon::Warning, theme::WARNING).into_any_element(),
        Mark::Changes => glyph(Codicon::CommentUnresolved, theme::AGENT).into_any_element(),
        Mark::Running if old => glyph(Codicon::Loading, theme::WARNING).into_any_element(),
        Mark::Running => {
            crate::widgets::spinning(glyph(Codicon::Loading, theme::WARNING), "pr-running")
        }
        Mark::Passed => glyph(Codicon::Check, theme::SUCCESS).into_any_element(),
    });
    let mut label = words(&pr);
    if old {
        label = format!("{label}. {}", last_read(&pr));
    }
    let tip = label.clone();
    Some(
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .h(theme::room(22., theme::TEXT_SM))
            .px(size(theme::SPACE_8))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_6))
            .rounded(size(5.))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .whitespace_nowrap()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(if old {
                theme::SUBTLE
            } else {
                theme::FOREGROUND_BRIGHT
            }))
            .cursor_pointer()
            .hover(|b| b.bg(color(theme::ELEVATED)))
            .focus_visible(|b| b.border_color(color(theme::PRIMARY)))
            .child(glyph(icon, token))
            .child(format!("#{}", pr.number))
            .when(pr.merge.on.is_some(), |b| {
                b.child(glyph(Codicon::GitMerge, theme::PRIMARY))
            })
            .children(mark)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
    )
}
