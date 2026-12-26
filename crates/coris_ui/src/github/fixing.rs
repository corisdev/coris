//! "Fix failing checks" (`074` US5, US8; `PullRequest.dc.html` cards 5 and
//! 12): the switch of a session, and what its rules in
//! `coris_agent::pull_request` need to know. Whether a try is due is looked
//! at after each read and each tick.

use std::path::Path;
use std::rc::Rc;

use coris_agent::pull_request::{Fixing, Next, PrLineKind, Seen, TRIES, Why};
use coris_agent::{RunMode, SessionId, SessionState};
use coris_git::github::{Check, Log, PullRequest};
use coris_settings::Scope;
use gpui_kit::{App, AppContext as _, Context, Window};

use super::{GitHub, fresh_logs, github};
use crate::Shell;
use crate::agent_sessions::{AgentSessions, SessionView};
use crate::windows::Windows;

/// The switch of one session, while it is on.
pub struct On {
    pub(super) rules: Fixing,
    number: u64,
    /// The step in which the turn of a try had ended.
    ended: Option<u64>,
    /// The commit that was pushed last when the try was sent.
    pushed: Option<String>,
    /// The checks whose logs are read, and what that brought.
    logs: Option<Logs>,
}

/// The logs of the checks `of`; none while they are read.
struct Logs {
    of: Vec<Check>,
    read: Option<Vec<Option<Log>>>,
}

impl On {
    /// A turn of the session ended.
    pub(crate) fn end_turn(&mut self, stopped: bool) {
        self.rules.end_turn(stopped);
    }

    /// "On for #128 · 1 of 3 tries used".
    pub(super) fn text(&self) -> String {
        format!(
            "On for #{} \u{b7} {} of {TRIES} tries used",
            self.number,
            self.rules.tries()
        )
    }
}

/// The session that has it on for `pr`: one of those on the branch.
pub(super) fn session_of(pr: &PullRequest, cx: &App) -> Option<SessionId> {
    let github = cx.try_global::<GitHub>()?;
    github.fixing.get(&pr.id).cloned()
}

/// Looks at every session that has it on, in all windows.
pub(super) fn look(cx: &mut App) {
    let mut on = std::collections::BTreeMap::new();
    for (window, shell) in Windows::shells(cx) {
        let of: Vec<SessionId> = shell
            .read(cx)
            .agents
            .read(cx)
            .sessions()
            .iter()
            .filter(|s| s.fixing.is_some())
            .map(|s| s.info.id.clone())
            .collect();
        for id in of {
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |shell, cx| shell.look_at_fixing(&id, window, cx))
            })
            .ok();
            let still = shell.read(cx).agents.read(cx).session(&id);
            if let Some(fixing) = still.and_then(|s| s.fixing.as_ref()) {
                on.insert(fixing.rules.id().to_owned(), id);
            }
        }
    }
    if let Some(github) = github(cx) {
        github.fixing = on;
    }
}

/// The turn of a try ended: whether something was pushed is looked at, then
/// it is read again.
fn read_after_turn(root: &Path, cx: &mut App) -> Option<u64> {
    let github = github(cx)?;
    github.places_at = None;
    super::read_again(root, |_| {}, cx)
}

impl Shell {
    /// The user turned the switch on.
    pub(super) fn turn_on_fixing(
        &mut self,
        id: &SessionId,
        pr: &PullRequest,
        cx: &mut Context<Self>,
    ) {
        if session_of(pr, cx).is_some() {
            return;
        }
        self.agents.update(cx, |a, cx| {
            if let Some(session) = a.session_mut(id) {
                session.fixing = Some(On {
                    rules: Fixing::new(pr),
                    number: pr.number,
                    ended: None,
                    pushed: None,
                    logs: None,
                });
                cx.notify();
            }
        });
        if let Some(github) = github(cx) {
            github.fixing.insert(pr.id.clone(), id.clone());
        }
        cx.defer(look);
    }

    pub(super) fn turn_off_fixing(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let off = self.agents.update(cx, |a, cx| {
            cx.notify();
            a.session_mut(id).and_then(|s| s.fixing.take())
        });
        if let (Some(off), Some(github)) = (off, github(cx)) {
            github.fixing.remove(off.rules.id());
        }
    }

    fn look_at_fixing(&mut self, id: &SessionId, window: &Window, cx: &mut Context<Self>) {
        let agents = self.agents.clone();
        let Some(session) = agents.read(cx).session(id) else {
            return;
        };
        let Some(on) = &session.fixing else {
            return;
        };
        let root = session.info.workdir.dir().to_path_buf();
        let (pr, read, placed, pushed) = match cx.try_global::<GitHub>().and_then(|g| {
            let place = g.places.get(&root)?.as_ref()?;
            let (_, branch) = g.at(&root)?;
            Some((branch, g.placed, place.pushed.clone()))
        }) {
            Some((branch, placed, pushed)) => (branch.pr.clone(), branch.read_step, placed, pushed),
            None => (None, 0, 0, None),
        };
        // The end of a try's turn is looked into once.
        if on.rules.turn_ended() && on.ended.is_none() {
            let id = id.clone();
            return cx.defer(move |cx| {
                let step = read_after_turn(&root, cx);
                agents.update(cx, |a, _| {
                    if let Some(on) = a.session_mut(&id).and_then(|s| s.fixing.as_mut()) {
                        on.ended = step;
                    }
                });
            });
        }
        // GitHub can take a moment to show a commit that was pushed.
        let same = pr
            .as_ref()
            .is_some_and(|pr| pushed.as_ref() == Some(&pr.head.commit));
        let read_since =
            on.ended.is_some_and(|at| read > at && placed > at) && (same || pushed == on.pushed);
        let failed = pr.as_ref().map(|pr| Fixing::failed(pr)).unwrap_or_default();
        let logs = on.logs.as_ref().filter(|l| l.of == failed);
        let next = on.rules.next(&Seen {
            pr: pr.as_deref(),
            read_since,
            logs: logs.and_then(|l| l.read.as_deref()),
            busy: is_busy(agents.read(cx), session, cx),
        });
        match next {
            Next::Wait | Next::Nothing => {}
            Next::ReadLogs if logs.is_some() => {}
            Next::ReadLogs => {
                if let Some(pr) = pr {
                    self.read_logs(id, pr, failed, cx);
                }
            }
            Next::Send(due) => {
                let id = id.clone();
                agents.update(cx, |a, cx| {
                    // What keeps it from being sent is looked at again.
                    if a.send_message(&id, due.message.clone(), false, cx).is_ok()
                        && let Some(on) = a.session_mut(&id).and_then(|s| s.fixing.as_mut())
                    {
                        on.rules.sent(*due);
                        (on.ended, on.pushed) = (None, pushed);
                        // The next failure has logs of its own.
                        on.logs = None;
                    }
                });
            }
            Next::Over(why) => self.end_fixing(id, why, window, cx),
        }
    }

    /// The ends of the logs of `failed`, which the message holds and the
    /// next try is compared with.
    fn read_logs(
        &mut self,
        id: &SessionId,
        pr: Rc<PullRequest>,
        failed: Vec<Check>,
        cx: &mut Context<Self>,
    ) {
        let Some(read) = fresh_logs(&pr, failed.clone(), cx) else {
            return;
        };
        let agents = self.agents.clone();
        agents.update(cx, |a, _| {
            if let Some(on) = a.session_mut(id).and_then(|s| s.fixing.as_mut()) {
                on.logs = Some(Logs {
                    of: failed.clone(),
                    read: None,
                });
            }
        });
        let id = id.clone();
        cx.spawn(async move |_, cx| {
            let logs = read.await;
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    let on = a.session_mut(&id).and_then(|s| s.fixing.as_mut());
                    let mine = on.and_then(|on| on.logs.as_mut());
                    if let Some(mine) = mine.filter(|l| l.of == failed) {
                        mine.read = Some(logs);
                    }
                });
                look(cx);
            });
        })
        .detach();
    }

    /// It switches itself off, and says why where the user has to know.
    fn end_fixing(&mut self, id: &SessionId, why: Why, window: &Window, cx: &mut Context<Self>) {
        let number = self.agents.update(cx, |a, cx| {
            let session = a.session_mut(id)?;
            let off = session.fixing.take()?;
            session.pull_waits |= why.needs_you();
            if why != Why::Gone {
                let at = coris_agent::now_millis();
                a.pull_line(id, off.number, at, PrLineKind::FixingEnded(why));
            }
            cx.notify();
            Some(off.number)
        });
        if let Some(number) = number.filter(|_| why.needs_you()) {
            self.notify_pull(id, number, "Fix failing checks went off", window, cx);
        }
    }

    /// One system notification about a session's pull request, where the
    /// settings allow it.
    pub(super) fn notify_pull(
        &self,
        id: &SessionId,
        number: u64,
        says: &str,
        window: &Window,
        cx: &App,
    ) {
        let settings = self.settings.resolve_at(Scope::User).notifications;
        let session = self.agents.read(cx).session(id);
        if let Some(session) = session
            && settings.pull_request.allows(window.is_window_active())
        {
            (self.general.notifier)(crate::general_view::Notice {
                title: says.to_owned(),
                body: format!("#{number} \u{b7} {}", session.info.title),
                sound: settings.sound,
                session: id.clone(),
                allow_once: None,
            });
        }
    }
}

/// The session cannot take a message now, or something in it is for the
/// user (US5.3).
fn is_busy(agents: &AgentSessions, session: &SessionView, cx: &App) -> bool {
    let info = &session.info;
    info.state != SessionState::Idle
        || info.run_mode != RunMode::Chat
        || info.in_terminal
        || session.setup.as_ref().is_some_and(|s| !s.setup.is_done())
        || session.pending_request().is_some()
        || session.pending_question().is_some()
        || agents.waiting_call(&info.id).is_some()
        || !info.queue.is_empty()
        || !session.attachments.is_empty()
        || !session.composer.read(cx).value().trim().is_empty()
}
