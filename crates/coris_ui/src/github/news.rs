//! What a read of a pull request brought that the user did not know
//! (`074` US4): a line in the chat of its sessions, and one notification of
//! the system. What is new is decided in `coris_agent::pull_request`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use coris_agent::pull_request::{News, told};
use coris_agent::{Entry, SessionId, SessionState};
use coris_git::github::PullRequest;
use coris_settings::Scope;
use gpui_kit::{App, AppContext as _, Context, Window};

use crate::Shell;
use crate::agent_sessions::AgentSessions;
use crate::general_view::Notice;
use crate::windows::Windows;

/// One pull request, as it was just read.
pub(super) struct Read {
    pub roots: BTreeSet<PathBuf>,
    pub pr: Rc<PullRequest>,
    /// Its branch was read before since Coris started. What stood there at
    /// the start is no reason to call the user (US4.3).
    pub seen: bool,
}

pub(super) fn tell(read: &[Read], cx: &mut App) {
    for read in read {
        let mut called = !read.seen;
        for (window, shell) in Windows::shells(cx) {
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.pull_read(read, &mut called, window, cx)
                })
            })
            .ok();
        }
    }
}

impl Shell {
    fn pull_read(
        &mut self,
        read: &Read,
        called: &mut bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let news = self.agents.update(cx, |a, cx| a.pull_read(read, cx));
        let settings = self.settings.resolve_at(Scope::User).notifications;
        for (id, title, news) in news {
            let says: Vec<String> = news.iter().filter_map(News::notice).collect();
            if *called || says.is_empty() {
                continue;
            }
            // Several sessions can share the branch: the first one calls.
            *called = true;
            if settings.pull_request.allows(window.is_window_active()) {
                (self.general.notifier)(Notice {
                    title: says.join(". "),
                    body: format!("#{} \u{b7} {title}", read.pr.number),
                    sound: settings.sound,
                    session: id,
                    allow_once: None,
                });
            }
        }
    }
}

impl AgentSessions {
    /// Compares `read` with what its sessions were told, and tells them.
    fn pull_read(
        &mut self,
        read: &Read,
        cx: &mut Context<Self>,
    ) -> Vec<(SessionId, String, Vec<News>)> {
        let pr = &read.pr;
        let of: Vec<SessionId> = self
            .sessions()
            .iter()
            .map(|s| &s.info)
            .filter(|i| read.roots.contains(i.workdir.dir()))
            .filter(|i| !i.done && !i.closed && !i.read_only)
            // Its transcript is about to change hands: the next read tells.
            .filter(|i| i.state != SessionState::Starting)
            .map(|i| i.id.clone())
            .collect();
        let mut all = Vec::new();
        for id in of {
            let Some(session) = self.session_mut(&id) else {
                continue;
            };
            let (saved, news) = told(session.info.pull_request.as_ref(), pr);
            if session.info.pull_request.as_ref() == Some(&saved) {
                continue;
            }
            session.info.pull_request = Some(saved);
            let (title, connected) = (session.info.title.clone(), session.info.connected);
            let at = pr.ended_at.unwrap_or(pr.read_at);
            for line in news.iter().filter_map(|n| n.line(pr.number, at)) {
                match self.process_of(&id).filter(|_| connected) {
                    Some(process) => process.note(&id, line),
                    None => {
                        if let Some(session) = self.session_mut(&id) {
                            session.push_local(Entry::PullRequest(line));
                        }
                    }
                }
            }
            self.mark_dirty(&id);
            cx.notify();
            all.push((id, title, news));
        }
        all
    }
}
