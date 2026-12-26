//! Whether an agent may start with what its folder brings (`091`): a session
//! whose folder brings something the user has not answered for opens without
//! any of it, and gets no message until they have.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use coris_agent::mcp::{Brings, McpLaunch};
use coris_agent::{OutgoingMessage, QueueKind, RunMode, SessionId};
use coris_project::brings::{self, Agent, Answers, Contents, Verdict};
use gpui_kit::Context;

use super::{AgentSessions, AgentSessionsEvent, CODEX, SessionView};

/// The agents whose files Coris knows. The others are not asked about.
fn known(agent_id: &str) -> Option<Agent> {
    match agent_id {
        "claude-code" => Some(Agent::Claude),
        CODEX => Some(Agent::Codex),
        _ => None,
    }
}

/// A folder of a session, and where in it the agent works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The workspace folder or the added one: whose trust and answers count.
    pub folder: PathBuf,
    pub dir: PathBuf,
}

/// The folders with skills below `place`; `below` are those of its folder,
/// and in a worktree the same ones count.
pub(crate) fn below_in(below: &[PathBuf], place: &Place) -> Vec<PathBuf> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let (folder, dir) = (real(&place.folder), real(&place.dir));
    let inside = below.iter().filter_map(|b| b.strip_prefix(&folder).ok());
    inside.map(|b| dir.join(b)).collect()
}

/// What a session was opened with. Another one: it is opened again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Opened {
    /// Its folder's settings count.
    pub(super) with: bool,
    /// By folder.
    digests: BTreeMap<PathBuf, String>,
}

impl Opened {
    /// A folder that came or left does not count: the agent knows of it.
    fn differs(&self, now: &Self) -> bool {
        let changed = |(folder, digest)| now.digests.get(folder).is_some_and(|d| d != digest);
        self.with != now.with || self.digests.iter().any(changed)
    }
}

/// What of a session's folders does not count, for the line over its message
/// box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brought {
    pub place: Place,
    /// The user has not answered yet.
    pub asks: bool,
    /// They never saw what this folder brings.
    pub never: bool,
    /// "1 hook, 1 server".
    pub counts: String,
}

/// What the folders of a session bring now, and the answers to it.
struct Look {
    /// `Ask` when any folder asks.
    verdict: Verdict,
    /// One that asks, else one whose contents were declined.
    brought: Option<Brought>,
    /// Added folders the user declined.
    declined: Vec<PathBuf>,
    opened: Opened,
    /// See [`McpLaunch::guarded`], and the same as whole paths.
    guarded: (Vec<String>, Vec<PathBuf>),
    brings: Option<Brings>,
}

/// The question a session waits for.
#[derive(Debug, Default)]
pub struct Review {
    /// Messages of the user, sent once there is an answer.
    held: Vec<OutgoingMessage>,
    /// The failed message to send again.
    retry: Option<usize>,
    /// Its queue goes on after the answer.
    queue: bool,
}

/// One folder for [`Brings`], which runs on another thread.
struct Asked {
    place: Place,
    below: Vec<PathBuf>,
    answers: Answers,
}

impl Asked {
    fn read(&self) -> Contents {
        brings::read(&self.place.dir, &self.place.folder, &self.below)
    }
}

impl AgentSessions {
    /// The answers for each open folder, by its root. Set before the
    /// policies, which open sessions follow.
    pub fn set_answers(&mut self, answers: BTreeMap<PathBuf, Answers>) {
        self.answers = answers;
    }

    /// The folders with skills below each open one.
    pub fn set_below(&mut self, below: BTreeMap<PathBuf, Vec<PathBuf>>, cx: &mut Context<Self>) {
        self.below = below;
        self.look_at_sessions(cx);
    }

    fn asked(&self, place: Place) -> Asked {
        let added = self.added.get(&place.folder).map(|a| &a.answers);
        let answers = self.answers.get(&place.folder).or(added);
        Asked {
            answers: answers.cloned().unwrap_or_default(),
            below: below_in(
                self.below.get(&place.folder).map_or(&[], Vec::as_slice),
                &place,
            ),
            place,
        }
    }

    /// Whether `agent_id` may be given what its folders bring: `own`, where
    /// it works, and `added` ones that are trusted.
    fn look(&self, agent_id: &str, own: Place, added: &[PathBuf]) -> Look {
        let mut look = Look {
            verdict: Verdict::Without,
            brought: None,
            declined: Vec::new(),
            opened: Opened::default(),
            guarded: Default::default(),
            brings: None,
        };
        if self.is_restricted(&own.folder) {
            return look;
        }
        look.verdict = Verdict::Allowed;
        look.opened.with = true;
        let Some(agent) = known(agent_id) else {
            return look;
        };
        let own_dir = own.dir.clone();
        let added = added.iter().map(|folder| Place {
            folder: folder.clone(),
            dir: folder.clone(),
        });
        let mut allowed = Vec::new();
        for place in std::iter::once(own).chain(added) {
            let is_own = place.dir == own_dir;
            let asked = self.asked(place);
            let contents = asked.read();
            let verdict = brings::judge(&contents, &asked.answers, agent);
            let brought = || Brought {
                place: asked.place.clone(),
                asks: verdict == Verdict::Ask,
                never: asked.answers.is_empty(),
                counts: crate::folder_contents::list::counts(contents.for_agent(agent)),
            };
            match verdict {
                Verdict::Ask => {
                    if look.verdict != Verdict::Ask {
                        look.brought = Some(brought());
                    }
                    look.verdict = Verdict::Ask;
                    look.opened.with = false;
                }
                Verdict::Without if is_own => {
                    look.brought = Some(brought());
                    look.verdict = Verdict::Without;
                    look.opened.with = false;
                    // The agent then reads nothing of the added ones either.
                    return look;
                }
                Verdict::Without => {
                    look.brought.get_or_insert_with(brought);
                    look.declined.push(asked.place.folder);
                }
                Verdict::Allowed => {
                    let digest = contents.digest(agent);
                    let digests = &mut look.opened.digests;
                    digests.insert(asked.place.folder.clone(), digest);
                    let guarded = brings::guarded(&contents);
                    let paths = guarded.iter().map(|g| contents.root.join(g));
                    look.guarded.1.extend(paths);
                    look.guarded.0.extend(guarded);
                    allowed.push(asked);
                }
            }
        }
        if look.verdict == Verdict::Allowed {
            look.brings = Some(Brings::new(agent != Agent::Codex, move || {
                let mut guarded = Vec::new();
                for asked in &allowed {
                    let contents = asked.read();
                    if brings::judge(&contents, &asked.answers, agent) != Verdict::Allowed {
                        return None;
                    }
                    guarded.extend(brings::guarded(&contents));
                }
                Some(guarded)
            }));
        }
        look
    }

    fn look_of(&self, id: &SessionId) -> Option<Look> {
        let info = &self.session(id)?.info;
        self.look_with(id, info.extra_folders.clone())
    }

    /// `folders`: those it works in beside its own.
    fn look_with(&self, id: &SessionId, mut folders: Vec<PathBuf>) -> Option<Look> {
        let info = &self.session(id)?.info;
        let place = Place {
            folder: info.folder.clone(),
            dir: info.workdir.dir().to_path_buf(),
        };
        folders.retain(|f| self.trusts(f));
        Some(self.look(&info.agent_id, place, &folders))
    }

    /// Whether what `folder` brings may count for `agent_id`, in `dir`.
    pub(super) fn may_bring(&self, agent_id: &str, folder: &Path, dir: &Path) -> bool {
        let place = Place {
            folder: folder.to_path_buf(),
            dir: dir.to_path_buf(),
        };
        self.look(agent_id, place, &[]).opened.with
    }

    /// Whether a session about to start has to wait for the user's answer.
    pub(super) fn would_ask(
        &self,
        agent_id: &str,
        folder: &Path,
        dir: &Path,
        added: &[PathBuf],
    ) -> bool {
        let place = Place {
            folder: folder.to_path_buf(),
            dir: dir.to_path_buf(),
        };
        self.look(agent_id, place, added).verdict == Verdict::Ask
    }

    /// Adds to `launch` what the folders of `id` bring; the session is about
    /// to be opened with it. The added folders the user declined leave.
    pub(super) fn add_what_it_brings(&mut self, id: &SessionId, launch: &mut McpLaunch) {
        let Some(folders) = self.session(id).map(|s| s.folders_next().to_vec()) else {
            return;
        };
        let Some(look) = self.look_with(id, folders) else {
            return;
        };
        look.tell(launch);
        if let Some(session) = self.session_mut(id) {
            session.opened = look.opened;
            session.guarded = look.guarded.1;
            session.declined = look.declined;
            session.brought = look.brought;
        }
    }

    /// The same for a session that opens in `folder` and is never listed.
    pub(super) fn hidden_launch(&self, agent_id: &str, folder: &Path, dir: &Path) -> McpLaunch {
        let place = Place {
            folder: folder.to_path_buf(),
            dir: dir.to_path_buf(),
        };
        let mut launch = McpLaunch::default();
        self.look(agent_id, place, &[]).tell(&mut launch);
        launch
    }

    /// Which folder's settings count for Codex, as opened and as the disk
    /// names it: those of the window, of its sessions, and of `opens`, the
    /// folder and the place of a session about to open.
    pub(super) fn codex_trust(&self, opens: Option<(&Path, &Path)>) -> BTreeMap<PathBuf, bool> {
        let codex = self.sessions.iter().map(|s| &s.info);
        let codex = codex.filter(|i| i.agent_id == CODEX && i.run_mode == RunMode::Chat);
        let sessions = codex.map(|i| (i.folder.as_path(), i.workdir.dir()));
        let folders = self.policies.keys().map(|root| (&**root, &**root));
        let mut trust = BTreeMap::new();
        for (folder, dir) in folders.chain(sessions).chain(opens) {
            if trust.contains_key(dir) {
                continue;
            }
            let may = self.may_bring(CODEX, folder, dir);
            trust.insert(dir.to_path_buf(), may);
            if let Ok(real) = dir.canonicalize() {
                trust.insert(real, may);
            }
        }
        trust
    }

    /// Whether a session is to be opened again, and with the folder's
    /// settings. `None` while the user is still to be asked.
    pub(super) fn opened_otherwise(&self, id: &SessionId) -> Option<(bool, bool)> {
        let look = self.look_of(id)?;
        let session = self.session(id)?;
        let differs = session.opened.differs(&look.opened);
        (look.verdict != Verdict::Ask).then_some((differs, look.opened.with))
    }

    /// Tells the driver, which may open a session again by itself, what its
    /// folders bring once it works in `folders` too.
    pub(super) fn tell_again(&self, id: &SessionId, folders: Vec<PathBuf>) {
        if let Some(look) = self.look_with(id, folders)
            && let Some(process) = self.process_of(id)
        {
            let mut launch = self.launch_of(id);
            look.tell(&mut launch);
            process.set_mcp(id, launch);
        }
    }

    /// Keeps `message` until the user has answered for what the session's
    /// folder brings. `None` when it was kept, or sent after those that were.
    pub(super) fn hold(
        &mut self,
        id: &SessionId,
        message: OutgoingMessage,
        cx: &mut Context<Self>,
    ) -> Option<OutgoingMessage> {
        let asks = self.asks(id);
        let users = message.is_users();
        // The first message of a split's part was approved with the split.
        let here = users && message.proposed_by.is_none();
        let session = self.session_mut(id)?;
        if !asks && session.asked.is_none() {
            return Some(message);
        }
        if users {
            session.asked.get_or_insert_default().held.push(message);
        } else {
            // It stays one of the queue, whatever the user answers.
            let row = session.info.queue.push(message, QueueKind::AfterTurn);
            session.info.queue.move_to(row, 0);
            session.queue_waits(row);
            self.dirty.insert(id.clone());
        }
        if !asks {
            self.go_on(id, cx);
        } else if here {
            cx.emit(AgentSessionsEvent::ReviewNeeded(id.clone()));
        }
        cx.notify();
        None
    }

    /// Whether the session has to wait for the user's answer; the question
    /// then shows.
    fn asks(&mut self, id: &SessionId) -> bool {
        let Some(look) = self.look_of(id) else {
            return false;
        };
        let asks = look.verdict == Verdict::Ask;
        if let Some(session) = self.session_mut(id) {
            session.brought = look.brought;
            if asks {
                session.asked.get_or_insert_default();
            }
        }
        asks
    }

    /// The folder "Review…" asks about: read now, as the files may have
    /// changed since the line showed.
    pub fn place_to_review(&self, id: &SessionId) -> Option<Place> {
        self.look_of(id)?.brought.map(|b| b.place)
    }

    /// A row of the queue that would go out now waits for the answer, if
    /// there has to be one.
    pub(super) fn hold_queue(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        if !self.asks(id) {
            return false;
        }
        if let Some(session) = self.session_mut(id)
            && let Some(row) = session.sending_row()
        {
            session.queue_waits(row);
            self.dirty.insert(id.clone());
        }
        cx.notify();
        true
    }

    /// The same for the failed message `entry`.
    pub(super) fn hold_retry(
        &mut self,
        id: &SessionId,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.asks(id) {
            return false;
        }
        if let Some(asked) = self.session_mut(id).and_then(|s| s.asked.as_mut()) {
            asked.retry = Some(entry);
        }
        cx.emit(AgentSessionsEvent::ReviewNeeded(id.clone()));
        cx.notify();
        true
    }

    /// Looks again at what the folders of the sessions bring that show it:
    /// after an answer, or when files changed.
    pub(super) fn look_at_sessions(&mut self, cx: &mut Context<Self>) {
        let side = self.side.values().map(|s| &s.view);
        let sessions = self.sessions.iter().chain(side);
        let shown = |s: &&SessionView| {
            let selected = self.selected.as_ref() == Some(&s.info.id);
            selected || s.brought.is_some() || s.asked.is_some()
        };
        let ids: Vec<SessionId> = sessions.filter(shown).map(|s| s.info.id.clone()).collect();
        for id in ids {
            self.look_at_session(&id, cx);
        }
    }

    /// The line over the message box follows the files; a session that
    /// waited goes on.
    pub(super) fn look_at_session(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(look) = self.look_of(id) else {
            return;
        };
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let goes_on = session.asked.is_some() && look.verdict != Verdict::Ask;
        if session.brought != look.brought {
            session.brought = look.brought;
            cx.notify();
        }
        if goes_on {
            self.go_on(id, cx);
        }
    }

    fn go_on(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let Some(asked) = self.session_mut(id).and_then(|s| s.asked.take()) else {
            return;
        };
        let first = asked.held.is_empty() && asked.retry.is_none();
        if let Some(entry) = asked.retry {
            self.retry(id, entry, cx);
        }
        for message in asked.held {
            if let Err(text) = self.send_message(id, message, false, cx) {
                cx.emit(AgentSessionsEvent::Notice { error: true, text });
            }
        }
        if asked.queue {
            match first {
                true => self.resume_queue(id, cx),
                false => {
                    if let Some(session) = self.session_mut(id) {
                        session.info.queue.unpause();
                    }
                }
            }
        }
        cx.notify();
    }

    /// Cancel: the user's messages, for the message box. The queue stays as
    /// it is, paused.
    pub fn cancel_review(
        &mut self,
        id: &SessionId,
        cx: &mut Context<Self>,
    ) -> Vec<OutgoingMessage> {
        cx.notify();
        let asked = self.session_mut(id).and_then(|s| s.asked.take());
        asked.map(|a| a.held).unwrap_or_default()
    }
}

impl Look {
    fn tell(&self, launch: &mut McpLaunch) {
        launch.restricted = !self.opened.with;
        launch.guarded = self.guarded.0.clone();
        launch.brings = self.brings.clone();
    }
}

impl SessionView {
    /// Whether a message waits for the user's answer.
    pub fn waits_for_review(&self) -> bool {
        self.asked.is_some()
    }

    /// What of its folders does not count, if anything. A session in a
    /// terminal follows rules of its own.
    pub fn brought(&self) -> Option<&Brought> {
        let here = self.info.run_mode == RunMode::Chat && !self.info.state.is_ended();
        self.brought.as_ref().filter(|_| here)
    }

    /// The queue stops at `row`; after the answer it goes on, unless it was
    /// paused before.
    fn queue_waits(&mut self, row: u32) {
        let paused = self.info.queue.paused();
        self.info.queue.send_failed(row);
        self.asked.get_or_insert_default().queue |= !paused;
    }
}
