//! Logging an agent in and out (`085` US3): the usage panel's ACCOUNT, the
//! ways to log in, and the question before logging out.
//!
//! The agent does both itself, in Coris's own folder: never in one of the
//! user's (FR-013). Coris sees no password, code or key, and logs out only
//! from the dialog's button (FR-012).

use std::path::Path;

use coris_agent::{AccountState, AgentEvent, LoginMethod};
use gpui_kit::{Context, FocusHandle, Window};

use super::{AgentSessions, AgentSessionsEvent};
use crate::Shell;
use crate::toast::{self, Toast};
use crate::windows::{AgentAccount, AgentLogin, Windows};

/// What came of a login or a logout, for the window that asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginNews {
    /// The agent said which ways to log in it has.
    Offers,
    /// Its process ended.
    Stopped(String),
    LoginFailed(String),
    LoggedOut,
    LogoutFailed(String),
}

/// The list of ways to log in to an agent, under its account.
pub(crate) struct LoginMenu {
    pub agent: String,
    pub focus: FocusHandle,
}

impl AgentSessions {
    /// Starts the agent when it does not run, in Coris's folder for agents.
    fn start_for_login(&mut self, agent: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let home = self.agents_dir.clone();
        std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
        self.ensure_process(agent, &home, None, cx)
    }

    /// Where logins run.
    fn login_folder(&self) -> &Path {
        &self.agents_dir
    }

    /// Asks a running agent who is logged in; starts none.
    pub fn refresh_account(&self, agent: &str) {
        if let Some((process, _)) = self.processes.get(agent)
            && process.is_running()
        {
            process.refresh_account();
        }
    }

    /// Logs in with a way the agent runs itself.
    pub fn authenticate(
        &mut self,
        agent: &str,
        method: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.start_for_login(agent, cx)?;
        self.logging_in.insert(agent.to_owned());
        self.processes[agent].0.authenticate(method.to_owned());
        Ok(())
    }

    /// Logs the account out on this computer: for the button of the dialog
    /// that asks, and for nothing else (FR-012).
    fn log_out(&mut self, agent: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.start_for_login(agent, cx)?;
        if self.logging_out.insert(agent.to_owned()) {
            self.processes[agent].0.logout();
        }
        Ok(())
    }

    /// A login in a terminal ended well: what the agent says next is news.
    fn login_ended(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.logged_in.insert(agent.to_owned());
        AgentAccount::change(agent, |login| login.logged_out = false, cx);
        self.refresh_account(agent);
    }

    /// The agent's process went away, maybe while it logged in or out.
    pub(super) fn login_interrupted(
        &mut self,
        agent: &str,
        reason: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let reason = reason.unwrap_or("The agent stopped.");
        if self.logging_out.remove(agent) {
            self.login_news(agent, LoginNews::LogoutFailed(reason.to_owned()), cx);
        }
        if self.logging_in.remove(agent) {
            self.login_news(agent, LoginNews::LoginFailed(reason.to_owned()), cx);
        }
        self.login_news(agent, LoginNews::Stopped(reason.to_owned()), cx);
    }

    fn login_news(&mut self, agent: &str, news: LoginNews, cx: &mut Context<Self>) {
        cx.emit(AgentSessionsEvent::Login {
            agent: agent.to_owned(),
            news,
        });
    }

    pub(super) fn account_event(
        &mut self,
        agent: &str,
        generation: u64,
        event: AgentEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AgentEvent::Logins(offers) => {
                let process = (cx.entity_id(), generation);
                AgentAccount::ready(agent, process, offers, cx);
                self.login_news(agent, LoginNews::Offers, cx);
            }
            AgentEvent::Account(state) => {
                let before = AgentAccount::get(agent, cx).map(|l| l.state.clone());
                let now_in = matches!(state, AccountState::LoggedIn(_));
                AgentAccount::change(agent, |login| login.state = state, cx);
                let news = self.logged_in.remove(agent) || before == Some(AccountState::LoggedOut);
                if now_in && news {
                    logged_in_everywhere(agent, cx);
                }
            }
            AgentEvent::LoginEnded(result) => {
                self.logging_in.remove(agent);
                match result {
                    Ok(()) => {
                        AgentAccount::change(agent, |login| login.logged_out = false, cx);
                        if reports(agent, cx) {
                            self.logged_in.insert(agent.to_owned());
                        } else {
                            logged_in_everywhere(agent, cx);
                        }
                    }
                    Err(reason) => self.login_news(agent, LoginNews::LoginFailed(reason), cx),
                }
            }
            AgentEvent::LogoutEnded(result) => {
                self.logging_out.remove(agent);
                let news = match result {
                    Ok(()) => {
                        AgentAccount::change(agent, |login| login.logged_out = true, cx);
                        LoginNews::LoggedOut
                    }
                    Err(reason) => LoginNews::LogoutFailed(reason),
                };
                self.login_news(agent, news, cx);
            }
            _ => {}
        }
    }

    /// The "Login needed" notices of `agent`'s sessions are done with.
    fn login_notices_done(&mut self, agent: &str, cx: &mut Context<Self>) {
        let mut done = Vec::new();
        for session in self.sessions.iter_mut() {
            if session.info.agent_id == agent && session.conversation.logged_in() {
                done.push(session.info.id.clone());
            }
        }
        for id in &done {
            self.mark_dirty(id);
        }
        if !done.is_empty() {
            cx.notify();
        }
    }
}

/// Whether `agent` says who is logged in.
fn reports(agent: &str, cx: &gpui_kit::App) -> bool {
    AgentAccount::get(agent, cx).is_some_and(|login| login.offers.account)
}

/// Every window's sessions with `agent` follow the login.
fn logged_in_everywhere(agent: &str, cx: &mut Context<AgentSessions>) {
    let agent = agent.to_owned();
    cx.defer(move |cx| {
        for agents in Windows::agents(cx) {
            agents.update(cx, |a, cx| a.login_notices_done(&agent, cx));
        }
    });
}

impl Shell {
    fn agent_name(&self, agent: &str, cx: &gpui_kit::App) -> String {
        let agents = self.agents.read(cx);
        let entry = agents.registry().get(agent);
        entry.map_or_else(|| agent.to_owned(), |e| e.definition.name.clone())
    }

    /// The agent the palette's Log In and Log Out are about: the panel's,
    /// else the one of the draft or the session shown, else the first
    /// installed one.
    pub(crate) fn agent_to_log_in(&self, cx: &gpui_kit::App) -> Option<String> {
        let agents = self.agents.read(cx);
        let installed = |id: &str| {
            let entry = agents.registry().get(id);
            entry.is_some_and(|e| e.acp().is_some())
        };
        let draft = self.draft.as_ref().filter(|_| self.draft_shown(cx));
        let shown = match draft {
            Some(draft) => draft.read(cx).agent.clone(),
            None => agents.selected().map(|s| s.info.agent_id.clone()),
        };
        let entries = agents.registry().entries().iter();
        self.agent_usage
            .clone()
            .into_iter()
            .chain(shown)
            .chain(entries.map(|e| e.definition.id.clone()))
            .find(|id| installed(id))
    }

    /// "Log In…" and "Switch…": the agent's ways to log in, or the only one
    /// at once. An agent that does not run is started to ask it.
    pub(crate) fn log_in(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(login) = AgentAccount::get(agent, cx) {
            let login = login.clone();
            return self.offer_logins(agent, login, window, cx);
        }
        let started = self.agents.update(cx, |a, cx| a.start_for_login(agent, cx));
        match started {
            Ok(()) => self.login_wanted = Some(agent.to_owned()),
            Err(reason) => self.login_failed(agent, reason, window, cx),
        }
    }

    fn offer_logins(
        &mut self,
        agent: &str,
        login: AgentLogin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match login.offers.methods.as_slice() {
            [] => {
                let name = self.agent_name(agent, cx);
                let text = format!("{name} has no way to log in from here");
                toast::show(Toast::note(text), window, cx);
            }
            [method] => self.log_in_with(agent, &method.clone(), window, cx),
            _ => {
                let focus = cx.focus_handle().tab_stop(true).tab_index(0);
                focus.focus(window, cx);
                self.agent_usage = Some(agent.to_owned());
                self.login_menu = Some(LoginMenu {
                    agent: agent.to_owned(),
                    focus,
                });
                cx.notify();
            }
        }
    }

    pub(crate) fn log_in_with(
        &mut self,
        agent: &str,
        method: &LoginMethod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.login_menu = None;
        if let Some(args) = &method.terminal_args {
            self.agent_usage = None;
            self.login_in_terminal(agent, args.clone(), window, cx);
            return;
        }
        let started = self
            .agents
            .update(cx, |a, cx| a.authenticate(agent, &method.id, cx));
        if let Err(reason) = started {
            self.login_failed(agent, reason, window, cx);
        }
        cx.notify();
    }

    /// A login method that runs in a terminal: the agent's command with the
    /// method's arguments (`027` R9), in Coris's own folder. Coris never sees
    /// the secret.
    fn login_in_terminal(
        &mut self,
        agent: &str,
        args: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(entry) = agents.registry().get(agent) else {
            return;
        };
        let Some(acp) = entry.acp() else {
            return;
        };
        let folder = agents.login_folder().to_path_buf();
        if let Err(e) = std::fs::create_dir_all(&folder) {
            return self.login_failed(agent, e.to_string(), window, cx);
        }
        let command = coris_terminal::SpawnCommand {
            program: Some(acp.program.to_string_lossy().into_owned()),
            args: acp.args.iter().cloned().chain(args).collect(),
            cwd: Some(folder),
            env: entry.definition.env.clone(),
            shell: false,
            tap: None,
        };
        let Some(pane) = self.open_terminal_with(command, window, cx) else {
            return;
        };
        // A clean end closes the terminal, any other leaves it open.
        let (ended, failed) = (agent.to_owned(), agent.to_owned());
        cx.observe_release(&pane, move |this, pane, cx| {
            let clean = pane.terminal.exit() == Some(coris_terminal::ExitState::Code(0));
            this.agents.update(cx, |a, cx| match clean {
                true => a.login_ended(&ended, cx),
                false => a.refresh_account(&ended),
            });
        })
        .detach();
        let mut over = false;
        cx.observe(&pane, move |this, pane, cx| {
            if !over && pane.read(cx).terminal.exit().is_some() {
                over = true;
                this.agents.read(cx).refresh_account(&failed);
            }
        })
        .detach();
    }

    /// "Log Out…": asks, with how many sessions it may stop (US3.5).
    pub(crate) fn confirm_log_out(
        &mut self,
        agent: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let working: usize = Windows::agents(cx)
            .iter()
            .map(|agents| agents.read(cx).working_with(agent))
            .sum();
        let shell = cx.weak_entity();
        let id = agent.to_owned();
        crate::dialog::log_out(
            &self.agent_name(agent, cx),
            working,
            std::rc::Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        let started = this.agents.update(cx, |a, cx| a.log_out(&id, cx));
                        if let Err(reason) = started {
                            this.log_out_failed(&id, reason, window, cx);
                        }
                    })
                    .ok();
            }),
            window,
            cx,
        );
    }

    pub(super) fn on_login_news(
        &mut self,
        agent: &str,
        news: &LoginNews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match news {
            LoginNews::Offers => {
                if self.login_wanted.as_deref() != Some(agent) {
                    return;
                }
                self.login_wanted = None;
                if let Some(login) = AgentAccount::get(agent, cx).cloned() {
                    self.offer_logins(agent, login, window, cx);
                }
            }
            LoginNews::Stopped(reason) => {
                if self
                    .login_wanted
                    .take_if(|wanted| wanted == agent)
                    .is_some()
                {
                    self.login_failed(agent, reason.clone(), window, cx);
                }
            }
            LoginNews::LoginFailed(reason) => {
                self.login_failed(agent, reason.clone(), window, cx);
            }
            // The panel shows it when the agent reports its account.
            LoginNews::LoggedOut if reports(agent, cx) => {}
            LoginNews::LoggedOut => {
                let text = format!("Logged out of {}", self.agent_name(agent, cx));
                toast::show(Toast::done(text), window, cx);
            }
            LoginNews::LogoutFailed(reason) => {
                self.log_out_failed(agent, reason.clone(), window, cx)
            }
        }
    }

    fn login_failed(
        &mut self,
        agent: &str,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = format!("{} could not log in", self.agent_name(agent, cx));
        toast::show(Toast::error(text).detail(reason), window, cx);
    }

    /// "Try Again" asks again: only the dialog logs out (FR-012).
    fn log_out_failed(
        &mut self,
        agent: &str,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = format!("{} could not log out", self.agent_name(agent, cx));
        let (shell, id) = (cx.weak_entity(), agent.to_owned());
        let again = std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui_kit::App| {
            shell
                .update(cx, |this, cx| this.confirm_log_out(&id, window, cx))
                .ok();
        });
        toast::show(
            Toast::error(text).detail(reason).action("Try Again", again),
            window,
            cx,
        );
    }
}
