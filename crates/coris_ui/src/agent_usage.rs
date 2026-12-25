//! The agents at the foot of the sessions sidebar, with their usage
//! (`027` User Story 7, `Main.dc.html` @ `ec65498`): one row per agent with
//! a meter of its tightest limit, and a popover with the limits the agent
//! reports over ACP's `quota` (FR-022) and what Coris counted for it.

use coris_agent::{Account, AccountState, Installed, QuotaPool, now_millis, tightest_limit};

use crate::icons::{Codicon, codicon};
use crate::windows::{AgentAccount, AgentQuota};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, anchored, deferred, div,
};

use crate::Shell;
use crate::history::age;
use crate::theme::{self, color, size};
use crate::widgets::{chip, dot, heading};

/// What "In Coris" counts: the sessions started in the last day.
const RECENT_MILLIS: u64 = 24 * 60 * 60 * 1000;

struct AgentRow {
    id: String,
    name: String,
    installed: bool,
    /// A turn of one of its sessions is running.
    busy: bool,
    tightest: Option<u32>,
    /// The agent says that nobody is logged in.
    logged_out: bool,
}

fn rows(shell: &Shell, cx: &App) -> Vec<AgentRow> {
    let agents = shell.agents.read(cx);
    agents
        .registry()
        .entries()
        .iter()
        .map(|entry| {
            let id = entry.definition.id.clone();
            AgentRow {
                name: entry.definition.name.clone(),
                installed: !matches!(entry.installed, Installed::Missing { .. }),
                busy: agents
                    .sessions()
                    .iter()
                    .any(|s| s.info.agent_id == id && s.info.state.is_live_turn()),
                logged_out: AgentAccount::get(&id, cx)
                    .is_some_and(|l| l.state == AccountState::LoggedOut),
                tightest: AgentQuota::get(&id, cx).and_then(|(pools, _)| tightest_limit(&pools)),
                id,
            }
        })
        .collect()
}

/// Blue below 70%, yellow from 70%, red from 90%.
pub fn meter_color(percent: u32) -> u32 {
    match percent {
        90.. => theme::DANGER,
        70.. => theme::WARNING,
        _ => theme::PRIMARY,
    }
}

/// "Resets in 2 h 14 min", "Resets in 3 d 4 h", from Unix milliseconds.
pub fn resets_in(now: u64, at: u64) -> String {
    let mins = at.saturating_sub(now).div_ceil(60_000);
    match mins {
        0 => "Resets now".into(),
        1..60 => format!("Resets in {mins} min"),
        60..1440 => format!("Resets in {} h {:02} min", mins / 60, mins % 60),
        _ => format!("Resets in {} d {} h", mins / 1440, mins % 1440 / 60),
    }
}

/// The name of a meter in the agent's own words: the meter's label, after
/// its pool's when the agent reports several pools.
fn meter_name(pool: &QuotaPool, label: Option<&str>, several: bool) -> String {
    match (pool.label.as_deref().filter(|_| several), label) {
        (Some(name), Some(meter)) if pool.meters.len() > 1 => format!("{name} \u{b7} {meter}"),
        (Some(name), _) => name.to_owned(),
        (None, Some(meter)) => meter.to_owned(),
        (None, None) => "Limit".into(),
    }
}

/// Tokens as "412k", "1.2M".
fn compact(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// What Coris counted for an agent over the last day: sessions, input and
/// output tokens, and the cost when every session that reports one uses
/// the same currency.
struct Counted {
    sessions: usize,
    tokens: Option<(u64, u64)>,
    cost: Option<String>,
}

fn counted(shell: &Shell, agent: &str, cx: &App) -> Counted {
    let since = now_millis().saturating_sub(RECENT_MILLIS);
    let agents = shell.agents.read(cx);
    let sessions: Vec<_> = agents
        .sessions()
        .iter()
        .filter(|s| s.info.agent_id == agent && s.info.created_at >= since)
        .collect();
    let tokens = sessions
        .iter()
        .filter_map(|s| s.info.usage.tokens)
        .reduce(|a, b| (a.0 + b.0, a.1 + b.1));
    let spent: Vec<&(u64, String)> = sessions
        .iter()
        .filter_map(|s| s.info.usage.spent.as_ref())
        .collect();
    let cost = spent.first().and_then(|(_, currency)| {
        spent.iter().all(|(_, c)| c == currency).then(|| {
            let total: u64 = spent.iter().map(|(h, _)| h).sum();
            coris_agent::SessionUsage::format_cost(total as f64 / 100., currency)
        })
    });
    Counted {
        sessions: sessions.len(),
        tokens,
        cost,
    }
}

impl Shell {
    /// A click on an agent's row: opens the popover on its tab, or closes it.
    pub(crate) fn toggle_agent_usage(&mut self, agent: &str, cx: &mut Context<Self>) {
        if self.agent_usage.as_deref() == Some(agent) {
            self.agent_usage = None;
        } else {
            self.agent_usage = Some(agent.to_owned());
            self.ask_usage(agent, cx);
        }
        cx.notify();
    }

    /// Asks a running agent for its limits and its account; starts none.
    fn ask_usage(&self, agent: &str, cx: &App) {
        let agents = self.agents.read(cx);
        agents.refresh_quota(agent);
        agents.refresh_account(agent);
    }

    /// Closes the list of logins, else the popover.
    pub(crate) fn close_agent_usage(&mut self, cx: &mut Context<Self>) {
        if self.login_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.agent_usage.take().is_some() {
            cx.notify();
        }
    }
}

/// "AGENTS · USAGE" and a row per agent, at the foot of the sidebar.
pub fn section(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let open = shell.agent_usage.clone();
    let mut section = div()
        .id("agents-usage")
        .relative()
        .flex_shrink_0()
        .pt(size(theme::SPACE_10))
        .pb(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_2))
        .border_t_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .h(theme::room(theme::AGENTS_HEADING_HEIGHT, theme::TEXT_BASE))
                .flex()
                .items_center()
                .child(heading("AGENTS \u{b7} USAGE")),
        );
    for row in rows(shell, cx) {
        let on = open.as_deref() == Some(row.id.as_str());
        let id = row.id.clone();
        section =
            section.child(
                div()
                    .id(format!("agent-usage-{}", row.id))
                    .h(theme::height(theme::AGENTS_ROW_HEIGHT))
                    .mx(size(-theme::SPACE_6))
                    .px(size(theme::SPACE_6))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_FILTER))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(on, |r| r.bg(color(theme::ELEVATED)))
                    .hover(|r| r.bg(color(theme::ELEVATED)))
                    .child(dot(
                        if !row.installed {
                            theme::SUBTLE
                        } else if row.busy {
                            theme::AGENT
                        } else {
                            theme::SUCCESS
                        },
                        theme::AGENTS_DOT,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(if row.installed {
                                theme::FOREGROUND_BRIGHT
                            } else {
                                theme::MUTED
                            }))
                            .child(row.name.clone()),
                    )
                    .map(|r| match (row.installed, row.tightest) {
                        _ if row.logged_out => r.child(
                            div()
                                .id(format!("agent-usage-login-{}", row.id))
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::WARNING))
                                .child("Log in")
                                .test_support(),
                        ),
                        (false, _) => r.child(
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::SUBTLE))
                                .child("Not installed"),
                        ),
                        (true, Some(percent)) => {
                            r.child(bar(percent, theme::AGENTS_METER_WIDTH)).child(
                                div()
                                    .id(format!("agent-usage-percent-{}", row.id))
                                    .w(size(theme::AGENTS_PERCENT_WIDTH))
                                    .flex()
                                    .justify_end()
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(if percent >= 70 {
                                        meter_color(percent)
                                    } else {
                                        theme::MUTED
                                    }))
                                    .child(format!("{percent}%"))
                                    .test_support(),
                            )
                        }
                        (true, None) => r,
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_agent_usage(&id, cx)
                    }))
                    .test_support(),
            );
    }
    if let Some(agent) = open {
        section = section.child(
            div()
                .absolute()
                .left(size(theme::SPACE_12))
                .top(size(-theme::SPACE_6))
                .child(deferred(
                    anchored()
                        .anchor(Anchor::BottomLeft)
                        .child(popover(shell, &agent, cx)),
                )),
        );
    }
    section.test_support().into_any_element()
}

/// A meter: `percent` of `width` in the meter's color.
fn bar(percent: u32, width: f32) -> Div {
    let fill = percent.min(100) as f32 / 100.;
    div()
        .w(size(width))
        .h(size(theme::AGENTS_METER_HEIGHT))
        .flex_shrink_0()
        .rounded(size(theme::AGENTS_METER_HEIGHT / 2.))
        .bg(color(theme::SUNKEN))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui_kit::relative(fill))
                .bg(color(meter_color(percent))),
        )
}

/// A click beside the open popover closes it.
pub fn backdrop(cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("agent-usage-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|this, _, _, cx| this.close_agent_usage(cx)),
        )
        .test_support()
        .into_any_element()
}

fn icon_button(id: &'static str, name: Codicon, side: f32) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .size(size(theme::AGENTS_POPOVER_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::BORDER_STRONG)))
        .child(codicon(name, side, theme::MUTED))
}

fn section_heading(text: &'static str) -> Div {
    div().flex().items_center().child(heading(text))
}

fn popover(shell: &Shell, agent: &str, cx: &mut Context<Shell>) -> AnyElement {
    let all = rows(shell, cx);
    let Some(row) = all.iter().find(|r| r.id == agent) else {
        return div().into_any_element();
    };
    let mut tabs = div()
        .h(size(theme::HISTORY_TABS_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .border_b_1()
        .border_color(color(theme::BORDER_STRONG));
    for tab in &all {
        let on = tab.id == agent;
        let id = tab.id.clone();
        tabs = tabs.child(
            div()
                .id(format!("agent-usage-tab-{}", tab.id))
                .h(size(theme::HISTORY_TABS_HEIGHT))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(if on {
                    theme::FOREGROUND_BRIGHT
                } else {
                    theme::MUTED
                }))
                .border_b(size(theme::INDICATOR_THICKNESS))
                .border_color(color(if on { theme::PRIMARY } else { theme::ELEVATED }))
                .child(tab.name.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.ask_usage(&id, cx);
                    this.login_menu = None;
                    this.agent_usage = Some(id.clone());
                    cx.notify();
                }))
                .test_support(),
        );
    }
    let refresh = agent.to_owned();
    tabs = tabs
        .child(div().flex_1())
        .child(
            icon_button("agent-usage-refresh", Codicon::Refresh, theme::AGENTS_ICON)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.ask_usage(&refresh, cx);
                }))
                .test_support(),
        )
        .child(
            icon_button(
                "agent-usage-close",
                Codicon::Close,
                theme::AGENTS_ICON_CLOSE,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_agent_usage(cx)))
            .test_support(),
        );

    let mut body = div().flex().flex_col();
    if !row.installed {
        body = body.child(
            div()
                .id("agent-usage-missing")
                .p(size(theme::SPACE_14))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_2))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(format!("{} is not installed", row.name)),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Usage appears here once the agent is installed and signed in."),
                )
                .test_support(),
        );
        return frame(tabs, body);
    }

    if let Some(account) = account_section(shell, &row.id, &row.name, cx) {
        body = body.child(account);
    }

    let (snapshot, running) = {
        let agents = shell.agents.read(cx);
        (AgentQuota::get(agent, cx), agents.is_running(agent))
    };
    let now = now_millis();
    let pools = snapshot.as_ref().map(|(p, _)| p.as_slice()).unwrap_or(&[]);
    let several = pools.len() > 1;
    let limits: Vec<(String, u32, Option<u64>)> = pools
        .iter()
        .flat_map(|pool| {
            pool.meters.iter().filter_map(move |m| {
                Some((
                    meter_name(pool, m.label.as_deref(), several),
                    m.used_percent?,
                    m.resets_at,
                ))
            })
        })
        .collect();
    if !limits.is_empty() {
        let mut list = div()
            .id("agent-usage-limits")
            .pt(size(theme::SPACE_12))
            .px(size(theme::SPACE_14))
            .pb(size(theme::SPACE_4))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_12))
            .child(section_heading("PLAN LIMITS"));
        for (name, percent, reset) in limits {
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color(meter_color(percent)))
                                    .child(format!("{percent}%")),
                            )
                            .child(
                                div()
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child("used"),
                            ),
                    )
                    .child(bar(percent, theme::AGENTS_POPOVER_BAR_WIDTH))
                    .when_some(reset, |r, at| {
                        r.child(
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(resets_in(now, at)),
                        )
                    }),
            );
        }
        body = body.child(list.test_support());
    }

    let counted = counted(shell, agent, cx);
    let line = |name: &'static str, note: String, value: String| {
        div()
            .h(theme::room(theme::STATUS_LINE_HEIGHT, theme::TEXT_BASE))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(div().flex_1().child(name))
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(note),
            )
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(value),
            )
    };
    let mut local = div()
        .id("agent-usage-local")
        .pt(size(theme::SPACE_12))
        .px(size(theme::SPACE_14))
        .pb(size(theme::SPACE_10))
        .when(!no_limits(&snapshot), |d| {
            d.mt(size(theme::SPACE_8))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
        })
        .child(section_heading("IN CORIS \u{b7} LAST 24 HOURS").mb(size(theme::SPACE_6)))
        .child(line(
            "Sessions",
            String::new(),
            counted.sessions.to_string(),
        ));
    if let Some((input, output)) = counted.tokens {
        local = local.child(line(
            "Tokens",
            format!("in {} \u{b7} out {}", compact(input), compact(output)),
            compact(input + output),
        ));
    }
    if let Some(cost) = counted.cost.clone() {
        local = local.child(line("Cost", "reported by the agent".into(), cost));
    }
    body = body.child(local.test_support());

    let mut foot = match &snapshot {
        Some((pools, at)) if !pools.is_empty() => {
            let ago = match age(now, *at).as_str() {
                "now" => "just now".to_owned(),
                a => format!("{a} ago"),
            };
            format!(
                "Limits as reported by {} \u{b7} updated {ago}. The meter in the sidebar shows the tightest one.",
                row.name
            )
        }
        Some(_) => format!("{} reports no plan limits.", row.name),
        None if running => format!("{} reports no plan limits.", row.name),
        None => format!(
            "Start a session with {} to see the limits it reports.",
            row.name
        ),
    };
    if counted.sessions > 0 && counted.cost.is_none() {
        foot.push_str(" Cost is not reported by this agent.");
    }
    body = body.child(
        div()
            .id("agent-usage-foot")
            .pt(size(theme::SPACE_8))
            .px(size(theme::SPACE_14))
            .pb(size(theme::SPACE_10))
            .border_t_1()
            .border_color(color(theme::BORDER_STRONG))
            .text_size(theme::text(theme::TEXT_XS))
            .text_color(color(theme::MUTED))
            .child(foot)
            .test_support(),
    );
    frame(tabs, body)
}

/// ACCOUNT, first in the popover (`085` US3): what the agent reports, and
/// the ways in and out it offers. `None` when it has nothing of it.
fn account_section(
    shell: &Shell,
    agent: &str,
    name: &str,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let known = AgentAccount::get(agent, cx).cloned();
    let (can_log_in, can_log_out) = match &known {
        Some(login) => (!login.offers.methods.is_empty(), login.offers.logout),
        // It is asked when a button is pressed.
        None => (true, true),
    };
    let state = known.as_ref().map(|l| &l.state);
    let reported = matches!(
        state,
        Some(AccountState::LoggedIn(_) | AccountState::LoggedOut)
    );
    if !reported && !can_log_in && !can_log_out {
        return None;
    }
    // What logging out did not remove.
    let left = known.as_ref().is_some_and(|l| l.logged_out);
    let (rows, log_in) = match state {
        Some(AccountState::LoggedIn(accounts)) => {
            let mut rows: Vec<_> = accounts.iter().map(|a| account_row(a, left)).collect();
            if rows.is_empty() {
                rows.push(("Logged in".to_owned(), String::new()));
            }
            (rows, "Switch\u{2026}")
        }
        Some(AccountState::LoggedOut) => (
            vec![(
                "Not logged in".to_owned(),
                format!("{name} cannot answer until you log in."),
            )],
            "Log In\u{2026}",
        ),
        _ => (Vec::new(), "Log In\u{2026}"),
    };
    let logged_out = state == Some(&AccountState::LoggedOut);
    let can_log_out = can_log_out && !logged_out && !left;
    let tint = if logged_out {
        theme::WARNING
    } else {
        theme::MUTED
    };
    let button = |id: &'static str, label: &'static str| {
        chip()
            .id(id)
            .cursor_pointer()
            .tab_index(0)
            .role(Role::Button)
            .aria_label(format!("{label} {name}"))
            .hover(|b| b.bg(color(theme::BORDER_STRONG)))
            .child(label)
    };
    let (log_in_to, log_out_of) = (agent.to_owned(), agent.to_owned());
    let mut names = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_6));
    for (i, (title, detail)) in rows.into_iter().enumerate() {
        names = names.child(
            div()
                .id(format!("agent-account-{i}"))
                .aria_label(format!("{title}. {detail}"))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_2))
                .child(
                    div()
                        .truncate()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(title),
                )
                .when(!detail.is_empty(), |r| {
                    r.child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(detail),
                    )
                })
                .test_support(),
        );
    }
    let row = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .when(reported, |r| {
            r.child(codicon(Codicon::Account, theme::ICON_SIZE, tint))
        })
        .child(names)
        .when(can_log_in, |r| {
            r.child(
                button("agent-account-login", log_in)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.log_in(&log_in_to, window, cx)
                    }))
                    .test_support(),
            )
        })
        .when(can_log_out, |r| {
            r.child(
                button("agent-account-logout", "Log Out\u{2026}")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.confirm_log_out(&log_out_of, window, cx)
                    }))
                    .test_support(),
            )
        });
    let menu = shell.login_menu.as_ref().filter(|m| m.agent == agent);
    let methods = known.map(|l| l.offers.methods).unwrap_or_default();
    let menu = menu.map(|menu| {
        let mut list = div()
            .id("agent-login-menu")
            .track_focus(&menu.focus)
            .mt(size(theme::SPACE_8))
            .py(size(theme::SPACE_4))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG));
        for (i, method) in methods.into_iter().enumerate() {
            let agent = agent.to_owned();
            list = list.child(
                div()
                    .id(format!("agent-login-{i}"))
                    .min_h(size(theme::COMPOSER_MENU_ROW_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .tab_index(0)
                    .role(Role::Button)
                    .aria_label(method.name.clone())
                    .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                    .child(method.name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.log_in_with(&agent, &method, window, cx)
                    }))
                    .test_support(),
            );
        }
        list.test_support()
    });
    Some(
        div()
            .id("agent-usage-account")
            .pt(size(theme::SPACE_10))
            .px(size(theme::SPACE_14))
            .pb(size(theme::SPACE_12))
            .border_b_1()
            .border_color(color(theme::BORDER_STRONG))
            .child(section_heading("ACCOUNT").mb(size(theme::SPACE_6)))
            .child(row)
            .children(menu)
            .test_support()
            .into_any_element(),
    )
}

/// An account's title and the line under it, with what the agent reports of
/// it. `left` when logging out did not remove it.
fn account_row(account: &Account, left: bool) -> (String, String) {
    let title = match &account.organization {
        Some(organization) => format!("{} \u{b7} {organization}", account.label),
        None => account.label.clone(),
    };
    if left {
        let source = account.description.as_ref();
        let from = source.map_or(String::new(), |s| format!("From {s}. "));
        return (title, format!("{from}Logging out does not remove it."));
    }
    let parts = [&account.name, &account.email, &account.description];
    let parts: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
    (title, parts.join(" \u{b7} "))
}

fn no_limits(snapshot: &Option<(Vec<QuotaPool>, u64)>) -> bool {
    snapshot
        .as_ref()
        .is_none_or(|(pools, _)| tightest_limit(pools).is_none())
}

fn frame(tabs: Div, body: Div) -> AnyElement {
    div()
        .id("agent-usage-popover")
        .w(size(theme::AGENTS_POPOVER_WIDTH))
        .flex()
        .flex_col()
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_POPOVER))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
        .child(tabs)
        .child(body)
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meters_change_color_at_70_and_90() {
        assert_eq!(meter_color(69), theme::PRIMARY);
        assert_eq!(meter_color(70), theme::WARNING);
        assert_eq!(meter_color(89), theme::WARNING);
        assert_eq!(meter_color(90), theme::DANGER);
        assert_eq!(meter_color(130), theme::DANGER);
    }

    #[test]
    fn resets_read_in_minutes_hours_or_days() {
        let min = 60_000;
        assert_eq!(resets_in(0, 0), "Resets now");
        assert_eq!(resets_in(0, 14 * min), "Resets in 14 min");
        assert_eq!(resets_in(0, 134 * min), "Resets in 2 h 14 min");
        assert_eq!(resets_in(0, 62 * min), "Resets in 1 h 02 min");
        assert_eq!(resets_in(0, (3 * 1440 + 4 * 60) * min), "Resets in 3 d 4 h");
    }

    #[test]
    fn meters_take_their_pool_name_when_there_are_several_pools() {
        let pool = |label: &str, meters: usize| QuotaPool {
            label: Some(label.into()),
            meters: vec![
                coris_agent::QuotaMeter {
                    label: None,
                    used_percent: None,
                    resets_at: None,
                };
                meters
            ],
        };
        assert_eq!(
            meter_name(&pool("Plan usage", 2), Some("5-hour limit"), false),
            "5-hour limit"
        );
        assert_eq!(
            meter_name(&pool("Plan usage", 2), Some("Weekly limit"), true),
            "Plan usage \u{b7} Weekly limit"
        );
        assert_eq!(
            meter_name(&pool("Fable weekly", 1), Some("Weekly limit"), true),
            "Fable weekly"
        );
    }
}
