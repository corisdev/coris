//! "Check in Browser" (`088`): the request in the message box, and what
//! stands over it when the agent has no browser or the app does not answer.
//! What the request says, which server is the browser and what a press finds
//! are `coris_agent::mcp::browser`'s.

use coris_agent::mcp::browser::{self, Offer, usable};
use coris_agent::mcp::{AddKind, Level, ProbeState, Server, trust_key};
use coris_agent::{SessionId, SessionState};
use coris_terminal::{ExitState, TerminalId};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};

use crate::agent_sessions::AgentSessions;
use crate::chat::{act, eid};
use crate::icons::{Codicon, codicon};
use crate::mcp_popover::{McpPage, button};
use crate::theme::{self, color, size};
use crate::worktree_run::RunningCommand;
use crate::{CenterTab, Shell};

/// What stands over a session's message box, for as long as the window is
/// open; the next message takes it away.
#[derive(Default)]
pub struct CheckState {
    /// About the browser, from a press of "Check in Browser".
    card: Option<CheckCard>,
    /// About the app, from the turn that looks at it.
    app: Option<AppLine>,
}

struct CheckCard {
    offer: Offer,
    /// The server the offer names.
    browser: Option<Server>,
    /// Those that can be picked under "Use one I have…".
    servers: Vec<Server>,
    /// That list is open.
    choosing: bool,
}

#[derive(Clone)]
struct AppLine {
    name: String,
    port: u16,
    terminal: u64,
    /// How it ended; it still runs without.
    ended: Option<ExitState>,
}

impl Shell {
    /// Puts the request for the app on `port` into the message box, once, and
    /// gives it the keys. Nothing is sent (FR-001).
    pub(crate) fn check_in_browser(
        &mut self,
        id: &SessionId,
        port: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(composer) = (self.agents.read(cx).session(id)).map(|s| s.composer.clone()) else {
            return;
        };
        composer.update(cx, |c, cx| {
            let draft = c.value();
            if let Some(request) = browser::to_add(&draft, port) {
                c.set_cursor_position(crate::chat::end_of(&draft), window, cx);
                c.insert(request, window, cx);
            }
            window.focus(&c.focus_handle(cx), cx);
        });
        let card = self.look_for_browser(id, cx);
        self.set_check_card(id, card, cx);
    }

    /// The browser of the session's folder as it is now: a card when there is
    /// something to do about it (data-model.md).
    fn look_for_browser(&self, id: &SessionId, cx: &App) -> Option<CheckCard> {
        let agents = self.agents.read(cx);
        let info = &agents.session(id)?.info;
        // What the agent takes is known once its session is open.
        let open = info.connected && info.state != SessionState::Starting;
        let servers: Vec<Server> = (self.mcp_servers_for(&info.folder).into_iter())
            .filter(|s| s.enabled && s.problem.is_none())
            .collect();
        let tools = |s: &Server| match self.mcp.probes.get(&trust_key(s)) {
            Some(ProbeState::Running { tools, .. }) => Some(tools.as_slice()),
            _ => None,
        };
        let found = (servers.iter()).find(|s| self.is_browser(s) && usable(s, tools(s)));
        let offer = browser::offer(
            !open || info.caps.mcp_stdio,
            found.map(|s| (s, self.mcp_trusted(s))),
            agents
                .mcp_launch(&info.folder)
                .map_or(&[], |l| l.left_out.as_slice()),
        );
        let browser = found.cloned();
        (offer != Offer::Ready).then_some(CheckCard {
            offer,
            browser,
            servers,
            choosing: false,
        })
    }

    fn set_check_card(&mut self, id: &SessionId, card: Option<CheckCard>, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.check.card = card;
                cx.notify();
            }
        });
    }

    /// The servers or their trust changed: the cards that stand say what is
    /// so now, or go.
    pub(crate) fn look_again_for_browsers(&mut self, cx: &mut Context<Self>) {
        let agents = self.agents.read(cx);
        let open: Vec<(SessionId, bool)> = (agents.sessions().iter())
            .filter_map(|s| Some((s.info.id.clone(), s.check.card.as_ref()?.choosing)))
            .collect();
        for (id, choosing) in open {
            let card = self.look_for_browser(&id, cx).map(|card| CheckCard {
                choosing: choosing && card.offer == Offer::Missing && !card.servers.is_empty(),
                ..card
            });
            self.set_check_card(&id, card, cx);
        }
    }

    /// "Not now", × and Esc: nothing is kept of it (US2.1).
    pub(crate) fn close_check(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let agents = self.agents.read(cx);
        let open = agents.session(id).is_some_and(|s| s.check.card.is_some());
        if open {
            self.set_check_card(id, None, cx);
        }
        open
    }

    /// "Add Browser…": Add server's form, filled in (US2.2).
    pub(crate) fn add_browser(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            a.open_mcp(id, McpPage::List, window, cx);
            a.open_mcp_add(id, window, cx);
            a.set_mcp_add_kind(id, AddKind::Browser, window, cx);
        });
    }

    /// The server the user picked under "Use one I have…" (US2.6).
    fn use_as_browser(&mut self, id: &SessionId, server: &Server, cx: &mut Context<Self>) {
        self.keep_as_browser(server, cx);
        let card = self.look_for_browser(id, cx);
        self.set_check_card(id, card, cx);
        self.refresh_mcp(cx);
    }

    /// "Show Output": the terminal of the command.
    fn show_run_output(&mut self, terminal: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.select_center(CenterTab::Terminal, cx);
        self.select_terminal(TerminalId(terminal), window, cx);
    }

    fn dismiss_app_line(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.check.app = None;
                cx.notify();
            }
        });
    }

    /// The apps the selected session can have checked: those of its working
    /// copy that listen.
    pub(crate) fn checkable(&self, cx: &App) -> Option<(SessionId, Vec<RunningCommand>)> {
        let agents = self.agents.read(cx);
        let info = &agents.selected()?.info;
        if info.read_only || info.run_mode != coris_agent::RunMode::Chat {
            return None;
        }
        let of_session = |r: &&RunningCommand| r.listening && r.workdir == info.workdir.dir();
        let runs: Vec<_> = agents.runs.iter().filter(of_session).cloned().collect();
        (!runs.is_empty()).then(|| (info.id.clone(), runs))
    }

    /// Session › Check in Browser: with several apps the chip's menu asks
    /// which one (US1.6).
    pub(crate) fn check_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, runs)) = self.checkable(cx) else {
            return;
        };
        self.select_center(CenterTab::Chat, cx);
        match runs.as_slice() {
            [run] => self.check_in_browser(&id, run.port, window, cx),
            _ if self.agents.read(cx).run_menu.is_some() => {}
            _ => self.toggle_run_menu(&id, window, cx),
        }
    }
}

impl AgentSessions {
    /// A command ended by itself: the sessions whose turn looks at its app
    /// say so (US4.4).
    pub(crate) fn app_ended(&mut self, run: &RunningCommand, exit: &ExitState) {
        let looking: Vec<SessionId> = (self.sessions().iter())
            .filter(|s| {
                s.info.workdir.dir() == run.workdir
                    && s.info.state.is_live_turn()
                    && browser::looks_at(s.conversation.entries(), run.port)
            })
            .map(|s| s.info.id.clone())
            .collect();
        for id in looking {
            self.set_app_line(&id, run, Some(exit.clone()));
        }
    }

    /// Nothing answered the agent on `port`: a line when an app Coris started
    /// should have (US4.5).
    pub(crate) fn app_silent(&mut self, id: &SessionId, port: u16) {
        let run = self.session(id).and_then(|s| {
            let of_session = |r: &&RunningCommand| r.workdir == s.info.workdir.dir();
            let live = s.info.state.is_live_turn();
            (self.runs.iter().filter(of_session)).find(|r| live && r.port == port)
        });
        if let Some(run) = run.cloned() {
            self.set_app_line(id, &run, None);
        }
    }

    /// "Use one I have…": the card turns into the list.
    pub(crate) fn choose_browser(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(card) = self.session_mut(id).and_then(|s| s.check.card.as_mut()) {
            card.choosing = true;
            cx.notify();
        }
    }

    fn set_app_line(&mut self, id: &SessionId, run: &RunningCommand, ended: Option<ExitState>) {
        if let Some(s) = self.session_mut(id) {
            s.check.app = Some(AppLine {
                name: run.name.clone(),
                port: run.port,
                terminal: run.terminal,
                ended,
            });
        }
    }

    /// The command of the session's working copy that the request in its
    /// message box is about and that does not run (US4.3).
    fn stopped_app(&self, id: &SessionId, cx: &App) -> Option<String> {
        let s = self.session(id)?;
        let port = browser::requested(&s.composer.read(cx).value())?;
        let workdir = s.info.workdir.dir();
        let runs = (self.runs.iter()).any(|r| r.workdir == workdir && r.port == port);
        let name = self.ports.command_of(workdir, port)?;
        (!runs).then(|| name.to_owned())
    }
}

/// What stands over the message box of the session `id`.
pub(crate) fn notes(
    agents: &Entity<AgentSessions>,
    id: &SessionId,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    let shell = cx.entity().downgrade();
    let agents = agents.read(cx);
    let Some(check) = agents.session(id).map(|s| &s.check) else {
        return Vec::new();
    };
    let card = check.card.as_ref().map(|card| match &card.offer {
        _ if card.choosing => choices(card, id, &shell),
        Offer::NotTrusted(name) => not_trusted(name, card.browser.as_ref(), id, &shell),
        Offer::Failed { name, reason } => failed(name, reason, card.browser.as_ref(), id, &shell),
        offer => no_browser(*offer != Offer::NoServers, card, id, &shell),
    });
    let app = check.app.as_ref().map(|app| app_line(app, id, &shell));
    let stopped = agents.stopped_app(id, cx).map(|name| {
        let (id, title) = (id.clone(), format!("{name} is not running"));
        let run = button("check-run".into(), "Run", false)
            .on_click(act(&shell, move |this, window, cx| {
                this.run_command(&id, &name, window, cx)
            }));
        line(
            "check-stopped",
            theme::WARNING,
            title,
            None,
            None,
            vec![run],
        )
    });
    [card, app, stopped]
        .into_iter()
        .flatten()
        .map(|note| {
            div()
                .w_full()
                .max_w(theme::chat_width())
                .px(size(theme::SPACE_24))
                .pb(size(theme::SPACE_8))
                .child(note)
                .into_any_element()
        })
        .collect()
}

/// "The agent has no browser" (design card 3).
fn no_browser(
    can_have: bool,
    card: &CheckCard,
    id: &SessionId,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let (add, choose, close) = (id.clone(), id.clone(), id.clone());
    let text = if can_have {
        "An MCP server gives it one: a separate window that the agent opens and controls. \
         You can watch it."
    } else {
        "An MCP server would give it one, but this agent takes no servers from Coris."
    };
    let body = div()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_10))
        .p(size(theme::SPACE_14))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(codicon(Codicon::Globe, theme::ICON_SIZE, theme::MUTED))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("The agent has no browser"),
                ),
        )
        .child(text)
        .when(can_have, |b| {
            b.child(crate::dialog::caution_line(
                "check-caution",
                "Do not use a browser that is signed in to your real accounts.",
            ))
        });
    let footer = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_14))
        .py(size(theme::SPACE_10))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .when(can_have && !card.servers.is_empty(), |f| {
            f.child(
                div()
                    .id("check-use")
                    .cursor_pointer()
                    .text_size(theme::text(theme::TEXT_MCP_ADD))
                    .text_color(color(theme::PRIMARY))
                    .child("Use one I have\u{2026}")
                    .on_click(act(shell, move |this, _, cx| {
                        this.agents
                            .update(cx, |a, cx| a.choose_browser(&choose, cx))
                    }))
                    .test_support(),
            )
        })
        .child(div().flex_1())
        .child(
            button(
                "check-close".into(),
                if can_have { "Not now" } else { "Close" },
                false,
            )
            .on_click(act(shell, move |this, _, cx| {
                this.close_check(&close, cx);
            }))
            .test_support(),
        )
        .when(can_have, |f| {
            f.child(
                button("check-add".into(), "Add Browser\u{2026}", true)
                    .on_click(act(shell, move |this, window, cx| {
                        this.add_browser(&add, window, cx)
                    }))
                    .test_support(),
            )
        });
    raised("check-offer")
        .child(body)
        .child(footer)
        .test_support()
        .into_any_element()
}

/// "Use one I have…": the servers of the session with their level and
/// command.
fn choices(card: &CheckCard, id: &SessionId, shell: &WeakEntity<Shell>) -> AnyElement {
    raised("check-choose")
        .py(size(theme::SPACE_6))
        .children(card.servers.iter().enumerate().map(|(i, server)| {
            let (id, picked) = (id.clone(), server.clone());
            let name = server.entry.name.clone();
            let detail = format!("{} \u{b7} {}", server.level.label(), server.entry.target());
            div()
                .id(eid("check-choice", i))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_10))
                .px(size(theme::SPACE_14))
                .py(size(theme::SPACE_6))
                .cursor_pointer()
                .hover(|r| r.bg(color(theme::SELECTED)))
                .child(codicon(Codicon::Plug, theme::ICON_SIZE_SMALL, theme::MUTED))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(SharedString::from(name.clone())),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(SharedString::from(detail.clone())),
                        )
                        .children(browser::warning(&server.entry, true).map(|text| {
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::WARNING))
                                .child(text)
                        })),
                )
                .aria_label(format!("{name}, {detail}"))
                .on_click(act(shell, move |this, _, cx| {
                    this.use_as_browser(&id, &picked, cx)
                }))
                .test_support()
        }))
        .test_support()
        .into_any_element()
}

/// The browser waits for the user's trust (US4.1).
fn not_trusted(
    name: &str,
    server: Option<&Server>,
    id: &SessionId,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let from = match server.map(|s| &s.level) {
        Some(Level::Workspace) => "It came with the workspace file.",
        Some(Level::Folder(_)) => "It came with the folder's settings.",
        _ => "It is in your settings.",
    };
    let review = server.cloned().map(|server| {
        button("check-trust".into(), "Review and Trust\u{2026}", false)
            .on_click(act(shell, move |this, window, cx| {
                this.review_mcp(&server, window, cx)
            }))
    });
    let title = format!("\u{201c}{name}\u{201d} is not trusted yet");
    let detail = format!("{from} Coris has not started it.");
    line(
        "check-untrusted",
        theme::WARNING,
        title,
        Some(detail),
        Some(close_card(id, shell)),
        review.into_iter().collect(),
    )
}

/// The browser cannot be handed to the agent (US4.2).
fn failed(
    name: &str,
    reason: &str,
    server: Option<&Server>,
    id: &SessionId,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let settings = server.map(trust_key).map(|key| {
        button("check-settings".into(), "Settings", false)
            .on_click(act(shell, move |this, _, cx| {
                this.show_mcp_server(key.clone(), cx)
            }))
    });
    let reason = reason.trim_end_matches('.');
    line(
        "check-failed",
        theme::DANGER,
        format!("MCP server \u{201c}{name}\u{201d} failed to start"),
        Some(format!(
            "{reason}. The agent has no browser in this session."
        )),
        Some(close_card(id, shell)),
        settings.into_iter().collect(),
    )
}

/// The app ended, or does not answer, while the agent looks at it (US4.4,
/// US4.5). Nothing is started again by itself (US4.6).
fn app_line(app: &AppLine, id: &SessionId, shell: &WeakEntity<Shell>) -> AnyElement {
    let (name, terminal, again) = (app.name.clone(), app.terminal, id.clone());
    let output = button("check-output".into(), "Show Output", false)
        .on_click(act(shell, move |this, window, cx| {
            this.show_run_output(terminal, window, cx)
        }));
    let dismiss = id.clone();
    let close = close_button(shell, move |this, cx| this.dismiss_app_line(&dismiss, cx));
    let Some(exit) = &app.ended else {
        let url = format!("http://localhost:{}", app.port);
        let open = button("check-open".into(), "Open in Your Browser", false)
            .on_click(move |_, _, cx| cx.open_url(&url));
        return line(
            "check-silent",
            theme::WARNING,
            format!("localhost:{} does not answer", app.port),
            Some(format!("{name} runs, but nothing answers on its port.")),
            Some(close),
            vec![output, open],
        );
    };
    let how = match exit {
        ExitState::Code(code) => format!("It ended with code {code}"),
        ExitState::Signal(signal) => format!("It was ended by {signal}"),
    };
    let title = format!("{name} has stopped");
    let run = button("check-again".into(), "Run Again", false).on_click(act(
        shell,
        move |this, window, cx| {
            this.dismiss_app_line(&again, cx);
            this.run_command(&again, &name, window, cx)
        },
    ));
    line(
        "check-ended",
        theme::DANGER,
        title,
        Some(format!("{how} while the agent was looking at it.")),
        Some(close),
        vec![output, run],
    )
}

fn close_card(id: &SessionId, shell: &WeakEntity<Shell>) -> Stateful<Div> {
    let id = id.clone();
    close_button(shell, move |this, cx| {
        this.close_check(&id, cx);
    })
}

fn close_button(
    shell: &WeakEntity<Shell>,
    close: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
) -> Stateful<Div> {
    div()
        .id("check-dismiss")
        .flex_none()
        .cursor_pointer()
        .aria_label("Dismiss")
        .child(codicon(
            Codicon::Close,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .on_click(act(shell, move |this, _, cx| close(this, cx)))
}

fn raised(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_INPUT))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .text_size(theme::text(theme::TEXT_BASE))
        .shadow_lg()
}

/// A sign, a title with a line under it, and what can be done (design card
/// 9).
fn line(
    id: &'static str,
    tint: u32,
    title: String,
    detail: Option<String>,
    close: Option<Stateful<Div>>,
    actions: Vec<Stateful<Div>>,
) -> AnyElement {
    let sign = match tint {
        theme::DANGER => Codicon::Error,
        _ => Codicon::Warning,
    };
    let label = match &detail {
        Some(detail) => format!("{title}. {detail}"),
        None => title.clone(),
    };
    // One line has its button beside it.
    let (beside, under) = match detail {
        Some(_) => (Vec::new(), actions),
        None => (actions, Vec::new()),
    };
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .text_size(theme::text(theme::TEXT_BASE))
        .aria_label(label)
        .child(
            div()
                .flex()
                .items_start()
                .gap(size(theme::SPACE_10))
                .when(detail.is_none(), |d| d.items_center())
                .child(div().flex_none().pt(size(theme::SPACE_2)).child(codicon(
                    sign,
                    theme::ICON_SIZE_SMALL,
                    tint,
                )))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(SharedString::from(title)),
                        )
                        .children(detail.map(|detail| {
                            div()
                                .text_size(theme::text(theme::TEXT_MCP_ADD))
                                .text_color(color(theme::MUTED))
                                .child(SharedString::from(detail))
                        })),
                )
                .children(beside.into_iter().map(|b| b.test_support()))
                .children(close.map(|b| b.test_support())),
        )
        .when(!under.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .justify_end()
                    .flex_wrap()
                    .gap(size(theme::SPACE_8))
                    .children(under.into_iter().map(|b| b.test_support())),
            )
        })
        .test_support()
        .into_any_element()
}
