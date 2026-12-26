//! The agents' options before a session has them, and a choice the agent did
//! not take (`085`).

use std::path::Path;

use coris_agent::{
    Choice, ConfigChoice, OutgoingMessage, OwnControl, SessionEvent, SessionId, SessionState,
    SlashCommand, shown_options,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, IntoElement as _, ParentElement as _, Styled as _,
    Window, div,
};

use super::{AgentSessions, AgentSessionsEvent, SessionView};
use crate::windows::AgentAccount;
use crate::{Shell, theme};

/// What a draft knows of its agent's options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftOptions {
    /// The agent starts, and no list of an earlier time is known.
    Reading,
    /// Nothing to choose.
    None,
    Known(Vec<ConfigChoice>),
}

/// A choice the agent did not take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub name: String,
    pub reason: String,
    /// A message waited for it, and is in the composer again.
    pub unsent: bool,
}

impl Refused {
    pub fn line(&self, agent: &str) -> String {
        let name = &self.name;
        if self.unsent {
            format!("{agent} did not take {name}. Your message was not sent.")
        } else {
            format!("{agent} did not take {name}: {}", self.reason)
        }
    }
}

impl AgentSessions {
    /// The options each agent reported last, from the state database.
    pub fn set_last_options(&mut self, saved: Vec<(String, String)>) {
        self.last_options = saved
            .into_iter()
            .filter_map(|(agent, json)| Some((agent, serde_json::from_str(&json).ok()?)))
            .collect();
    }

    /// The options `agent_id` offers in `folder`: those of the session
    /// opened early for the draft, else those it reported last.
    pub fn draft_options(&self, agent_id: &str, folder: &Path) -> DraftOptions {
        let warm = self
            .warm
            .as_ref()
            .filter(|w| w.agent_id == agent_id && w.folder == folder);
        let live = warm.and_then(|w| w.config.as_ref());
        let known = match (live, warm.map(|w| &w.state)) {
            (Some(config), _) => Some(config),
            (None, Some(SessionState::Idle)) => return DraftOptions::None,
            (None, state) => match self.last_options.get(agent_id) {
                None if state == Some(&SessionState::Starting) => return DraftOptions::Reading,
                last => last,
            },
        };
        match known {
            Some(config) if !config.is_empty() => DraftOptions::Known(config.clone()),
            _ => DraftOptions::None,
        }
    }

    /// A draft's choice goes to its early session, so the menu shows what
    /// the agent offers with it.
    pub fn choose_in_draft(&self, agent_id: &str, folder: &Path, choice: &Choice) {
        if let Some(warm) = &self.warm
            && warm.agent_id == agent_id
            && warm.folder == folder
            && let Some((process, _)) = self.processes.get(agent_id)
        {
            process.set_config(&warm.id, choice.option.clone(), choice.value.clone());
        }
    }

    /// An event of the draft's early session, which holds no conversation.
    pub(super) fn warm_event(&mut self, event: SessionEvent, cx: &mut Context<Self>) {
        let Some(warm) = self.warm.as_mut() else {
            return;
        };
        let agent = warm.agent_id.clone();
        match event {
            SessionEvent::Commands(commands) => {
                let key = (agent, warm.folder.clone());
                self.warm_commands.insert(key, commands);
            }
            SessionEvent::State(state) => warm.state = state,
            SessionEvent::Caps(caps) => self.note_folder_caps(agent, caps),
            SessionEvent::Config(config) => {
                let config = shown_options(&config);
                // The first report is the agent's own, before any choice.
                if warm.config.replace(config.clone()).is_none()
                    && let Ok(json) = serde_json::to_string(&config)
                {
                    self.last_options.insert(agent.clone(), config);
                    cx.emit(AgentSessionsEvent::OptionsReported { agent, json });
                }
            }
            SessionEvent::ChoiceRefused { choice, reason } => {
                cx.emit(AgentSessionsEvent::DraftChoiceRefused {
                    agent,
                    choice,
                    reason,
                });
            }
            _ => return,
        }
        cx.notify();
    }

    /// A message that waited for a choice comes back: to the queue when it
    /// was a row of it, else to the composer with its attachments.
    pub(super) fn unsent(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        cx: &mut Context<Self>,
    ) {
        self.dirty.insert(id.clone());
        let Some(session) = self.session_mut(id) else {
            return;
        };
        // Not the user's words: they are not put in the message box (`074`).
        if message.fixing.is_some() {
            return;
        }
        if let Some(refused) = &mut session.refused {
            refused.unsent = true;
        }
        if let Some(row) = session.sending_row() {
            session.info.queue.send_failed(row);
            return;
        }
        for attachment in &message.attachments {
            session.next_attachment += 1;
            let mut attachment = attachment.clone();
            attachment.id = session.next_attachment;
            session.attachments.push(attachment);
        }
        session.fork_context = message.context.clone();
        cx.emit(AgentSessionsEvent::Draft {
            id: id.clone(),
            message: Box::new(message),
        });
    }
}

/// The control of Coris that `text` means with `agent`, which offers
/// `commands`; none where Coris has nothing to open.
pub(crate) fn own_control(
    agent: &str,
    text: &str,
    commands: &[SlashCommand],
    models: bool,
    cx: &App,
) -> Option<OwnControl> {
    let control = coris_agent::own_control(text, commands)?;
    let login = AgentAccount::get(agent, cx).map(|l| &l.offers);
    let there = match control {
        OwnControl::Model => models,
        OwnControl::Login => login.is_none_or(|o| !o.methods.is_empty()),
        OwnControl::Logout => login.is_none_or(|o| o.logout),
        OwnControl::Folders => true,
    };
    there.then_some(control)
}

impl SessionView {
    pub(super) fn own_control(&self, text: &str, cx: &App) -> Option<OwnControl> {
        let info = &self.info;
        let models = !shown_options(&info.config).is_empty();
        own_control(&info.agent_id, text, &info.commands, models, cx)
    }
}

/// "Claude Code has no /logout here. Coris has its own." over the composer
/// of a session, while the command stands in it.
pub(crate) fn own_line(session: &SessionView, cx: &Context<Shell>) -> Option<AnyElement> {
    let typed = session.own.as_ref()?;
    if session.composer.read(cx).value().trim() != typed {
        return None;
    }
    let control = session.own_control(typed, cx)?;
    let info = &session.info;
    let (id, agent) = (info.id.clone(), info.agent_id.clone());
    let composer = session.composer.clone();
    let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
        composer.update(cx, |c, cx| c.set_value("", window, cx));
        match control {
            // Of the side chat, when it was typed there.
            OwnControl::Model => this.open_model_menu(&id, window, cx),
            _ => this.open_own_control(control, &agent, window, cx),
        }
    });
    Some(
        div()
            .w_full()
            .max_w(theme::chat_width())
            .px(theme::size(theme::SPACE_24))
            .child(crate::composer::own_line(
                &info.agent_name,
                typed,
                control,
                open,
            ))
            .into_any_element(),
    )
}

impl Shell {
    /// Opens the control: of the draft, or of the session shown.
    pub(crate) fn open_own_control(
        &mut self,
        control: OwnControl,
        agent: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match control {
            OwnControl::Model => self.choose_model(window, cx),
            OwnControl::Login => self.log_in(agent, window, cx),
            OwnControl::Logout => self.confirm_log_out(agent, window, cx),
            OwnControl::Folders => self.open_folders(window, cx),
        }
    }
}
