//! Sessions sidebar: agent sessions grouped under their workspace folder.

use gpui_kit::{
    AnyElement, App, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, TestSupportExt as _, div,
};

use crate::sample::{self, Session, SessionState};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, heading};

pub fn render(cx: &App) -> impl IntoElement {
    let mut list = div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_2))
        .px(size(theme::SPACE_6));
    for (index, folder) in sample::FOLDERS.iter().enumerate() {
        list = list.child(
            div()
                .h(size(theme::ROW_HEIGHT))
                .pl(size(theme::SPACE_6))
                .when_first(index == 0)
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(div().text_color(color(theme::MUTED)).child("▾"))
                .child(folder.name)
                .child(
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(color(theme::MUTED))
                        .child(folder.language),
                ),
        );
        let mut any = false;
        for session in sample::SESSIONS.iter().filter(|s| s.folder == folder.name) {
            any = true;
            list = list.child(session_card(session, cx));
        }
        if !any {
            list = list.child(
                div()
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_4))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("No sessions. Start one to work in this folder."),
            );
        }
    }

    let mut agents = div().flex().flex_wrap().gap(size(theme::SPACE_6));
    for agent in sample::AGENTS {
        agents = agents.child(chip().child(*agent));
    }
    agents = agents.child(chip().text_color(color(theme::MUTED)).child("+ Add"));

    div()
        .id("sessions")
        .w(size(theme::LEFT_SIDEBAR_WIDTH))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(color(theme::PANEL))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .h(size(theme::TAB_BAR_HEIGHT))
                .flex_shrink_0()
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .justify_between()
                .child(heading("SESSIONS"))
                .child(
                    chip()
                        .id("new-session")
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("+ New session"),
                ),
        )
        .child(list)
        .child(div().flex_1())
        .child(
            div()
                .p(size(theme::SPACE_12))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_8))
                .child(heading("AGENTS"))
                .child(agents),
        )
        .test_support()
}

/// Folder headers after the first sit 8 px lower.
trait FirstGroup {
    fn when_first(self, first: bool) -> Self;
}

impl FirstGroup for Div {
    fn when_first(self, first: bool) -> Self {
        if first {
            self
        } else {
            self.mt(size(theme::SPACE_8))
        }
    }
}

fn session_card(session: &Session, cx: &App) -> impl IntoElement {
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .pt(size(theme::SPACE_8))
        .pb(size(theme::SPACE_8))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(session.title),
                )
                .child(state(session.state)),
        )
        .child(detail(session, cx));
    if session.selected {
        card = card.bg(color(theme::SELECTED)).child(
            // The design's inset 2 px agent-colored edge.
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(size(theme::INDICATOR_THICKNESS))
                .rounded_l(size(theme::RADIUS_BUTTON))
                .bg(color(theme::AGENT)),
        );
    }
    card
}

fn state(state: SessionState) -> AnyElement {
    match state {
        SessionState::NeedsApproval => chip()
            .h(size(theme::STATE_CHIP_HEIGHT))
            .border_color(color(theme::APPROVAL_BORDER))
            .text_color(color(theme::AGENT))
            .child("Approve")
            .into_any_element(),
        SessionState::Done => div()
            .flex_shrink_0()
            .text_size(size(theme::TEXT_SM))
            .text_color(color(theme::SUCCESS))
            .child("Done")
            .into_any_element(),
        SessionState::Running(elapsed) => div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_5))
            .text_size(size(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND))
            .child(dot(theme::AGENT, theme::DOT_SIZE))
            .child(elapsed)
            .into_any_element(),
    }
}

/// "Agent · branch · +added -removed", or "Agent · note".
fn detail(session: &Session, cx: &App) -> impl IntoElement {
    let mono = Fonts::mono(cx);
    let mut row = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(size(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(session.agent)
        .child("·");
    if let Some(branch) = session.branch {
        row = row
            .child(div().font_family(mono).child(branch))
            .child("·")
            .child(
                div()
                    .text_color(color(theme::SUCCESS))
                    .child(format!("+{}", session.added)),
            );
        if session.removed > 0 {
            row = row.child(
                div()
                    .text_color(color(theme::DANGER))
                    .child(format!("-{}", session.removed)),
            );
        }
    } else if let Some((text, name)) = session.note {
        row = row.child(text).child(div().font_family(mono).child(name));
    }
    row
}
