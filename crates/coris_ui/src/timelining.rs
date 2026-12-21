//! The shell's side of the Timeline view (`034-timeline`): which file it
//! follows, reading its commits, agent edits and saves off the UI thread,
//! and the actions on an entry: compare, Compare with File, Restore
//! Contents, Copy Commit ID and Open Session (research R2–R12).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coris_agent::SessionId;
use coris_git::{CommitId, FileCommit, FileText, GitRepository, Repository as _};
use coris_workspace::local_history::LocalHistory;
use coris_workspace::timeline::{CommitFields, EditFields, EntryKind, Filter, PAGE, TimelineEntry};
use gpui_kit::{ClipboardItem, Context, Window};

use crate::diff_view::DiffKey;
use crate::timeline_panel::MenuItem;
use crate::toast::{self, Toast};
use crate::{CenterTab, Shell};

/// How long changes settle before the view reads again (R11).
const REREAD_DELAY: Duration = Duration::from_millis(300);

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn commit_entry(c: FileCommit) -> TimelineEntry {
    let at = c.time * 1000;
    TimelineEntry::commit(
        CommitFields {
            id: c.id.0,
            short_id: c.short_id,
            summary: c.summary,
            author: c.author,
            you: c.you,
            path: c.path,
        },
        at,
    )
}

fn save_entries(history: &Mutex<LocalHistory>, file: &Path) -> Vec<TimelineEntry> {
    history
        .lock()
        .ok()
        .and_then(|h| h.versions(file).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|v| TimelineEntry::save(v.id, v.at))
        .collect()
}

/// Where a version's text comes from; read off the UI thread.
enum Version {
    Ready(Option<String>),
    Commit(Arc<GitRepository>, CommitId, PathBuf),
    Save(Arc<Mutex<LocalHistory>>, i64),
}

impl Version {
    /// The text, `None` when the file is absent there; `Err` with the
    /// message when it cannot be compared.
    fn read(self, name: &str) -> Result<Option<String>, String> {
        match self {
            Version::Ready(text) => Ok(text),
            Version::Commit(repo, id, path) => {
                let max = coris_project::doc::MAX_FILE_BYTES;
                match repo.file_at(&id, &path, max).map_err(|e| e.to_string())? {
                    FileText::Text(text) => Ok(Some(text)),
                    FileText::Missing => Ok(None),
                    FileText::Binary => {
                        Err(format!("{name} is a binary file; it cannot be compared."))
                    }
                    FileText::TooLarge => Err(format!("{name} is too large to compare.")),
                }
            }
            Version::Save(history, id) => history
                .lock()
                .ok()
                .and_then(|h| h.content(id).ok().flatten())
                .map(Some)
                .ok_or_else(|| "That save is no longer in local history.".to_owned()),
        }
    }
}

/// What the read of a file found.
struct Read {
    repo: Option<(Arc<GitRepository>, PathBuf)>,
    log: Option<coris_git::FileLog>,
    commits: Vec<TimelineEntry>,
    done: bool,
    saves: Vec<TimelineEntry>,
}

fn read_file(file: &Path, history: &Mutex<LocalHistory>) -> Read {
    let saves = save_entries(history, file);
    let found = file
        .parent()
        .and_then(|dir| GitRepository::open(dir).ok())
        .map(|repo| {
            let root = canonical(repo.root());
            (Arc::new(repo), root)
        });
    let Some((repo, root)) = found else {
        return Read {
            repo: None,
            log: None,
            commits: Vec::new(),
            done: true,
            saves,
        };
    };
    let log = file
        .strip_prefix(&root)
        .ok()
        .and_then(|rel| repo.file_log(rel).ok());
    let (log, commits, done) = match log {
        Some(mut log) => {
            let page = log.next_page(PAGE).unwrap_or_default();
            let done = log.done();
            (
                Some(log),
                page.into_iter().map(commit_entry).collect(),
                done,
            )
        }
        None => (None, Vec::new(), true),
    };
    Read {
        repo: Some((repo, root)),
        log,
        commits,
        done,
        saves,
    }
}

impl Shell {
    /// The file of the active editor tab, canonical; `None` when no file
    /// tab is open; unchanged (outer `None`) when another tab is active.
    fn timeline_active_file(&self, cx: &Context<Self>) -> Option<Option<PathBuf>> {
        let editors = self.editors.read(cx);
        match self.active_doc().and_then(|id| editors.doc(id)) {
            Some(doc) => Some(Some(canonical(&doc.path))),
            None if editors.docs().is_empty() => Some(None),
            None => None,
        }
    }

    /// The center tab changed: follow its file unless pinned.
    pub(crate) fn timeline_follow(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.timeline_active_file(cx) else {
            return;
        };
        if self.timeline.model.follow(file.as_deref()) {
            self.timeline_started(cx);
        }
    }

    pub(crate) fn timeline_toggle_pin(&mut self, cx: &mut Context<Self>) {
        let pinned = !self.timeline.model.pinned();
        let active = self.timeline_active_file(cx).flatten();
        if self.timeline.model.set_pinned(pinned, active.as_deref()) {
            self.timeline_started(cx);
        }
        cx.notify();
    }

    /// A new file is followed: work out its place and read it.
    fn timeline_started(&mut self, cx: &mut Context<Self>) {
        self.timeline.selected = None;
        self.timeline.menu = None;
        self.timeline.repo = None;
        self.timeline.log = None;
        self.timeline.edits_seen.clear();
        self.timeline.place = self
            .timeline
            .model
            .file()
            .map(|file| self.timeline_place(file))
            .unwrap_or_default();
        self.timeline_read(cx);
    }

    /// The workspace folder that holds `file`, and its directory in it.
    fn timeline_place(&self, file: &Path) -> (String, String) {
        let dir = file.parent().unwrap_or(file);
        for project in &self.workspace.projects {
            let root = canonical(&project.root);
            if let Ok(rel) = dir.strip_prefix(&root) {
                return (project.name.clone(), rel.to_string_lossy().into_owned());
            }
        }
        (String::new(), dir.to_string_lossy().into_owned())
    }

    /// Reads the followed file's commits (keeping how many are shown),
    /// agent edits and saves.
    pub(crate) fn timeline_read(&mut self, cx: &mut Context<Self>) {
        self.timeline.generation += 1;
        self.timeline.paging = None;
        let Some(file) = self.timeline.model.file().map(Path::to_path_buf) else {
            self.timeline.reading = None;
            cx.notify();
            return;
        };
        self.timeline.edits_seen.clear();
        self.timeline_edits(cx);
        let generation = self.timeline.generation;
        let history = self.timeline.history.clone();
        let job = cx
            .background_executor()
            .spawn(async move { read_file(&file, &history) });
        self.timeline.reading = Some(cx.spawn(async move |this, cx| {
            let read = job.await;
            this.update(cx, |this, cx| {
                let view = &mut this.timeline;
                if view.generation != generation {
                    return;
                }
                view.repo = read.repo;
                view.log = read.log;
                view.model.set_commits(read.commits, read.done, false);
                view.model.set_saves(read.saves);
                view.reading = None;
                this.timeline_fill(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Reads commit pages while the shown list is cut by the last one read.
    fn timeline_fill(&mut self, cx: &mut Context<Self>) {
        if !self.timeline.model.needs_commits() || self.timeline.paging.is_some() {
            return;
        }
        let Some(mut log) = self.timeline.log.take() else {
            return;
        };
        let generation = self.timeline.generation;
        let job = cx.background_executor().spawn(async move {
            let page = log.next_page(PAGE).unwrap_or_default();
            (log, page)
        });
        self.timeline.paging = Some(cx.spawn(async move |this, cx| {
            let (log, page) = job.await;
            this.update(cx, |this, cx| {
                let view = &mut this.timeline;
                view.paging = None;
                if view.generation != generation {
                    return;
                }
                let done = log.done();
                view.model
                    .set_commits(page.into_iter().map(commit_entry).collect(), done, true);
                view.log = Some(log);
                this.timeline_fill(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    pub(crate) fn timeline_load_more(&mut self, cx: &mut Context<Self>) {
        self.timeline.model.load_more();
        self.timeline_fill(cx);
        cx.notify();
    }

    /// The followed file's agent edits, from every session's review store;
    /// read again only when a store changed (R6, R11).
    pub(crate) fn timeline_edits(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.timeline.model.file().map(Path::to_path_buf) else {
            return;
        };
        let agents = self.agents.read(cx);
        let seen: Vec<(String, u64)> = agents
            .sessions()
            .iter()
            .map(|s| (s.info.id.0.clone(), s.review.revision()))
            .collect();
        if seen == self.timeline.edits_seen {
            return;
        }
        let mut entries = Vec::new();
        let mut texts = std::collections::HashMap::new();
        for s in agents.sessions() {
            for edit in s.review.file_edits(&file) {
                let session = s.info.id.0.clone();
                let at = s
                    .conversation
                    .turn_ended_at(edit.turn)
                    .unwrap_or_else(now_ms);
                entries.push(TimelineEntry::agent_edit(
                    EditFields {
                        session: session.clone(),
                        session_title: s.info.title.clone(),
                        agent: s.info.agent_name.clone(),
                        turn: edit.turn,
                        added: edit.added,
                        removed: edit.removed,
                        rejected: edit.rejected,
                    },
                    at,
                ));
                texts.insert((session, edit.turn), (edit.before, edit.after));
            }
        }
        self.timeline.edits_seen = seen;
        self.timeline.edit_texts = texts;
        self.timeline.model.set_edits(entries);
        cx.notify();
    }

    /// A save by the user: kept in local history, and listed when it is the
    /// followed file (R8).
    pub(crate) fn timeline_saved(&mut self, path: &Path, text: String, cx: &mut Context<Self>) {
        let file = canonical(path);
        let history = self.timeline.history.clone();
        let followed = self.timeline.model.file() == Some(file.as_path());
        let generation = self.timeline.generation;
        let job = cx.background_executor().spawn(async move {
            if let Ok(mut h) = history.lock() {
                let _ = h.record(&file, now_ms(), &text);
            }
            followed.then(|| save_entries(&history, &file))
        });
        cx.spawn(async move |this, cx| {
            let Some(saves) = job.await else { return };
            this.update(cx, |this, cx| {
                if this.timeline.generation == generation {
                    this.timeline.model.set_saves(saves);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Something that may change the history happened: read again once
    /// changes settle.
    pub(crate) fn timeline_reread_soon(&mut self, cx: &mut Context<Self>) {
        if self.timeline.model.file().is_none() {
            return;
        }
        self.timeline.reread = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REREAD_DELAY).await;
            this.update(cx, |this, cx| this.timeline_read(cx)).ok();
        }));
    }

    /// A directory changed on disk: the followed file's.
    pub(crate) fn timeline_dir_changed(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let followed = self
            .timeline
            .model
            .file()
            .and_then(Path::parent)
            .is_some_and(|parent| parent == canonical(dir));
        if followed {
            self.timeline_reread_soon(cx);
        }
    }

    /// A repository's status changed: the one holding the followed file.
    pub(crate) fn timeline_repo_changed(&mut self, root: &Path, cx: &mut Context<Self>) {
        if self
            .timeline
            .repo
            .as_ref()
            .is_some_and(|(_, ours)| *ours == canonical(root))
        {
            self.timeline_reread_soon(cx);
        }
    }

    pub(crate) fn timeline_set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.timeline.model.set_filter(filter);
        self.timeline.selected = None;
        self.timeline_fill(cx);
        self.save_layout(cx);
        cx.notify();
    }

    /// Where the text of `entry` comes from.
    fn timeline_version(&self, entry: &TimelineEntry) -> Version {
        match &entry.kind {
            EntryKind::Commit(c) => match &self.timeline.repo {
                Some((repo, _)) => {
                    Version::Commit(repo.clone(), CommitId(c.id.clone()), c.path.clone())
                }
                None => Version::Ready(None),
            },
            EntryKind::AgentEdit(e) => Version::Ready(
                self.timeline
                    .edit_texts
                    .get(&(e.session.clone(), e.turn))
                    .and_then(|(_, after)| after.clone()),
            ),
            EntryKind::Save(id) => Version::Save(self.timeline.history.clone(), *id),
        }
    }

    /// The followed file's root for a diff tab and its path under it.
    fn timeline_diff_place(&self, file: &Path) -> (PathBuf, PathBuf) {
        if let Some((_, root)) = &self.timeline.repo
            && let Ok(rel) = file.strip_prefix(root)
        {
            return (root.clone(), rel.to_path_buf());
        }
        let parent = file.parent().unwrap_or(file).to_path_buf();
        let name = file.file_name().map(PathBuf::from).unwrap_or_default();
        (parent, name)
    }

    /// Reads two versions, then opens them in a diff tab titled
    /// "<file> (<left>) ↔ (<right>)".
    fn timeline_open_diff(
        &mut self,
        old: Option<(Version, String)>,
        new: (Version, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.timeline.model.file().map(Path::to_path_buf) else {
            return;
        };
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = match &old {
            Some((_, left)) => format!("{name} ({left}) \u{2194} ({})", new.1),
            None => format!("{name} ({})", new.1),
        };
        let (root, path) = self.timeline_diff_place(&file);
        let reading = name.clone();
        let job = cx.background_executor().spawn(async move {
            let old = match old {
                Some((version, _)) => version.read(&reading)?,
                None => None,
            };
            Ok::<_, String>((old, new.0.read(&reading)?))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = job.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok((old, new)) => {
                    let key = DiffKey::Texts {
                        root,
                        path,
                        title,
                        old,
                        new,
                    };
                    let id = this.diffs.update(cx, |d, cx| d.open_texts(key, cx));
                    this.select_center(CenterTab::Diff(id), cx);
                }
                Err(message) => toast::show(Toast::error(message), window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// A click on an entry: a commit or a save against the entry before it;
    /// an agent edit, its own before and after (R5).
    pub(crate) fn timeline_compare(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = now_ms();
        let Some(entry) = self.timeline.model.shown().get(index).copied().cloned() else {
            return;
        };
        if let EntryKind::AgentEdit(e) = &entry.kind {
            let (before, after) = self
                .timeline
                .edit_texts
                .get(&(e.session.clone(), e.turn))
                .cloned()
                .unwrap_or_default();
            let old = (Version::Ready(before), "Before".to_owned());
            let new = (Version::Ready(after), e.agent.clone());
            return self.timeline_open_diff(Some(old), new, window, cx);
        }
        let before = self.timeline.model.before(index).cloned();
        let old = before.map(|b| (self.timeline_version(&b), b.side_label(now)));
        let new = (self.timeline_version(&entry), entry.side_label(now));
        self.timeline_open_diff(old, new, window, cx);
    }

    /// The buffer's text, or the file's on disk when it is not open.
    fn timeline_current(&self, file: &Path, cx: &Context<Self>) -> Version {
        let editors = self.editors.read(cx);
        match editors
            .docs_of(file)
            .first()
            .and_then(|id| editors.text(*id, cx))
        {
            Some(text) => Version::Ready(Some(text)),
            None => Version::Ready(coris_project::doc::read_text(file).ok().map(|l| l.text)),
        }
    }

    pub(crate) fn timeline_menu_item(
        &mut self,
        index: usize,
        item: MenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = now_ms();
        let Some(entry) = self.timeline.model.shown().get(index).copied().cloned() else {
            return;
        };
        let Some(file) = self.timeline.model.file().map(Path::to_path_buf) else {
            return;
        };
        match item {
            MenuItem::CompareWithFile => {
                let old = (self.timeline_version(&entry), entry.side_label(now));
                let new = (self.timeline_current(&file, cx), "Current".to_owned());
                self.timeline_open_diff(Some(old), new, window, cx);
            }
            MenuItem::Restore => self.timeline_restore(&entry, file, window, cx),
            MenuItem::CopyCommitId => {
                if let Some(id) = entry.commit_id() {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()));
                }
            }
            MenuItem::OpenSession => {
                if let Some((session, turn)) = entry.session() {
                    let id = SessionId(session.to_owned());
                    self.select_session(&id, window, cx);
                    self.agents
                        .update(cx, |agents, cx| agents.reveal_turn(&id, turn, cx));
                }
            }
        }
    }

    /// Puts the entry's text in the file's buffer as one edit, unsaved
    /// (FR-006).
    fn timeline_restore(
        &mut self,
        entry: &TimelineEntry,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let version = self.timeline_version(entry);
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let job = cx
            .background_executor()
            .spawn(async move { version.read(&name) });
        cx.spawn_in(window, async move |this, cx| {
            let read = job.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok(text) => {
                    // The file's tab is shown, so the change is seen.
                    this.open_file(file.clone(), window, cx);
                    let editors = this.editors.read(cx);
                    let Some(state) = editors
                        .docs_of(&file)
                        .first()
                        .and_then(|id| editors.doc(*id))
                        .map(|doc| doc.state.clone())
                    else {
                        return;
                    };
                    let text: gpui_kit::SharedString = text.unwrap_or_default().into();
                    state.update(cx, |state, cx| state.replace_all(text, window, cx));
                }
                Err(message) => toast::show(Toast::error(message), window, cx),
            })
            .ok();
        })
        .detach();
    }
}
