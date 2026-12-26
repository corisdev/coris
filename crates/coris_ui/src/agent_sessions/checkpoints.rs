//! Checkpoints, Restore, Edit in place and Fork from here (`064`): the flows
//! between the chat, the dialogs, `coris_git::checkpoint` and the driver.
//! The git work runs on the background executor; the conversation changes
//! are the driver's.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_agent::{
    CheckpointRef, Entry, OutgoingMessage, Restore, RunMode, SessionContext, SessionId,
    SessionInfo, SessionState, SessionWorkdir,
};
use coris_git::checkpoint::{self, FileChangeKind};
use gpui_kit::component::input::TextareaState;
use gpui_kit::{AppContext as _, Context, Entity, SharedString};

use super::{AgentSessions, AgentSessionsEvent, SessionView};
use crate::Shell;

/// The message being edited in place (`064` US2).
#[derive(Clone)]
pub struct InlineEdit {
    /// The user entry, in the session's conversation.
    pub ix: usize,
    pub input: Entity<TextareaState>,
    /// "Also restore the code to <time>", ticked by default.
    pub restore_code: bool,
    /// The files the agent changed after the message, for the hint.
    pub agent_files: usize,
    /// The messages after this one, which move to an earlier attempt.
    pub later: usize,
}

/// What follows a cut once the agent did it (`064`).
pub(crate) struct AfterCut {
    /// Restore the code from the first checkpoint to the second, these
    /// files only (relative to the working copy's root) or all.
    pub code: Option<(String, String, Option<Vec<PathBuf>>)>,
    pub then: Then,
}

pub(crate) enum Then {
    /// Edit: the new text goes out.
    Send(OutgoingMessage),
    /// Restore: the message goes back into the composer (research R11).
    Draft(OutgoingMessage),
}

/// Where Fork starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkFrom {
    /// The checkpoint before the user entry at this index.
    Message(usize),
    /// The state the Earlier attempt at this index ended in.
    Attempt(usize),
}

/// Whether a session saves checkpoints (research R10): a chat session of the
/// list, not read only, working in a git repository with a work tree.
pub(crate) fn checkpoints_on(info: &SessionInfo) -> bool {
    info.run_mode == RunMode::Chat && !info.read_only && checkpoint::available(info.workdir.dir())
}

/// The turns whose changes follow the entry at `ix`.
fn turns_from(view: &SessionView, ix: usize) -> Vec<u32> {
    view.conversation.entries()[ix.min(view.conversation.entries().len())..]
        .iter()
        .filter_map(|e| match e {
            Entry::TurnSummary { turn } => Some(*turn),
            _ => None,
        })
        .collect()
}

/// `path` relative to the working copy's `root`, whichever of the two is
/// canonical.
fn relative(path: &Path, root: &Path) -> Option<PathBuf> {
    if let Ok(rel) = path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    let root = root.canonicalize().ok()?;
    if let Ok(rel) = path.strip_prefix(&root) {
        return Some(rel.to_path_buf());
    }
    let parent = path.parent()?.canonicalize().ok()?;
    parent
        .join(path.file_name()?)
        .strip_prefix(&root)
        .ok()
        .map(Path::to_path_buf)
}

/// The files the agent changed in the turns after entry `ix`, relative to
/// the working copy's root.
fn agent_files(view: &SessionView, ix: usize, root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for turn in turns_from(view, ix) {
        for file in view.review.files(turn) {
            if let Some(rel) = relative(&file.path, root)
                && !out.contains(&rel)
            {
                out.push(rel);
            }
        }
    }
    out
}

/// "+38", "+5 −2", "new", "deleted".
fn size_label(change: &checkpoint::FileChange) -> SharedString {
    match change.kind {
        // From the checkpoint to now: a file added since goes away.
        FileChangeKind::Added => "new".into(),
        FileChangeKind::Deleted => "deleted".into(),
        FileChangeKind::Modified => match (change.added, change.removed) {
            (a, 0) => format!("+{a}").into(),
            (0, r) => format!("\u{2212}{r}").into(),
            (a, r) => format!("+{a} \u{2212}{r}").into(),
        },
    }
}

impl AgentSessions {
    /// Asks the driver to cut before the user entry `ix` of the session's
    /// conversation; `after` runs once the agent did it.
    pub(crate) fn cut(
        &mut self,
        id: &SessionId,
        ix: usize,
        restore: Restore,
        after: AfterCut,
    ) -> Result<(), String> {
        let session = self.session_mut(id).ok_or("no such session")?;
        let Some(driver_ix) = ix.checked_sub(session.base) else {
            return Err("the agent no longer has this message".into());
        };
        session.after_cut = Some(after);
        // A turn being stopped ends first; the cut goes once it has
        // (`064` US2.7, US3.9).
        if session.info.state.is_live_turn() {
            session.cut_waiting = Some((driver_ix, restore));
            return Ok(());
        }
        let process = self.process_of(id).ok_or("the agent is not running")?;
        process.cut(id, driver_ix, restore);
        Ok(())
    }

    /// The turn a cut waited for ended: the cut goes.
    pub(super) fn send_waiting_cut(&mut self, id: &SessionId) {
        let Some((ix, restore)) = self.session_mut(id).and_then(|s| s.cut_waiting.take()) else {
            return;
        };
        if let Some(process) = self.process_of(id) {
            process.cut(id, ix, restore);
        }
    }

    /// The driver's answer to a cut (`SessionEvent::Cut`).
    pub(super) fn on_cut(
        &mut self,
        id: &SessionId,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let Some(after) = self.session_mut(id).and_then(|s| s.after_cut.take()) else {
            return;
        };
        if let Err(reason) = result {
            cx.emit(AgentSessionsEvent::Notice {
                error: true,
                text: format!("The agent could not go back: {reason}"),
            });
            return;
        }
        let Some(dir) = self.session(id).map(|s| s.info.workdir.dir().to_path_buf()) else {
            return;
        };
        let id = id.clone();
        let code = after.code;
        let task = cx.background_executor().spawn(async move {
            match code {
                Some((from, to, only)) => checkpoint::restore(&dir, &from, &to, only.as_deref())
                    .map(|()| changed_files(&dir, &from, &to, only.as_deref()))
                    .map_err(|e| e.to_string()),
                None => Ok(Vec::new()),
            }
        });
        let then = after.then;
        cx.spawn(async move |this, cx| {
            let restored = task.await;
            this.update(cx, |this, cx| {
                match restored {
                    Ok(files) => {
                        for file in files {
                            cx.emit(AgentSessionsEvent::FileChanged(file));
                        }
                    }
                    Err(reason) => cx.emit(AgentSessionsEvent::Notice {
                        error: true,
                        text: format!("The code could not be restored: {reason}"),
                    }),
                }
                match then {
                    Then::Send(message) => {
                        if let Err(reason) = this.send_message(&id, message, false, cx) {
                            cx.emit(AgentSessionsEvent::Notice {
                                error: true,
                                text: reason,
                            });
                        }
                    }
                    Then::Draft(message) => cx.emit(AgentSessionsEvent::Draft {
                        id: id.clone(),
                        message: Box::new(message),
                    }),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Undo of the restore at `ix` (`064` US3.7): the code back to what it
    /// was, and the conversation when it was cut.
    pub(crate) fn undo_restore(&mut self, id: &SessionId, ix: usize, cx: &mut Context<Self>) {
        let Some(session) = self.session(id) else {
            return;
        };
        let Some(Entry::Restore(restore)) = session.conversation.entries().get(ix) else {
            return;
        };
        if !crate::chat::can_undo(restore) || session.info.state.is_live_turn() {
            return;
        }
        let Some(driver_ix) = ix.checked_sub(session.base) else {
            return;
        };
        let dir = session.info.workdir.dir().to_path_buf();
        let code = restore
            .code
            .clone()
            .zip(restore.to.as_ref().map(|t| t.id.clone()))
            .filter(|_| restore.code_restored);
        if let Some(process) = self.process_of(id) {
            process.uncut(id, driver_ix);
        }
        let Some((code, to)) = code else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            checkpoint::restore(&dir, &to, &code, None)
                .map(|()| changed_files(&dir, &to, &code, None))
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |_, cx| match result {
                Ok(files) => {
                    for file in files {
                        cx.emit(AgentSessionsEvent::FileChanged(file));
                    }
                }
                Err(reason) => cx.emit(AgentSessionsEvent::Notice {
                    error: true,
                    text: format!("The code could not be put back: {reason}"),
                }),
            })
            .ok();
        })
        .detach();
    }

    /// Records a restore of the code alone (`064` US3).
    pub(crate) fn mark_restored(&self, id: &SessionId, restore: Restore) {
        if let Some(process) = self.process_of(id) {
            process.mark_restored(id, restore);
        }
    }
}

/// The files that differ between two checkpoints, as full paths.
fn changed_files(dir: &Path, from: &str, to: &str, only: Option<&[PathBuf]>) -> Vec<PathBuf> {
    let root = checkpoint::work_root(dir).unwrap_or_else(|| dir.to_path_buf());
    checkpoint::changes(dir, from, to)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| only.is_none_or(|only| only.contains(&c.path)))
        .map(|c| root.join(c.path))
        .collect()
}

impl Shell {
    /// Edit message (`064` US2): the message becomes an editor in place.
    pub(crate) fn edit_message(
        &mut self,
        id: &SessionId,
        ix: usize,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some((text, files, later)) = self.agents.read(cx).session(id).and_then(|s| {
            let Entry::User { message, .. } = s.conversation.entries().get(ix)? else {
                return None;
            };
            let files = checkpoint::work_root(s.info.workdir.dir())
                .map_or(0, |root| agent_files(s, ix, &root).len());
            let later = s.conversation.entries()[ix + 1..]
                .iter()
                .filter(|e| matches!(e, Entry::User { .. } | Entry::Agent { .. }))
                .count();
            Some((message.text.clone(), files, later))
        }) else {
            return;
        };
        let lines = text.lines().count().max(1);
        let last = text.lines().last().map_or(0, |l| l.chars().count());
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .default_value(text)
        });
        input.update(cx, |i, cx| {
            i.focus(window, cx);
            i.set_cursor_position(
                gpui_kit::component::input::Position::new(lines as u32 - 1, last as u32),
                window,
                cx,
            );
        });
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id) {
                s.editing = Some(InlineEdit {
                    ix,
                    input,
                    restore_code: true,
                    agent_files: files,
                    later,
                });
                s.list.remeasure_items(ix..ix + 1);
            }
            cx.notify();
        });
    }

    /// Esc or Cancel: the message as it was (US2.5).
    pub(crate) fn cancel_edit(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id)
                && let Some(edit) = s.editing.take()
            {
                s.list.remeasure_items(edit.ix..edit.ix + 1);
            }
            cx.notify();
        });
    }

    /// The tick under the inline editor.
    pub(crate) fn toggle_edit_restore(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(edit) = a.session_mut(id).and_then(|s| s.editing.as_mut()) {
                edit.restore_code = !edit.restore_code;
            }
            cx.notify();
        });
    }

    /// Send from the inline editor (US2.3): a running turn stops, the
    /// conversation is cut before the message, the code goes back when
    /// ticked, and the new text goes out.
    pub(crate) fn send_edit(
        &mut self,
        id: &SessionId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some((edit_ix, text, restore_code)) = self
            .agents
            .read(cx)
            .session(id)
            .and_then(|s| s.editing.as_ref())
            .map(|e| (e.ix, e.input.read(cx).value().to_string(), e.restore_code))
        else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let gathered = self.agents.read(cx).session(id).and_then(|s| {
            let Entry::User {
                message,
                checkpoint: point,
                ..
            } = s.conversation.entries().get(edit_ix)?
            else {
                return None;
            };
            let dir = s.info.workdir.dir().to_path_buf();
            let root = checkpoint::work_root(&dir);
            let files = root.as_deref().map(|r| agent_files(s, edit_ix, r));
            Some((
                OutgoingMessage {
                    text: text.clone(),
                    ..message.clone()
                },
                point.clone(),
                dir,
                files,
                s.info.state.is_live_turn(),
            ))
        });
        let Some((message, point, dir, files, running)) = gathered else {
            return;
        };
        if running {
            self.agents.read(cx).cancel(id);
        }
        self.cancel_edit(id, cx);
        let sid = id.0.clone();
        let save = cx
            .background_executor()
            .spawn(async move { checkpoint::save(&dir, &sid).map_err(|e| e.to_string()) });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let now = save.await.ok();
            this.update_in(cx, |this, window, cx| {
                let code = match (&now, &point, restore_code) {
                    (Some(now), Some(point), true) => {
                        Some((now.id.clone(), point.id.clone(), files.clone()))
                    }
                    _ => None,
                };
                let restore = Restore {
                    to: point.clone(),
                    code: now.map(|n| n.id),
                    code_restored: code.is_some(),
                    ..Restore::default()
                };
                let result = this.agents.update(cx, |a, _| {
                    a.cut(
                        &id,
                        edit_ix,
                        restore,
                        AfterCut {
                            code,
                            then: Then::Send(message),
                        },
                    )
                });
                if let Err(reason) = result {
                    crate::toast::show(crate::toast::Toast::error(reason), window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Restore checkpoint (`064` US3): the dialog, then the restore.
    pub(crate) fn restore_checkpoint(
        &mut self,
        id: &SessionId,
        ix: usize,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let gathered = self.agents.read(cx).session(id).and_then(|s| {
            let Entry::User {
                message,
                checkpoint: point,
                rewind_cursor,
                at,
                ..
            } = s.conversation.entries().get(ix)?
            else {
                return None;
            };
            let dir = s.info.workdir.dir().to_path_buf();
            let root = checkpoint::work_root(&dir);
            let files = root
                .as_deref()
                .map(|r| agent_files(s, ix, r))
                .unwrap_or_default();
            Some((
                message.clone(),
                point.clone(),
                rewind_cursor.is_some() && ix >= s.base,
                dir,
                files,
                (s.info.state.is_live_turn(), s.info.extra_folders.clone()),
                *at,
            ))
        });
        let Some((message, point, conversation, dir, files, (running, added), at)) = gathered
        else {
            return;
        };
        let time = point.as_ref().map_or(at, |p| p.at);
        let (time, _) = crate::chat::turn_time(time, &jiff::tz::TimeZone::system());
        let sid = id.0.clone();
        let target = point.as_ref().map(|p| p.id.clone());
        // What would change: now against the checkpoint.
        let task = cx.background_executor().spawn(async move {
            let now = checkpoint::save(&dir, &sid).map_err(|e| e.to_string())?;
            let changes = match &target {
                Some(target) => {
                    checkpoint::changes(&dir, target, &now.id).map_err(|e| e.to_string())?
                }
                None => Vec::new(),
            };
            Ok::<_, String>((now, changes))
        });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |_, window, cx| {
                let (now, changes) = match result {
                    Ok((now, changes)) => (Some(now.id), changes),
                    // Without a checkpoint of now the code cannot be
                    // restored; the conversation still can.
                    Err(_) if conversation => (None, Vec::new()),
                    Err(reason) => {
                        crate::toast::show(
                            crate::toast::Toast::error(format!(
                                "The checkpoint cannot be read: {reason}"
                            )),
                            window,
                            cx,
                        );
                        return;
                    }
                };
                let (mine, by_hand): (Vec<_>, Vec<_>) =
                    changes.into_iter().partition(|c| files.contains(&c.path));
                let row = |c: &checkpoint::FileChange| crate::dialog::RestoreFile {
                    path: c.path.display().to_string().into(),
                    size: size_label(c),
                };
                let mine_paths: Vec<PathBuf> = mine.iter().map(|c| c.path.clone()).collect();
                let hand_paths: Vec<PathBuf> = by_hand.iter().map(|c| c.path.clone()).collect();
                let shell = cx.entity().downgrade();
                let (id, message, point, now) = (id.clone(), message.clone(), point.clone(), now);
                crate::dialog::restore_checkpoint(
                    crate::dialog::RestoreCheckpoint {
                        time: time.clone().into(),
                        conversation,
                        files: mine.iter().map(row).collect(),
                        by_hand: by_hand.iter().map(row).collect(),
                        running,
                        untouched: (!added.is_empty()).then(|| coris_agent::folders::names(&added)),
                        on_restore: Rc::new(move |choice, window, cx| {
                            let mut only = mine_paths.clone();
                            if choice.by_hand {
                                only.extend(hand_paths.iter().cloned());
                            }
                            let plan = RestorePlan {
                                id: id.clone(),
                                ix,
                                message: message.clone(),
                                to: point.clone(),
                                now: now.clone(),
                                only,
                                choice,
                                running,
                            };
                            shell
                                .update(cx, |this, cx| this.run_restore(plan, window, cx))
                                .ok();
                        }),
                    },
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn run_restore(
        &mut self,
        plan: RestorePlan,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let RestorePlan {
            id,
            ix,
            message,
            to,
            now,
            only,
            choice,
            running,
        } = plan;
        if running {
            self.agents.read(cx).cancel(&id);
        }
        let code = match (&now, &to, choice.code) {
            (Some(now), Some(to), true) => Some((now.clone(), to.id.clone(), Some(only))),
            _ => None,
        };
        let restore = Restore {
            to: to.clone(),
            code: now.clone(),
            code_restored: code.is_some(),
            ..Restore::default()
        };
        if choice.conversation {
            let result = self.agents.update(cx, |a, _| {
                a.cut(
                    &id,
                    ix,
                    restore,
                    AfterCut {
                        code,
                        then: Then::Draft(message),
                    },
                )
            });
            if let Err(reason) = result {
                crate::toast::show(crate::toast::Toast::error(reason), window, cx);
            }
            return;
        }
        let Some((from, target, only)) = code else {
            return;
        };
        let Some(dir) = self
            .agents
            .read(cx)
            .session(&id)
            .map(|s| s.info.workdir.dir().to_path_buf())
        else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            checkpoint::restore(&dir, &from, &target, only.as_deref())
                .map(|()| changed_files(&dir, &from, &target, only.as_deref()))
                .map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(files) => {
                    this.agents.update(cx, |a, cx| {
                        a.mark_restored(&id, restore);
                        for file in files {
                            cx.emit(AgentSessionsEvent::FileChanged(file));
                        }
                    });
                }
                Err(reason) => crate::toast::show(
                    crate::toast::Toast::error(format!("The code could not be restored: {reason}")),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Undo on a restore's divider.
    pub(crate) fn undo_restore(&mut self, id: &SessionId, ix: usize, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| a.undo_restore(id, ix, cx));
    }

    /// Fork from here, "Fork session…" and Fork it (`064` US4): the dialog,
    /// then a branch and worktree at the checkpoint and a session there.
    pub(crate) fn fork_from(
        &mut self,
        id: &SessionId,
        from: ForkFrom,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(source) = agents.session(id) else {
            return;
        };
        let entries = source.conversation.entries();
        let found = match from {
            ForkFrom::Message(ix) => match entries.get(ix) {
                Some(Entry::User {
                    checkpoint: Some(point),
                    fork_cursor,
                    ..
                }) => {
                    let previous = entries[..ix].iter().rev().find_map(|e| match e {
                        Entry::User { message, .. } => Some(message.text.clone()),
                        _ => None,
                    });
                    Some(ForkSource {
                        checkpoint: point.clone(),
                        cursor: fork_cursor.clone().filter(|_| ix >= source.base),
                        agent_session: None,
                        before: entries[..ix].to_vec(),
                        previous,
                    })
                }
                _ => None,
            },
            ForkFrom::Attempt(ix) => match entries.get(ix) {
                Some(Entry::Restore(restore)) => restore.code.clone().map(|code| ForkSource {
                    checkpoint: CheckpointRef {
                        id: code,
                        at: restore.at,
                    },
                    cursor: None,
                    agent_session: restore.agent_session.clone(),
                    before: entries[..ix]
                        .iter()
                        .chain(restore.dropped.iter())
                        .cloned()
                        .collect(),
                    previous: restore.dropped.iter().rev().find_map(|e| match e {
                        Entry::User { message, .. } => Some(message.text.clone()),
                        _ => None,
                    }),
                }),
                _ => None,
            },
        };
        let Some(found) = found else {
            crate::toast::show(
                crate::toast::Toast::note("There is no checkpoint to fork from."),
                window,
                cx,
            );
            return;
        };
        let info = source.info.clone();
        let continues = found.cursor.is_some() || found.agent_session.is_some();
        let mut cards: Vec<(String, SharedString)> = crate::new_session::agent_cards(agents)
            .into_iter()
            .filter(|c| c.chat && c.found)
            .map(|c| (c.id, c.name.into()))
            .collect();
        if let Some(own) = cards.iter().position(|c| c.0 == info.agent_id) {
            let own = cards.remove(own);
            cards.insert(0, own);
        } else {
            cards.insert(0, (info.agent_id.clone(), info.agent_name.clone().into()));
        }
        let (time, _) = crate::chat::turn_time(found.checkpoint.at, &jiff::tz::TimeZone::system());
        let from_text = match &found.previous {
            None => format!("Checkpoint {time} \u{b7} before any change"),
            Some(text) => {
                let short: String = text.chars().take(24).collect();
                let more = if text.chars().count() > 24 {
                    "\u{2026}"
                } else {
                    ""
                };
                format!("Checkpoint {time} \u{b7} after \u{201c}{short}{more}\u{201d}")
            }
        };
        let settings = self.settings.resolve(Some(&info.folder)).sessions;
        let taken_now = branches(&info.folder);
        let branch = fork_branch(&info, &settings.branch_prefix, &taken_now);
        let taken: Rc<dyn Fn(&str) -> bool> =
            Rc::new(move |name: &str| taken_now.iter().any(|b| b == name));
        let shell = cx.entity().downgrade();
        let found = Rc::new(found);
        let source_id = id.clone();
        crate::dialog::fork_session(
            crate::dialog::ForkSession {
                title: info.title.clone().into(),
                agents: cards,
                continues,
                from: from_text.into(),
                branch: branch.into(),
                taken,
                on_fork: Rc::new(move |choice, window, cx| {
                    let (found, source_id) = (found.clone(), source_id.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.start_fork(&source_id, &found, choice, window, cx)
                        })
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    fn start_fork(
        &mut self,
        source: &SessionId,
        found: &ForkSource,
        choice: crate::dialog::ForkChoice,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.agents.read(cx).session(source).map(|s| s.info.clone()) else {
            return;
        };
        // Creating a worktree runs git in the folder: the trust check of
        // `004` FR-019 first, as New session does.
        if !self.state.is_trusted(&info.folder).unwrap_or(false) {
            crate::toast::show(
                crate::toast::Toast::error("Trust the folder to create a worktree in it."),
                window,
                cx,
            );
            return;
        }
        let settings = self.settings.resolve(Some(&info.folder)).sessions;
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let location = coris_agent::expand_home(&settings.worktree_location, &home);
        let folder_name = info
            .folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = coris_agent::worktree_dir(&location, &folder_name, &choice.branch);
        let base = match &info.workdir {
            SessionWorkdir::Worktree { branch, .. } => branch.clone(),
            SessionWorkdir::Project(dir) => checkpoint::current_branch(dir).unwrap_or_default(),
        };
        let folder = info.folder.clone();
        let workdir = info.workdir.dir().to_path_buf();
        let point = found.checkpoint.id.clone();
        let (p, b) = (path.clone(), choice.branch.clone());
        let task = cx.background_executor().spawn(async move {
            use coris_git::Repository as _;
            let head = checkpoint::find(&workdir, &point)
                .or_else(|| checkpoint::find(&folder, &point))
                .ok_or("the checkpoint is no longer in the repository")?
                .head
                .ok_or("the checkpoint has no commit to start from")?;
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            coris_git::GitRepository::open(&folder)
                .and_then(|repo| repo.add_worktree(&p, &b, &head))
                .map_err(|e| e.to_string())?;
            checkpoint::restore_onto_head(&p, &point).map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        });
        let plan = ForkPlan {
            source: source.clone(),
            name: choice.name,
            agent: choice.agent,
            bring: choice.bring,
            workdir: SessionWorkdir::Worktree {
                project: info.folder.clone(),
                worktree: path,
                branch: choice.branch,
                base,
            },
            cursor: found.cursor.clone(),
            agent_session: found.agent_session.clone(),
            before: found.before.clone(),
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.sync_git(window, cx);
                    let composer = this.new_composer(&plan.agent, window, cx);
                    // The fork's worktree is set up as any new one (`065`).
                    let folder = match &plan.workdir {
                        SessionWorkdir::Worktree { project, .. } => project.clone(),
                        SessionWorkdir::Project(dir) => dir.clone(),
                    };
                    let setup = this.plan_setup(&folder, &plan.workdir);
                    let started = this
                        .agents
                        .update(cx, |a, cx| a.start_fork(plan, composer, cx));
                    match started {
                        Ok(id) => {
                            this.select_center(crate::CenterTab::Chat, cx);
                            if setup.is_some() {
                                this.agents.update(cx, |a, _| {
                                    if let Some(view) = a.session_mut(&id) {
                                        view.setup = setup;
                                    }
                                });
                                this.begin_setup(std::slice::from_ref(&id), window, cx);
                            }
                        }
                        Err(reason) => {
                            crate::toast::show(crate::toast::Toast::error(reason), window, cx)
                        }
                    }
                }
                Err(reason) => crate::toast::show(
                    crate::toast::Toast::error(format!("The fork could not be made: {reason}")),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

/// What Restore was asked to do.
struct RestorePlan {
    id: SessionId,
    ix: usize,
    message: OutgoingMessage,
    to: Option<CheckpointRef>,
    /// The checkpoint of the code just before the restore.
    now: Option<String>,
    /// The files to restore, relative to the working copy's root.
    only: Vec<PathBuf>,
    choice: crate::dialog::RestoreChoice,
    running: bool,
}

/// Where a fork starts from.
struct ForkSource {
    checkpoint: CheckpointRef,
    /// The cursor the session's agent can fork at, before the message.
    cursor: Option<String>,
    /// The conversation an Earlier attempt kept aside.
    agent_session: Option<String>,
    /// The entries the fork shows, up to where it starts.
    before: Vec<Entry>,
    /// The text of the message before the fork point, for "From".
    previous: Option<String>,
}

/// A fork, its worktree made, ready to start.
pub(crate) struct ForkPlan {
    source: SessionId,
    name: String,
    agent: String,
    bring: bool,
    workdir: SessionWorkdir,
    cursor: Option<String>,
    agent_session: Option<String>,
    before: Vec<Entry>,
}

/// The branches of the folder's repository, to tell a taken name.
fn branches(folder: &Path) -> Vec<String> {
    use coris_git::Repository as _;
    coris_git::GitRepository::open(folder)
        .and_then(|r| r.branch_choices())
        .map(|b| {
            b.into_iter()
                .filter(|b| !b.remote)
                .map(|b| b.name)
                .collect()
        })
        .unwrap_or_default()
}

/// The fork's branch: `<branch>-<n>` from a worktree session's branch (the
/// design's `agent/refund-2`), else from the title with the prefix.
fn fork_branch(info: &SessionInfo, prefix: &str, taken: &[String]) -> String {
    let is_taken = |b: &str| taken.iter().any(|t| t == b);
    match info.workdir.branch() {
        Some(branch) => (2..)
            .map(|n| format!("{}-{n}", coris_agent::without_accents(branch)))
            .find(|b| !is_taken(b))
            .expect("some suffix is free"),
        None => coris_agent::suggest_branch(prefix, &info.title, &is_taken),
    }
}

impl AgentSessions {
    /// A forked session in its new worktree (`064` US4.3–4.5): the agent's
    /// conversation forked at the cursor, or a new one whose first message
    /// carries Coris's summary.
    pub(crate) fn start_fork(
        &mut self,
        plan: ForkPlan,
        composer: Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> Result<SessionId, String> {
        let ForkPlan {
            source,
            name,
            agent,
            bring,
            workdir,
            cursor,
            agent_session,
            before,
        } = plan;
        let source_view = self.session(&source).ok_or("no such session")?;
        let source_info = source_view.info.clone();
        let plan_comments = source_view.plan_comments.clone();
        let findings = source_view.findings.settle(
            source_view
                .reviews()
                .map(|(_, r)| (r, source_view.finding_states(r).to_vec())),
        );
        let entry = self
            .registry()
            .get(&agent)
            .ok_or_else(|| format!("unknown agent: {agent}"))?
            .clone();
        let same = agent == source_info.agent_id;
        let id = SessionId::new();
        let mut info = source_info.clone();
        info.id = id.clone();
        info.agent_id = entry.definition.id.clone();
        info.agent_name = entry.definition.name.clone();
        info.workdir = workdir.clone();
        info.title = name;
        info.title_set_by_user = true;
        info.created_at = coris_agent::now_millis();
        info.state = SessionState::Starting;
        info.connected = true;
        info.agent_session_id = None;
        info.closed = false;
        info.done = false;
        info.queue = Default::default();
        info.caps = Default::default();
        info.changes = Default::default();
        info.usage = Default::default();
        info.last_turn_ended_at = None;
        info.parent = Some(source.clone());
        // Neither the lead nor a part of the split (`090`).
        info.split = None;
        info.part = None;
        self.process_for(&agent, &info.folder, workdir.dir(), cx)?;
        let continued = same && bring && (cursor.is_some() || agent_session.is_some());
        let shown = if continued {
            before.clone()
        } else {
            Vec::new()
        };
        let mut view = SessionView::new(info, shown, composer);
        if continued {
            view.plan_comments = plan_comments;
            view.findings = findings;
        }
        if bring && !continued {
            view.fork_context = Some(SessionContext {
                title: source_info.title.clone(),
                text: coris_agent::fork_summary(&source_info.title, &before),
            });
        }
        // Listed right after its source and its other forks.
        let at = self
            .sessions
            .iter()
            .rposition(|s| s.info.id == source || s.info.parent.as_ref() == Some(&source))
            .map_or(self.sessions.len(), |i| i + 1);
        self.sessions.insert(at, view);
        // Those after it moved down: their place is saved too (`070`).
        let moved = self.sessions[at + 1..].iter().map(|s| s.info.id.clone());
        self.dirty.extend(moved);
        self.selected = Some(id.clone());
        self.send_mcp(&id);
        let left_out = self.send_folders(&id);
        let dir = workdir.dir().to_path_buf();
        let process = &self.processes[&agent].0;
        match (continued, cursor, agent_session) {
            (true, Some(cursor), _) => process.fork(&source, id.clone(), cursor, dir),
            (true, None, Some(kept)) => process.fork_agent_session(&source, kept, id.clone(), dir),
            _ => process.open(id.clone(), dir, None),
        }
        if let Some(text) = left_out {
            process.tell_folders(&id, text);
        }
        if let Some(session) = self.session(&id) {
            self.send_policy(&session.info);
        }
        self.dirty.insert(id.clone());
        cx.notify();
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::rc::Rc;

    use coris_agent::testing::{Script, Step};
    use coris_agent::{Entry, SessionId, SessionWorkdir};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::super::Starter;
    use super::super::window_tests::{
        agents, entries, git, index_of, open_with, repo, selected, send, start, type_task,
        wait_idle, wait_until,
    };
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};

    /// An agent that writes `a.txt` on "edit", answers anything else, and
    /// can fork, load and rewind its conversation.
    fn agent(path: &Path, rewind: bool) -> Script {
        let mut script = Script::new()
            .on_prompt(
                "edit",
                vec![
                    Step::Write {
                        path: path.to_path_buf(),
                        text: "new\n".into(),
                    },
                    Step::say("d", &["done"]),
                ],
            )
            .on_prompt("*", vec![Step::say("", &["ok"])])
            .caps(false, false, true, true, false)
            .echo_ids(true)
            .supports_load(true, Vec::new());
        script.rewind = rewind;
        script
    }

    /// A repository holding an untracked `a.txt` ("old"), a session whose
    /// agent changed it to "new" in its first turn, and the user message.
    fn edited(
        cx: &mut TestAppContext,
        settings: &str,
        rewind: bool,
    ) -> (Opened, Script, SessionId) {
        let o = open_with(cx, Script::new(), settings, |proj| {
            repo(proj);
            write(proj, "a.txt", "old\n");
        });
        let script = agent(&o.proj().join("a.txt"), rewind);
        let served = script.clone();
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| served.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "edit");
        wait_idle(cx, &o, &id);
        wait_until(cx, "the checkpoint and the cursors", |cx| {
            entries(cx, &o, &id).iter().any(|e| {
                matches!(
                    e,
                    Entry::User {
                        checkpoint: Some(_),
                        fork_cursor: Some(_),
                        ..
                    }
                )
            })
        });
        assert_eq!(read(&o, "a.txt"), "new\n");
        (o, script, id)
    }

    fn read(o: &Opened, name: &str) -> String {
        std::fs::read_to_string(o.proj().join(name)).unwrap()
    }

    fn user(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
        index_of(cx, o, id, |e| matches!(e, Entry::User { .. }))
    }

    fn composer_text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agents(cx, o);
        cx.update(|cx| {
            agents
                .read(cx)
                .session(id)
                .unwrap()
                .composer
                .read(cx)
                .value()
                .to_string()
        })
    }

    #[gpui_kit::test]
    fn a_message_shows_its_checkpoint_and_what_it_can_do(cx: &mut TestAppContext) {
        let (o, _, id) = edited(cx, "", true);
        let ix = user(cx, &o, &id);
        let line = label(cx, o.window, &format!("message-time-{ix}"));
        assert!(line.starts_with("Checkpoint \u{b7} "), "{line:?}");
        for button in [
            "edit-message",
            "restore-checkpoint",
            "fork-message",
            "copy-message",
        ] {
            assert!(present(cx, o.window, &format!("{button}-{ix}")), "{button}");
        }
    }

    #[gpui_kit::test]
    fn a_checkpoint_gone_from_the_repository_shows_the_plain_time(cx: &mut TestAppContext) {
        let (o, _, id) = edited(cx, "", false);
        let ix = user(cx, &o, &id);
        // The ref deleted and its commits pruned, as `git gc` would.
        let proj = o.proj();
        git(
            &proj,
            &[
                "update-ref",
                "-d",
                &format!("refs/coris/checkpoints/{}", id.0),
            ],
        );
        git(
            &proj,
            &["reflog", "expire", "--expire-unreachable=now", "--all"],
        );
        git(&proj, &["gc", "-q", "--prune=now"]);
        // Shown again as when the window opens.
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.session_mut(&id).unwrap().missing_checkpoints = None;
                a.select(&id, cx);
            })
        });
        wait_until(cx, "the plain time", |cx| {
            !label(cx, o.window, &format!("message-time-{ix}")).starts_with("Checkpoint")
        });
        assert!(!present(cx, o.window, &format!("fork-message-{ix}")));
        assert!(!present(cx, o.window, &format!("restore-checkpoint-{ix}")));
        assert!(present(cx, o.window, &format!("copy-message-{ix}")));
    }

    #[gpui_kit::test]
    fn without_rewind_there_is_no_edit_and_restore_is_code_only(cx: &mut TestAppContext) {
        let (o, _, id) = edited(cx, "", false);
        let ix = user(cx, &o, &id);
        assert!(!present(cx, o.window, &format!("edit-message-{ix}")));
        assert!(present(cx, o.window, &format!("fork-message-{ix}")));
        click(cx, o.window, &format!("restore-checkpoint-{ix}"));
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-restore-code")
        });
        assert!(!present(cx, o.window, "dialog-restore-conversation"));
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the code back", |_| read(&o, "a.txt") == "old\n");
        // The conversation stays; a divider tells of the restore.
        wait_until(cx, "the divider", |cx| {
            entries(cx, &o, &id)
                .last()
                .is_some_and(|e| matches!(e, Entry::Restore(_)))
        });
        assert!(
            entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Agent { .. }))
        );
    }

    #[gpui_kit::test]
    fn no_repository_means_no_checkpoint(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let script = agent(&o.proj().join("a.txt"), true);
        let agents = agents(cx, &o);
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.starter = Starter::Fake(Rc::new(move |_| script.clone()))
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        send(cx, &o, &id, "hello");
        wait_idle(cx, &o, &id);
        let ix = user(cx, &o, &id);
        assert!(!present(cx, o.window, &format!("fork-message-{ix}")));
        let line = label(cx, o.window, &format!("message-time-{ix}"));
        assert!(!line.starts_with("Checkpoint"), "{line:?}");
    }

    #[gpui_kit::test]
    fn edit_in_place_rewinds_restores_and_sends_the_new_text(cx: &mut TestAppContext) {
        let (o, log, id) = edited(cx, "", true);
        let ix = user(cx, &o, &id);
        click(cx, o.window, &format!("edit-message-{ix}"));
        assert!(present(cx, o.window, &format!("edit-box-{ix}")));
        assert!(present(cx, o.window, &format!("edit-restore-code-{ix}")));
        assert!(present(cx, o.window, &format!("edit-later-{ix}")));
        // Esc puts the message back as it was.
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, &format!("edit-box-{ix}")));

        click(cx, o.window, &format!("edit-message-{ix}"));
        let agents = agents(cx, &o);
        let input = cx.update(|cx| {
            agents
                .read(cx)
                .session(&id)
                .unwrap()
                .editing
                .as_ref()
                .unwrap()
                .input
                .clone()
        });
        with(cx, o.window, |w, cx| {
            input.update(cx, |i, cx| i.set_value("try again", w, cx))
        });
        click(cx, o.window, &format!("edit-send-{ix}"));
        wait_until(cx, "the new text to go out", |_| {
            log.calls()
                .iter()
                .any(|c| c.starts_with("session/prompt:") && c.contains("try again"))
        });
        wait_idle(cx, &o, &id);
        assert!(log.calls().iter().any(|c| c.starts_with("session/rewind:")));
        assert_eq!(read(&o, "a.txt"), "old\n");
        let all = entries(cx, &o, &id);
        let restore = all
            .iter()
            .find_map(|e| match e {
                Entry::Restore(r) => Some(r.clone()),
                _ => None,
            })
            .expect("the earlier attempt");
        // "edit", the agent's "write ok" and "done".
        assert_eq!(restore.messages(), 3);
        let texts: Vec<String> = all
            .iter()
            .filter_map(|e| match e {
                Entry::User { message, .. } => Some(message.text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["try again"]);
        let at = all
            .iter()
            .position(|e| matches!(e, Entry::Restore(_)))
            .unwrap();
        assert!(present(cx, o.window, &format!("attempt-{at}")));
        // Sending ended Undo.
        assert!(!present(cx, o.window, &format!("restore-undo-{at}")));
    }

    #[gpui_kit::test]
    fn restore_cuts_the_conversation_and_undo_brings_it_back(cx: &mut TestAppContext) {
        let (o, log, id) = edited(cx, "", true);
        let ix = user(cx, &o, &id);
        click(cx, o.window, &format!("restore-checkpoint-{ix}"));
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-restore-conversation")
        });
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the code back", |_| read(&o, "a.txt") == "old\n");
        wait_until(cx, "the cut", |cx| {
            entries(cx, &o, &id)
                .get(ix)
                .is_some_and(|e| matches!(e, Entry::Restore(_)))
        });
        assert!(log.calls().iter().any(|c| c.starts_with("session/rewind:")));
        // The message goes back into the composer, unsent (R11).
        wait_until(cx, "the draft", |cx| composer_text(cx, &o, &id) == "edit");
        assert!(present(cx, o.window, &format!("restore-undo-{ix}")));
        // The earlier attempt unfolds read only.
        click(cx, o.window, &format!("attempt-{ix}"));
        assert!(present(cx, o.window, &format!("attempt-body-{ix}")));

        click(cx, o.window, &format!("restore-undo-{ix}"));
        wait_until(cx, "the code again", |_| read(&o, "a.txt") == "new\n");
        wait_until(cx, "the conversation again", |cx| {
            !entries(cx, &o, &id)
                .iter()
                .any(|e| matches!(e, Entry::Restore(_)))
                && entries(cx, &o, &id)
                    .iter()
                    .any(|e| matches!(e, Entry::User { .. }))
        });
        // The entries come back before the agent has the request.
        wait_until(cx, "the kept conversation to load", |_| {
            log.calls().iter().any(|c| c.starts_with("session/load:"))
        });
    }

    #[gpui_kit::test]
    fn fork_from_here_starts_a_session_on_its_own_worktree(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let settings = format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees_path.display().to_string())
        );
        let (o, log, id) = edited(cx, &settings, true);
        // Another session, saved in the place the fork takes (`070`).
        let agents = agents(cx, &o);
        let later = start(cx, &o, "");
        wait_idle(cx, &o, &later);
        cx.executor().advance_clock(super::super::SAVE_DELAY);
        cx.run_until_parked();
        cx.update(|cx| agents.update(cx, |a, cx| a.select(&id, cx)));
        cx.run_until_parked();
        let ix = user(cx, &o, &id);
        click(cx, o.window, &format!("fork-message-{ix}"));
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-fork-name")
        });
        with(cx, o.window, |w, cx| w.click("dialog-fork-branch", cx));
        with(cx, o.window, |w, cx| w.press("secondary-a", cx));
        type_task(cx, o.window, "agent/sửa-lỗi");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the fork", |cx| selected(cx, &o) != id);
        let fork = selected(cx, &o);
        wait_idle(cx, &o, &fork);
        let info = cx.update(|cx| agents.read(cx).session(&fork).unwrap().info.clone());
        assert_eq!(info.parent.as_ref(), Some(&id));
        let SessionWorkdir::Worktree { worktree, .. } = &info.workdir else {
            panic!("a worktree session: {:?}", info.workdir);
        };
        assert!(worktree.starts_with(&trees_path));
        assert_eq!(info.workdir.branch(), Some("agent/sua-loi"));
        // The worktree holds the code as it was before the message.
        assert_eq!(
            std::fs::read_to_string(worktree.join("a.txt")).unwrap(),
            "old\n"
        );
        assert_eq!(read(&o, "a.txt"), "new\n");
        assert!(
            log.calls()
                .iter()
                .any(|c| c.starts_with("session/fork:") && c.contains(":before:"))
        );
        // Listed under its parent, though newer.
        assert!(present(cx, o.window, &format!("session-{}", fork.0)));
        let shell = o.shell.clone();
        let order: Vec<SessionId> = cx.update(|cx| {
            let shell = shell.read(cx);
            let agents = shell.agents.read(cx);
            crate::sessions::groups(
                &crate::sessions::roots(shell),
                agents.sessions().iter(),
                |s| &s.info,
            )
            .into_iter()
            .flat_map(|(_, rows)| rows.into_iter().map(|s| s.info.id.clone()))
            .collect()
        });
        assert_eq!(order, [later.clone(), id.clone(), fork.clone()]);
        // Saved in the place it was inserted, those after it moved down.
        cx.update(|cx| o.shell.update(cx, |s, cx| s.flush_sessions(cx)));
        let saved: Vec<String> = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let key = shell.workspace.key().unwrap();
            let all = shell.state.load_sessions(&key).unwrap();
            all.iter().map(|s| s.id().to_owned()).collect()
        });
        assert_eq!(saved, [id.0, fork.0, later.0]);
    }
}
