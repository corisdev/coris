//! Replacing the results of the Search view in files, and taking it back
//! (`specs/072-replace-in-files`).
//!
//! One replacement, or one Undo, runs at a time. Files open in a tab are done
//! here, one per turn; the others in the background, from a queue that a file
//! leaves when it is opened meanwhile, so what the user types in it is never
//! written over (research R5). The last replacement that changed something can
//! be undone; its record holds the replaced pieces, not the files (R6).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use coris_project::doc::normalize;
use coris_project::replace::{
    FileError, LineOutcome, Replacement, UndoText, replace_file, undo_file,
};
use coris_project::results::{FileLines, Settled};
use coris_workspace::local_history::LocalHistory;
use futures::FutureExt as _;
use gpui_kit::{App, AppContext as _, Context, Task, Window};

use crate::Shell;
use crate::dialog;
use crate::editor::{DocId, canonical};
use crate::search::{Progress, ReplaceRequest, group};
use crate::timelining::now_ms;
use crate::toast::{self, Toast};

/// How often what the background did is taken in.
const FLUSH: Duration = Duration::from_millis(50);
/// Shorter runs show no progress.
const SHOW_AFTER: Duration = Duration::from_secs(1);
/// Saves recorded in local history at once (R8).
const HISTORY_BATCH: usize = 64;
/// The message of the last replacement or Undo; a new one takes its place.
const TOAST_KEY: &str = "files-change";
/// Files a message names; the rest are behind a link in the Search view.
const NAMED: usize = 3;
/// The most of the new text in the dialog's title.
const TITLE_CHARS: usize = 40;

/// A file of the last replacement, for its Undo.
#[derive(Clone, Debug)]
pub(crate) struct UndoFile {
    pub(crate) root: PathBuf,
    pub(crate) rel: PathBuf,
    pub(crate) text: UndoText,
    /// It was replaced in a tab with unsaved edits, not on disk.
    pub(crate) tab: bool,
}

#[derive(Clone, Debug)]
enum Change {
    Replace(FileLines),
    Undo(UndoFile),
}

/// One file to do.
#[derive(Debug)]
struct Work {
    change: Change,
    /// Where the file is, links in its folder's path followed: what an open
    /// file goes by.
    real: PathBuf,
}

impl Work {
    fn rel(&self) -> &Path {
        match &self.change {
            Change::Replace(file) => &file.rel,
            Change::Undo(file) => &file.rel,
        }
    }
}

enum Outcome {
    Replaced {
        lines: Vec<LineOutcome>,
        /// `None` when nothing changed.
        undo: Option<UndoText>,
        tab: bool,
    },
    PutBack,
    /// Changed since the replacement, so not put back.
    Left,
}

struct Did {
    work: Work,
    result: Result<Outcome, FileError>,
}

/// The files still to do, shared with the background.
#[derive(Default)]
struct Queue {
    work: Mutex<VecDeque<Work>>,
    /// The interface waits for `work`: the background lets it in first.
    wanted: AtomicBool,
    cancel: AtomicBool,
}

impl Queue {
    fn take(&self) -> MutexGuard<'_, VecDeque<Work>> {
        self.wanted.store(true, Ordering::SeqCst);
        let work = self.work.lock().unwrap_or_else(|e| e.into_inner());
        self.wanted.store(false, Ordering::SeqCst);
        work
    }
}

struct Running {
    queue: Arc<Queue>,
    with: Option<Replacement>,
    /// The search whose list is replaced; `None` for an Undo.
    generation: Option<u64>,
    /// One line, by its own button.
    one: bool,
    total: usize,
    started: Instant,
    undo: Vec<UndoFile>,
    report: Report,
    _task: Task<()>,
}

impl Drop for Running {
    /// A closed window, or another workspace, stops after the file being
    /// written.
    fn drop(&mut self) {
        self.queue.cancel.store(true, Ordering::SeqCst);
    }
}

/// What the shell keeps of replacing in files.
#[derive(Default)]
pub struct Replacing {
    running: Option<Running>,
    /// The last change and its number, which its message's Undo names.
    last: Option<(u64, Vec<UndoFile>)>,
    changes: u64,
    /// A change of a language server is being made (`075`).
    pub(crate) changing: bool,
    /// The title and the files of the last one that failed.
    failed: (String, Vec<FileError>),
}

impl Replacing {
    /// Whether another change may begin, or why not.
    pub(crate) fn free(&self) -> Result<(), &'static str> {
        if self.running.is_some() || self.changing {
            Err("files are being changed")
        } else {
            Ok(())
        }
    }

    /// `files` can be put back from now on, in place of what could before.
    pub(crate) fn keep(&mut self, files: Vec<UndoFile>) {
        self.changes += 1;
        self.last = Some((self.changes, files));
    }
}

/// What a replacement or an Undo did, for its message.
#[derive(Debug, Default)]
struct Report {
    undo: bool,
    /// The new text is empty.
    deleted: bool,
    /// Matches replaced.
    matches: usize,
    /// Files replaced or put back.
    files: usize,
    /// Matches left alone because their line changed.
    skipped: usize,
    unsaved: usize,
    failed: Vec<FileError>,
    /// Files an Undo left because they changed since.
    left: Vec<PathBuf>,
    done: usize,
    stopped: bool,
}

/// "1 match", "1,200 matches".
pub(crate) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", group(n), if n == 1 { one } else { many })
}

pub(crate) fn files(n: usize) -> String {
    count(n, "file", "files")
}

fn matches(n: usize) -> String {
    count(n, "match", "matches")
}

/// "a, b and c", "a, b, c and 4 more".
pub(crate) fn some(names: Vec<String>) -> String {
    let more = names.len().saturating_sub(NAMED);
    let mut names = names;
    names.truncate(NAMED);
    if more > 0 {
        return format!("{} and {} more", names.join(", "), group(more));
    }
    match names.pop() {
        Some(last) if !names.is_empty() => format!("{} and {last}", names.join(", ")),
        Some(last) => last,
        None => String::new(),
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Report {
    fn add(&mut self, did: &Did) {
        self.done += 1;
        match &did.result {
            Ok(Outcome::Replaced { lines, undo, tab }) => {
                if undo.is_some() {
                    self.files += 1;
                    self.unsaved += usize::from(*tab);
                }
                let Change::Replace(file) = &did.work.change else {
                    return;
                };
                for (listed, line) in file.lines.iter().zip(lines) {
                    match line {
                        LineOutcome::Replaced { matches, .. } => self.matches += matches,
                        LineOutcome::Changed => self.skipped += listed.count,
                        LineOutcome::Same => {}
                    }
                }
            }
            Ok(Outcome::PutBack) => self.files += 1,
            Ok(Outcome::Left) => self.left.push(did.work.rel().to_owned()),
            Err(e) => self.failed.push(e.clone()),
        }
    }

    /// The message, and its second line (`contracts/commands.md`).
    fn message(&self) -> (String, Option<String>) {
        let mut text = match (self.undo, self.files) {
            (true, 0) => "Nothing was put back".to_owned(),
            (true, n) => format!("Put back {}", files(n)),
            (false, 0) => "Nothing was replaced".to_owned(),
            (false, n) => {
                let verb = if self.deleted { "Deleted" } else { "Replaced" };
                format!("{verb} {} in {}", matches(self.matches), files(n))
            }
        };
        if self.stopped {
            text.push_str(", then stopped");
        }
        let mut parts = Vec::new();
        if self.unsaved > 0 {
            parts.push(format!("{} left unsaved", files(self.unsaved)));
        }
        if self.skipped > 0 {
            let whose = if self.skipped == 1 {
                "its line"
            } else {
                "their lines"
            };
            parts.push(format!(
                "{} skipped: {whose} changed",
                matches(self.skipped)
            ));
        }
        if !self.left.is_empty() {
            let names = self.left.iter().map(|p| file_name(p)).collect();
            parts.push(format!("Left as they are, changed since: {}", some(names)));
        }
        if !self.failed.is_empty() {
            let what = if self.undo { "put back" } else { "replaced" };
            let names = self.failed.iter();
            let names = names.map(|e| format!("{} ({})", file_name(&e.path), e.reason));
            parts.push(format!("Not {what}: {}", some(names.collect())));
        }
        (text, (!parts.is_empty()).then(|| parts.join(" \u{b7} ")))
    }

    /// Every file that was left alone, and the title over them, when the
    /// message does not name them all.
    fn not_named(&self) -> Option<(String, Vec<FileError>)> {
        let left = self.left.iter().map(|path| FileError {
            path: path.clone(),
            reason: "changed since".into(),
        });
        let all: Vec<FileError> = self.failed.iter().cloned().chain(left).collect();
        let what = if self.undo { "put back" } else { "replaced" };
        (self.failed.len() > NAMED || self.left.len() > NAMED)
            .then(|| (format!("{} not {what}", files(all.len())), all))
    }
}

/// The title of the dialog before many matches are replaced.
fn question(request: &ReplaceRequest) -> String {
    let n: usize = (request.files.iter())
        .flat_map(|f| f.lines.iter().map(|l| l.count))
        .sum();
    let what = if request.first {
        format!("the first {}", matches(n))
    } else {
        matches(n)
    };
    let within = files(request.files.len());
    let with = &request.with.with;
    if with.is_empty() {
        return format!("Delete {what} in {within}?");
    }
    let with = match with.char_indices().nth(TITLE_CHARS) {
        Some((end, _)) => format!("{}\u{2026}", &with[..end]),
        None => with.clone(),
    };
    format!("Replace {what} in {within} with '{with}'?")
}

/// Does a file that no tab shows; also the text it has now, as an editor
/// holds it, when it was written.
fn on_disk(work: Work, with: Option<&Replacement>) -> (Did, Option<String>) {
    let mut text = None;
    let result = match (&work.change, with) {
        (Change::Replace(file), Some(with)) => {
            replace_file(&file.root, &file.rel, &file.lines, with, false).map(|done| {
                let applied = done.applied;
                let undo = (!applied.pieces.is_empty()).then(|| UndoText::new(&applied));
                if undo.is_some() {
                    text = Some(normalize(&applied.text).0);
                }
                Outcome::Replaced {
                    lines: applied.outcomes,
                    undo,
                    tab: false,
                }
            })
        }
        // Its tab was closed since.
        (Change::Undo(file), _) if file.tab => Ok(Outcome::Left),
        (Change::Undo(file), _) => {
            undo_file(&file.root, &file.rel, &file.text, false).map(|done| match done {
                Some((before, _)) => {
                    text = Some(normalize(&before).0);
                    Outcome::PutBack
                }
                None => Outcome::Left,
            })
        }
        (Change::Replace(_), None) => Ok(Outcome::Left),
    };
    (Did { work, result }, text)
}

/// Does what is in the queue until it is empty or cancelled.
fn work_off(
    queue: &Queue,
    with: Option<&Replacement>,
    history: &Mutex<LocalHistory>,
    done: &Mutex<Vec<Did>>,
) {
    let mut saves: Vec<(PathBuf, String)> = Vec::new();
    let record = |saves: &mut Vec<(PathBuf, String)>| {
        if let Ok(mut history) = history.lock() {
            let _ = history.record_all(saves, now_ms());
        }
        saves.clear();
    };
    while !queue.cancel.load(Ordering::SeqCst) {
        while queue.wanted.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        // Held while the file is written: opening it waits for the end.
        let mut work = queue.work.lock().unwrap_or_else(|e| e.into_inner());
        let Some(next) = work.pop_front() else { break };
        let real = next.real.clone();
        let (did, text) = on_disk(next, with);
        drop(work);
        done.lock().unwrap_or_else(|e| e.into_inner()).push(did);
        if let Some(text) = text {
            saves.push((real, text));
        }
        if saves.len() == HISTORY_BATCH {
            record(&mut saves);
        }
    }
    if !saves.is_empty() {
        record(&mut saves);
    }
}

impl Shell {
    /// Replace or Replace All was pressed in the Search view.
    pub(crate) fn request_replace(
        &mut self,
        request: ReplaceRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !request.ask {
            self.replace_now(request, window, cx);
            return;
        }
        let title = question(&request).into();
        let body = "Files open with unsaved edits are changed but not saved. You can undo this.";
        let delete = request.with.with.is_empty();
        let shell = cx.entity().downgrade();
        let run = move |window: &mut Window, cx: &mut App| {
            let request = request.clone();
            shell
                .update(cx, |this, cx| this.replace_now(request, window, cx))
                .ok();
        };
        if delete {
            let destructive = dialog::Destructive {
                title,
                names: Vec::new(),
                consequence: body.into(),
                confirm: "Delete".into(),
                on_confirm: Rc::new(run),
                typed: None,
            };
            dialog::destructive(destructive, window, cx);
        } else {
            let confirm = dialog::Confirm {
                title,
                body: body.into(),
                confirm: "Replace".into(),
                dont_ask: false,
                on_confirm: Rc::new(move |_, window, cx| run(window, cx)),
            };
            dialog::confirm(confirm, window, cx);
        }
    }

    fn replace_now(
        &mut self,
        request: ReplaceRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let report = Report {
            deleted: request.with.with.is_empty(),
            ..Report::default()
        };
        let changes = request.files.into_iter().map(Change::Replace).collect();
        let of = Some((request.generation, request.one));
        self.run_files(changes, Some(request.with), of, report, window, cx);
    }

    /// Whether "Undo Last Change in Files" can act, or why not.
    pub(crate) fn can_undo_files(&self) -> Result<(), &'static str> {
        self.replacing.free()?;
        if self.replacing.last.is_none() {
            Err("nothing was changed in files")
        } else {
            Ok(())
        }
    }

    /// Puts the files of the last replacement back.
    pub(crate) fn undo_files_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_undo_files().is_err() {
            return;
        }
        let Some((_, files)) = self.replacing.last.take() else {
            return;
        };
        let changes = files.into_iter().map(Change::Undo).collect();
        let report = Report {
            undo: true,
            ..Report::default()
        };
        self.run_files(changes, None, None, report, window, cx);
    }

    /// Cancel: what is done stays done.
    pub(crate) fn stop_replacing(&mut self) {
        if let Some(running) = &self.replacing.running {
            running.queue.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// `of`: the search replaced in, and whether it is one line of it.
    fn run_files(
        &mut self,
        changes: Vec<Change>,
        with: Option<Replacement>,
        of: Option<(u64, bool)>,
        report: Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.replacing.free().is_err() || changes.is_empty() {
            return;
        }
        let mut roots: Vec<(PathBuf, PathBuf)> = Vec::new();
        let work: VecDeque<Work> = changes
            .into_iter()
            .map(|change| {
                let (root, rel) = match &change {
                    Change::Replace(file) => (&file.root, &file.rel),
                    Change::Undo(file) => (&file.root, &file.rel),
                };
                let known = roots.iter().position(|(r, _)| r == root);
                let at = known.unwrap_or_else(|| {
                    roots.push((root.clone(), canonical(root)));
                    roots.len() - 1
                });
                let real = roots[at].1.join(rel);
                Work { change, real }
            })
            .collect();
        let total = work.len();
        let queue = Arc::new(Queue {
            work: Mutex::new(work),
            ..Queue::default()
        });
        self.search
            .update(cx, |search, cx| search.replacing_started(cx));
        let history = self.timeline.history.clone();
        let (theirs, replacement) = (queue.clone(), with.clone());
        let task = cx.spawn_in(window, async move |this, cx| {
            // One open file per turn, so the window stays responsive.
            while let Ok(true) =
                this.update_in(cx, |this, window, cx| this.change_next_open(window, cx))
            {
                this.update(cx, |this, cx| this.show_progress(cx)).ok();
                cx.background_spawn(async {}).await;
            }
            let done: Arc<Mutex<Vec<Did>>> = Arc::default();
            let sink = done.clone();
            let mut worker = cx
                .background_spawn(async move {
                    work_off(&theirs, replacement.as_ref(), &history, &sink);
                })
                .fuse();
            loop {
                let mut tick = cx.background_executor().timer(FLUSH).fuse();
                let ended = futures::select_biased! {
                    _ = worker => true,
                    _ = tick => false,
                };
                let batch = std::mem::take(&mut *done.lock().unwrap_or_else(|e| e.into_inner()));
                let alive = this.update_in(cx, |this, window, cx| {
                    this.files_done(batch, cx);
                    if ended {
                        this.replacing_ended(window, cx);
                    }
                });
                if alive.is_err() || ended {
                    return;
                }
            }
        });
        self.replacing.running = Some(Running {
            queue,
            with,
            generation: of.map(|(generation, _)| generation),
            one: of.is_some_and(|(_, one)| one),
            total,
            started: cx.background_executor().now(),
            undo: Vec::new(),
            report,
            _task: task,
        });
        cx.notify();
    }

    /// Does the next file of the queue that is open, in its tab. False when
    /// there is none.
    fn change_next_open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(running) = &self.replacing.running else {
            return false;
        };
        if running.queue.cancel.load(Ordering::SeqCst) {
            return false;
        }
        let editors = self.editors.read(cx);
        let next = {
            let mut work = running.queue.take();
            let open = |w: &Work| editors.docs().iter().find(|d| d.key == w.real);
            let found = (work.iter().enumerate()).find_map(|(at, w)| Some((at, open(w)?.id)));
            found.and_then(|(at, id)| Some((work.remove(at)?, id)))
        };
        let Some((work, id)) = next else {
            return false;
        };
        let with = running.with.clone();
        let result = self.change_open(id, &work.change, with.as_ref(), window, cx);
        self.files_done(vec![Did { work, result }], cx);
        true
    }

    fn change_open(
        &mut self,
        id: DocId,
        change: &Change,
        with: Option<&Replacement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Outcome, FileError> {
        self.editors.update(cx, |editors, cx| match (change, with) {
            (Change::Replace(file), Some(with)) => {
                let done = editors.replace_in_file(id, file, with, window, cx)?;
                Ok(Outcome::Replaced {
                    lines: done.outcomes,
                    undo: done.undo,
                    tab: done.unsaved,
                })
            }
            (Change::Undo(file), _) => {
                let (root, rel) = (&file.root, &file.rel);
                let back = editors.undo_in_file(id, root, rel, &file.text, file.tab, window, cx)?;
                Ok(if back {
                    Outcome::PutBack
                } else {
                    Outcome::Left
                })
            }
            (Change::Replace(_), None) => Ok(Outcome::Left),
        })
    }

    /// Tabs opened: a file still in the queue is done in its tab from now on,
    /// and one done meanwhile is read again, before the user can type.
    pub(crate) fn replacing_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.replacing.running.is_none() {
            return;
        }
        while self.change_next_open(window, cx) {}
        self.look_at_disk(window, cx);
    }

    /// Reads again what changed on disk under tabs without unsaved edits.
    pub(crate) fn look_at_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editors.update(cx, |editors, cx| {
            let clean: Vec<DocId> = editors
                .docs()
                .iter()
                .map(|d| d.id)
                .filter(|id| !editors.is_modified(*id))
                .collect();
            for id in clean {
                editors.check(id, window, cx);
            }
        });
    }

    /// Takes in what became of these files.
    fn files_done(&mut self, batch: Vec<Did>, cx: &mut Context<Self>) {
        let Some(running) = &mut self.replacing.running else {
            return;
        };
        let mut settled = Vec::new();
        for did in batch {
            running.report.add(&did);
            if let (Change::Replace(file), Ok(Outcome::Replaced { lines, undo, tab })) =
                (did.work.change, did.result)
            {
                settled.push(Settled {
                    path: file.path(),
                    listed: file.lines,
                    outcomes: lines,
                });
                running.undo.extend(undo.map(|text| UndoFile {
                    root: file.root,
                    rel: file.rel,
                    text,
                    tab,
                }));
            }
        }
        if let Some(generation) = running.generation
            && !settled.is_empty()
        {
            self.search
                .update(cx, |search, cx| search.settle(generation, &settled, cx));
        }
        self.show_progress(cx);
    }

    fn show_progress(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(running) = &self.replacing.running
            && now.duration_since(running.started) >= SHOW_AFTER
        {
            let progress = Progress {
                undo: running.report.undo,
                done: running.report.done,
                total: running.total,
            };
            self.search
                .update(cx, |search, cx| search.set_progress(progress, cx));
        }
    }

    fn replacing_ended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut running) = self.replacing.running.take() else {
            return;
        };
        let mut report = std::mem::take(&mut running.report);
        let rest: Vec<Work> = running.queue.take().drain(..).collect();
        report.stopped = !rest.is_empty();
        let mut change = std::mem::take(&mut running.undo);
        // What a stopped Undo did not reach can still be undone.
        change.extend(rest.into_iter().filter_map(|w| match w.change {
            Change::Undo(file) => Some(file),
            Change::Replace(_) => None,
        }));
        let undoable = !change.is_empty();
        if undoable {
            self.replacing.keep(change);
        }
        self.replacing.failed = report.not_named().unwrap_or_default();
        let link = Some(self.replacing.failed.0.clone()).filter(|title| !title.is_empty());
        self.search.update(cx, |search, cx| {
            search.replacing_ended(running.generation, report.undo, link, cx);
            if running.one && report.matches > 0 && running.generation == Some(search.generation())
            {
                search.open_selected(cx);
            }
        });
        self.timeline_reread_soon(cx);
        let (text, detail) = report.message();
        // One line that was replaced says nothing (FR-011).
        if !running.one || detail.is_some() {
            let mut message = if report.files > 0 {
                Toast::done(text)
            } else {
                Toast::note(text)
            };
            if let Some(detail) = detail {
                message = message.detail(detail).wrap();
            }
            self.show_files_change(message, undoable, window, cx);
        }
        cx.notify();
    }

    /// Shows what the last change in files did, with Undo when it can be
    /// taken back.
    pub(crate) fn show_files_change(
        &self,
        mut message: Toast,
        undoable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if undoable {
            let shell = cx.entity().downgrade();
            let change = self.replacing.changes;
            message = message.action(
                "Undo",
                Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| {
                            // Not a later change than the message is of.
                            if this.replacing.last.as_ref().is_some_and(|l| l.0 == change) {
                                this.undo_files_change(window, cx);
                            }
                        })
                        .ok();
                }),
            );
        }
        toast::show(message.key(TOAST_KEY), window, cx);
    }

    /// The link under the summary: every file that was left alone, and why.
    pub(crate) fn show_failures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (title, files) = &self.replacing.failed;
        let lines = files.iter().map(|e| e.to_string().into()).collect();
        dialog::listed_files(title.clone().into(), lines, window, cx);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_settings::AutoSave;
    use coris_workspace::Workspace;
    use gpui_kit::component::Root;
    use gpui_kit::component::input::{InputState, Position};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, TestAppContext, WindowHandle};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    /// Puts text in a field and waits out the pause of the search.
    fn fill(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        input: &Entity<InputState>,
        text: &str,
    ) {
        let text = text.to_owned();
        with(cx, window, |window, cx| {
            input.update(cx, |input, cx| {
                input.set_value("", window, cx);
                input.insert(text, window, cx);
            })
        });
        settle(cx, window);
    }

    fn settle(cx: &mut TestAppContext, window: WindowHandle<Root>) {
        cx.executor().advance_clock(Duration::from_millis(250));
        cx.run_until_parked();
        with(cx, window, |_, _| {});
    }

    /// Shows the Search view with `find` searched for and `with_text` typed.
    pub(crate) fn search(cx: &mut TestAppContext, o: &Opened, find: &str, with_text: &str) {
        let panel = cx.update(|cx| o.shell.read(cx).search.clone());
        click(cx, o.window, "right-tab-Search");
        let (input, replace) = cx.update(|cx| {
            let panel = panel.read(cx);
            (panel.input.clone(), panel.replace.clone())
        });
        fill(cx, o.window, &input, find);
        fill(cx, o.window, &replace, with_text);
    }

    /// Clicks, and leaves the work it starts undone.
    fn click_only(cx: &mut TestAppContext, o: &Opened, id: &str) {
        let id = id.to_owned();
        with(cx, o.window, |window, cx| window.click(id, cx));
    }

    /// Presses Replace All and starts it, without letting it work.
    fn start(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "search-replace-all");
        click_only(cx, o, "dialog-confirm");
        assert!(cx.update(|cx| o.shell.read(cx).replacing.running.is_some()));
    }

    fn replace_all(cx: &mut TestAppContext, o: &Opened) {
        start(cx, o);
        settle(cx, o.window);
    }

    fn act<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let shell = o.shell.clone();
        with(cx, o.window, |window, cx| {
            shell.update(cx, |shell, cx| f(shell, window, cx))
        })
    }

    fn undo(cx: &mut TestAppContext, o: &Opened) {
        act(cx, o, |s, w, cx| s.undo_files_change(w, cx));
        settle(cx, o.window);
    }

    /// The first line and the details of the message shown last.
    pub(crate) fn message(cx: &mut TestAppContext, o: &Opened) -> (String, String) {
        with(cx, o.window, |w, cx| {
            let text = toast::texts(w, cx).pop().unwrap_or_default();
            let (detail, _) = toast::extras(w, cx).pop().unwrap_or_default();
            (text, detail.unwrap_or_default())
        })
    }

    fn open(cx: &mut TestAppContext, o: &Opened, rel: &str) -> DocId {
        let path = o.proj().join(rel);
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
        cx.run_until_parked();
        cx.update(|cx| o.shell.read(cx).active_doc().expect("an open file"))
    }

    fn type_in(cx: &mut TestAppContext, o: &Opened, id: DocId, line: u32, text: &str) {
        let text = text.to_owned();
        act(cx, o, |s, w, cx| {
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            state.update(cx, |state, cx| {
                state.set_cursor_position(Position::new(line, 0), w, cx);
                state.insert(text, w, cx);
            })
        });
    }

    fn buffer(cx: &mut TestAppContext, o: &Opened, id: DocId) -> String {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.editors.read(cx).text(id, cx).unwrap()
        })
    }

    fn modified(cx: &mut TestAppContext, o: &Opened, id: DocId) -> bool {
        cx.update(|cx| o.shell.read(cx).editors.read(cx).is_modified(id))
    }

    pub(crate) fn disk(o: &Opened, rel: &str) -> String {
        std::fs::read_to_string(o.proj().join(rel)).unwrap()
    }

    /// 12 of "colour" in 5 files.
    fn five(proj: &Path) {
        write(proj, "a.txt", "colour colour\ncolour\n");
        write(proj, "b.txt", "one\r\ncolour\r\ncolour colour\r\n");
        write(proj, "c.txt", "colour");
        write(proj, "src/d.txt", "colour\ncolour\n");
        write(proj, "src/e.txt", "colour\ncolour\ncolour\n");
    }

    const FIVE: [&str; 5] = ["a.txt", "b.txt", "c.txt", "src/d.txt", "src/e.txt"];

    fn all_five(o: &Opened) -> Vec<String> {
        FIVE.iter().map(|rel| disk(o, rel)).collect()
    }

    #[test]
    fn messages_say_what_was_done_and_what_was_not() {
        let failed = |name: &str, reason: &str| FileError {
            path: name.into(),
            reason: reason.into(),
        };
        let said = |r: &Report| {
            let (text, detail) = r.message();
            (text, detail.unwrap_or_default())
        };
        let mut r = Report {
            matches: 12,
            files: 5,
            ..Report::default()
        };
        assert_eq!(
            said(&r),
            ("Replaced 12 matches in 5 files".into(), "".into())
        );
        r.deleted = true;
        assert_eq!(said(&r).0, "Deleted 12 matches in 5 files");
        r = Report {
            matches: 1,
            files: 1,
            unsaved: 1,
            skipped: 1,
            ..Report::default()
        };
        assert_eq!(
            said(&r),
            (
                "Replaced 1 match in 1 file".into(),
                "1 file left unsaved \u{b7} 1 match skipped: its line changed".into()
            )
        );
        r = Report {
            matches: 1200,
            files: 340,
            skipped: 3,
            stopped: true,
            failed: vec![
                failed("src/a.rs", "read-only"),
                failed("b.txt", "is not UTF-8 text"),
            ],
            ..Report::default()
        };
        assert_eq!(
            said(&r),
            (
                "Replaced 1,200 matches in 340 files, then stopped".into(),
                "3 matches skipped: their lines changed \u{b7} \
                 Not replaced: a.rs (read-only) and b.txt (is not UTF-8 text)"
                    .into()
            )
        );
        assert!(r.not_named().is_none());
        r.failed.push(failed("c", "gone"));
        assert!(r.not_named().is_none(), "three are named");
        r.failed.push(failed("d", "gone"));
        assert!(said(&r).1.ends_with("c (gone) and 1 more"));
        assert_eq!(r.not_named().unwrap().0, "4 files not replaced");
        assert_eq!(said(&Report::default()).0, "Nothing was replaced");
        r = Report {
            undo: true,
            files: 5,
            left: vec!["src/a.rs".into()],
            ..Report::default()
        };
        assert_eq!(
            said(&r),
            (
                "Put back 5 files".into(),
                "Left as they are, changed since: a.rs".into()
            )
        );
        r.left = (0..7).map(|i| format!("{i}").into()).collect();
        assert_eq!(r.not_named().unwrap().0, "7 files not put back");
        r.files = 0;
        assert_eq!(said(&r).0, "Nothing was put back");
    }

    /// A real second thread, stopped part way: no file is half done, and what
    /// is reported is what is on disk.
    #[test]
    fn a_stopped_run_leaves_each_file_old_or_new() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let old = "colour\n".repeat(2000);
        let new = "color\n".repeat(2000);
        let query = coris_project::search::Query {
            text: "colour".into(),
            ..Default::default()
        };
        let matcher = query.matcher().unwrap();
        let mut work = VecDeque::new();
        for i in 0..200 {
            let rel = PathBuf::from(format!("{i}.txt"));
            std::fs::write(root.join(&rel), &old).unwrap();
            let lines = matcher.lines(&old).iter().map(Into::into).collect();
            work.push_back(Work {
                real: root.join(&rel),
                change: Change::Replace(FileLines {
                    root: root.clone(),
                    rel,
                    lines,
                }),
            });
        }
        let queue = Queue {
            work: Mutex::new(work),
            ..Queue::default()
        };
        let with = Replacement {
            matcher,
            with: "color".into(),
            preserve_case: false,
        };
        let history = Mutex::new(LocalHistory::in_memory(Default::default()));
        let done = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            s.spawn(|| work_off(&queue, Some(&with), &history, &done));
            while done.lock().unwrap().len() < 5 {
                std::thread::yield_now();
            }
            // The interface gets in while it runs.
            let mut left = queue.take();
            assert!(!left.is_empty());
            left.pop_back();
            queue.cancel.store(true, Ordering::SeqCst);
        });
        let texts: Vec<String> = (0..200)
            .map(|i| std::fs::read_to_string(root.join(format!("{i}.txt"))).unwrap())
            .collect();
        let replaced = texts.iter().filter(|t| **t == new).count();
        assert!(texts.iter().all(|t| *t == new || *t == old));
        assert_eq!(replaced, done.lock().unwrap().len());
        assert!((5..200).contains(&replaced));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 200);
    }

    /// US1.1, US1.4, US1.6, US3.1.
    #[gpui_kit::test]
    fn replace_all_asks_then_writes_every_file_and_undo_puts_them_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let before = all_five(&o);
        search(cx, &o, "colour", "color");
        click(cx, o.window, "search-replace-all");
        assert!(present(cx, o.window, "dialog-confirm"));
        assert_eq!(all_five(&o), before);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(all_five(&o), before, "Cancel changes nothing");
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_err()));

        replace_all(cx, &o);
        let after: Vec<_> = before
            .iter()
            .map(|t| t.replace("colour", "color"))
            .collect();
        assert_eq!(all_five(&o), after);
        assert_eq!(
            message(cx, &o),
            ("Replaced 12 matches in 5 files".into(), String::new())
        );
        assert_eq!(label(cx, o.window, "search-summary"), "No results");

        click(cx, o.window, "files-change-action");
        settle(cx, o.window);
        assert_eq!(all_five(&o), before);
        assert_eq!(message(cx, &o).0, "Put back 5 files");
        // It searched again.
        assert!(label(cx, o.window, "search-summary").starts_with("12 results in 5 files"));
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_err()));
    }

    #[gpui_kit::test]
    fn the_question_names_what_it_will_do(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        search(cx, &o, "colour", "");
        let request = cx.update(|cx| {
            let panel = o.shell.read(cx).search.read(cx);
            ReplaceRequest {
                generation: panel.generation(),
                with: Replacement {
                    matcher: coris_project::search::Query {
                        text: "colour".into(),
                        ..Default::default()
                    }
                    .matcher()
                    .unwrap(),
                    with: String::new(),
                    preserve_case: false,
                },
                files: panel.list.listed(None),
                one: false,
                ask: true,
                first: false,
            }
        });
        let asks = |with: &str, first| {
            let mut request = request.clone();
            request.with.with = with.into();
            request.first = first;
            question(&request)
        };
        assert_eq!(asks("", false), "Delete 12 matches in 5 files?");
        assert_eq!(
            asks("color", false),
            "Replace 12 matches in 5 files with 'color'?"
        );
        assert_eq!(
            asks("color", true),
            "Replace the first 12 matches in 5 files with 'color'?"
        );
        let long = asks(&"\u{e9}".repeat(41), false);
        assert!(long.ends_with(&format!("'{}\u{2026}'?", "\u{e9}".repeat(40))));
        // An empty field deletes.
        replace_all(cx, &o);
        assert_eq!(message(cx, &o).0, "Deleted 12 matches in 5 files");
        assert_eq!(disk(&o, "c.txt"), "");
    }

    /// US1.5: open files, with and without unsaved edits.
    #[gpui_kit::test]
    fn open_files_change_in_their_tabs(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let clean = open(cx, &o, "b.txt");
        // The cursor in the middle of the last line.
        act(cx, &o, |s, w, cx| {
            let state = s.editors.read(cx).doc(clean).unwrap().state.clone();
            state.update(cx, |st, cx| {
                st.set_cursor_position(Position::new(2, 7), w, cx)
            });
        });
        let dirty = open(cx, &o, "a.txt");
        type_in(cx, &o, dirty, 0, "mine ");
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);

        assert_eq!(disk(&o, "b.txt"), "one\r\ncolor\r\ncolor color\r\n");
        assert_eq!(buffer(cx, &o, clean), "one\ncolor\ncolor color\n");
        assert!(!modified(cx, &o, clean));
        let cursor = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.doc(clean).unwrap().state.read(cx).cursor_position()
        });
        assert_eq!((cursor.line, cursor.character), (2, 6));

        // The other: changed in the tab only.
        assert_eq!(disk(&o, "a.txt"), "colour colour\ncolour\n");
        assert!(modified(cx, &o, dirty));
        assert!(buffer(cx, &o, dirty).starts_with("mine "));
        assert_eq!(
            message(cx, &o),
            (
                "Replaced 10 matches in 5 files".into(),
                "1 file left unsaved \u{b7} 2 matches skipped: their lines changed".into()
            ),
        );
        // The watcher reports our own write: no notice.
        let root = o.proj();
        crate::tests::deliver(
            cx,
            o.window,
            &o.shell,
            coris_project::FsEvent::DirChanged(root),
        );
        let noticed = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.docs().iter().any(|d| d.notice.is_some())
        });
        assert!(!noticed);

        // One step of Undo takes the whole change back in the editor.
        act(cx, &o, |s, w, cx| {
            let state = s.editors.read(cx).doc(clean).unwrap().state.clone();
            state.update(cx, |st, cx| st.focus(w, cx));
        });
        act(cx, &o, |s, w, cx| s.select_doc(clean, w, cx));
        with(cx, o.window, |w, cx| {
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-z"
                } else {
                    "ctrl-z"
                },
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(buffer(cx, &o, clean), "one\ncolour\ncolour colour\n");
        assert!(modified(cx, &o, clean));

        // The replacement's Undo leaves that one, and restores the unsaved tab.
        undo(cx, &o);
        assert_eq!(
            message(cx, &o),
            (
                "Put back 4 files".into(),
                "Left as they are, changed since: b.txt".into()
            )
        );
        assert_eq!(buffer(cx, &o, dirty), "mine colour colour\ncolour\n");
        assert!(modified(cx, &o, dirty));
        assert_eq!(disk(&o, "b.txt"), "one\r\ncolor\r\ncolor color\r\n");
    }

    #[gpui_kit::test]
    fn undo_writes_a_clean_tab_back_in_one_step(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let id = open(cx, &o, "b.txt");
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        undo(cx, &o);
        assert_eq!(buffer(cx, &o, id), "one\ncolour\ncolour colour\n");
        assert_eq!(disk(&o, "b.txt"), "one\r\ncolour\r\ncolour colour\r\n");
        assert!(!modified(cx, &o, id));
    }

    #[gpui_kit::test]
    fn auto_save_saves_the_tab_that_was_left_unsaved(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let id = open(cx, &o, "a.txt");
        type_in(cx, &o, id, 1, "mine\n");
        act(cx, &o, |s, _, cx| {
            s.editors
                .update(cx, |e, _| e.set_auto_save(AutoSave::AfterDelay))
        });
        // The lines moved since the search of the disk.
        search(cx, &o, "colour", "color");
        start(cx, &o);
        cx.run_until_parked();
        assert_eq!(buffer(cx, &o, id), "color color\nmine\ncolour\n");
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(disk(&o, "a.txt"), "color color\nmine\ncolour\n");
        assert!(!modified(cx, &o, id));
    }

    /// Both tabs of one file follow.
    #[gpui_kit::test]
    fn two_tabs_of_a_file_change_together(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let id = open(cx, &o, "b.txt");
        let twin = act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| e.open_twin(id, w, cx))
        })
        .expect("a second tab");
        cx.run_until_parked();
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        for tab in [id, twin] {
            assert_eq!(buffer(cx, &o, tab), "one\ncolor\ncolor color\n");
            assert!(!modified(cx, &o, tab));
        }
        assert_eq!(message(cx, &o).0, "Replaced 12 matches in 5 files");
    }

    /// US1.7 and the edge cases: what cannot be replaced is left and named.
    #[gpui_kit::test]
    fn files_that_changed_or_cannot_be_written_are_left_and_named(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            five(proj);
            for name in ["gone", "bytes", "read", "folder"] {
                write(proj, &format!("{name}.txt"), "colour\n");
            }
        });
        search(cx, &o, "colour", "color");
        let proj = o.proj();
        write(&proj, "a.txt", "colour colour\nanother line\n");
        std::fs::remove_file(proj.join("gone.txt")).unwrap();
        std::fs::write(proj.join("bytes.txt"), b"colour \xff\n").unwrap();
        let read = proj.join("read.txt");
        let mut mode = std::fs::metadata(&read).unwrap().permissions();
        mode.set_readonly(true);
        std::fs::set_permissions(&read, mode).unwrap();
        std::fs::remove_file(proj.join("folder.txt")).unwrap();
        std::fs::create_dir(proj.join("folder.txt")).unwrap();

        replace_all(cx, &o);
        let (text, detail) = message(cx, &o);
        assert_eq!(text, "Replaced 11 matches in 5 files");
        assert!(detail.starts_with("1 match skipped: its line changed \u{b7} Not replaced: "));
        assert!(detail.ends_with(" and 1 more"), "{detail}");
        assert_eq!(disk(&o, "a.txt"), "color color\nanother line\n");
        assert_eq!(
            std::fs::read(proj.join("bytes.txt")).unwrap(),
            b"colour \xff\n"
        );
        assert_eq!(disk(&o, "read.txt"), "colour\n");
        // Their rows stay.
        for name in ["a", "gone", "bytes", "read", "folder"] {
            let row = format!("search-file-proj-{name}.txt");
            assert!(present(cx, o.window, &row), "{name}");
        }
        assert!(!present(cx, o.window, "search-file-proj-b.txt"));

        // The link names all of them, also after another search.
        assert_eq!(
            label(cx, o.window, "search-failures"),
            "4 files not replaced"
        );
        search(cx, &o, "another", "x");
        click(cx, o.window, "search-failures");
        assert!(present(cx, o.window, "dialog-files"));
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "dialog-files"));
        replace_all(cx, &o);
        assert!(!present(cx, o.window, "search-failures"), "a new one");
    }

    /// FR-008: a file opened part way is done in its tab, before the user can
    /// type in it.
    #[gpui_kit::test]
    fn a_file_opened_while_it_runs_is_never_written_over(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        search(cx, &o, "colour", "color");
        start(cx, &o);
        let path = o.proj().join("src/e.txt");
        act(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        let id = cx.update(|cx| o.shell.read(cx).active_doc().unwrap());
        assert_eq!(buffer(cx, &o, id), "color\ncolor\ncolor\n");
        assert_eq!(disk(&o, "c.txt"), "colour", "the others still wait");
        type_in(cx, &o, id, 0, "mine\n");
        settle(cx, o.window);
        assert_eq!(buffer(cx, &o, id), "mine\ncolor\ncolor\ncolor\n");
        assert!(modified(cx, &o, id));
        assert_eq!(disk(&o, "src/e.txt"), "color\ncolor\ncolor\n");
        assert_eq!(disk(&o, "c.txt"), "color");
        assert_eq!(message(cx, &o).0, "Replaced 12 matches in 5 files");
        undo(cx, &o);
        assert_eq!(message(cx, &o).1, "Left as they are, changed since: e.txt");

        // The same while Undo runs.
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        act(cx, &o, |s, w, cx| s.undo_files_change(w, cx));
        let id = open_only(cx, &o, "c.txt");
        assert_eq!(buffer(cx, &o, id), "colour");
        assert_eq!(disk(&o, "a.txt"), "color color\ncolor\n");
        settle(cx, o.window);
        assert_eq!(disk(&o, "a.txt"), "colour colour\ncolour\n");
    }

    /// Opens a file and lets nothing else run.
    fn open_only(cx: &mut TestAppContext, o: &Opened, rel: &str) -> DocId {
        let path = o.proj().join(rel);
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
        cx.update(|cx| o.shell.read(cx).active_doc().unwrap())
    }

    /// FR-010, US3.4: progress, Cancel, Undo of what was done, and an Undo
    /// that is cancelled itself.
    #[gpui_kit::test]
    fn cancel_stops_between_files_and_undo_takes_back_what_was_done(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let before = all_five(&o);
        open(cx, &o, "a.txt");
        open(cx, &o, "b.txt");
        search(cx, &o, "colour", "color");
        start(cx, &o);
        assert!(!present(cx, o.window, "search-progress"), "not at once");
        let late = |cx: &mut TestAppContext| {
            act(cx, &o, |s, w, cx| {
                let running = s.replacing.running.as_mut().unwrap();
                running.started -= SHOW_AFTER;
                assert!(s.change_next_open(w, cx));
            })
        };
        late(cx);
        assert_eq!(
            label(cx, o.window, "search-progress"),
            "Replacing\u{2026} 1 of 5 files"
        );
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_err()));
        click(cx, o.window, "search-progress-cancel");
        settle(cx, o.window);
        assert!(!present(cx, o.window, "search-progress"));
        assert_eq!(
            message(cx, &o).0,
            "Replaced 3 matches in 1 file, then stopped"
        );
        assert_eq!(disk(&o, "a.txt"), "color color\ncolor\n");
        assert_eq!(all_five(&o)[1..], before[1..]);
        assert!(present(cx, o.window, "search-file-proj-b.txt"));
        undo(cx, &o);
        assert_eq!(all_five(&o), before);

        replace_all(cx, &o);
        act(cx, &o, |s, w, cx| s.undo_files_change(w, cx));
        late(cx);
        assert_eq!(
            label(cx, o.window, "search-progress"),
            "Undoing\u{2026} 1 of 5 files"
        );
        click(cx, o.window, "search-progress-cancel");
        settle(cx, o.window);
        assert_eq!(message(cx, &o).0, "Put back 1 file, then stopped");
        assert_ne!(all_five(&o), before);
        undo(cx, &o);
        assert_eq!(all_five(&o), before);
        assert_eq!(message(cx, &o).0, "Put back 4 files");
    }

    #[gpui_kit::test]
    fn a_closed_window_stops_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let before = all_five(&o);
        search(cx, &o, "colour", "color");
        start(cx, &o);
        let queue = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.replacing.running.as_ref().unwrap().queue.clone()
        });
        let Opened { window, shell, dir } = o;
        drop(shell);
        cx.update_window(window.into(), |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        assert!(queue.cancel.load(Ordering::SeqCst));
        let now: Vec<_> = (FIVE.iter())
            .map(|rel| std::fs::read_to_string(dir.path().join("proj").join(rel)).unwrap())
            .collect();
        assert_eq!(now, before);
    }

    /// The list of another search is not touched.
    #[gpui_kit::test]
    fn a_new_search_may_run_meanwhile(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            five(proj);
            write(proj, "z.txt", "one\ntwo\n");
        });
        search(cx, &o, "colour", "color");
        start(cx, &o);
        let panel = cx.update(|cx| o.shell.read(cx).search.clone());
        with(cx, o.window, |w, cx| {
            panel.update(cx, |p, cx| p.set_query("one", w, cx))
        });
        settle(cx, o.window);
        assert_eq!(message(cx, &o).0, "Replaced 12 matches in 5 files");
        assert!(label(cx, o.window, "search-summary").starts_with("2 results in 2 files"));
    }

    /// US3.2, US3.3 and the record.
    #[gpui_kit::test]
    fn undo_is_of_the_last_replacement_that_changed_something(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        search(cx, &o, "color", "tint");
        replace_all(cx, &o);
        let shown = with(cx, o.window, |w, cx| toast::texts(w, cx).len());
        assert_eq!(shown, 1, "the first message made room");
        // One that changes nothing keeps the record.
        search(cx, &o, "tint", "tint");
        replace_all(cx, &o);
        assert_eq!(message(cx, &o).0, "Nothing was replaced");
        write(&o.proj(), "c.txt", "tint, edited");
        std::fs::remove_file(o.proj().join("a.txt")).unwrap();
        undo(cx, &o);
        assert_eq!(disk(&o, "src/d.txt"), "color\ncolor\n");
        assert_eq!(disk(&o, "c.txt"), "tint, edited");
        assert!(!o.proj().join("a.txt").exists());
        assert_eq!(
            message(cx, &o),
            (
                "Put back 3 files".into(),
                "Left as they are, changed since: a.txt and c.txt".into()
            )
        );
    }

    #[gpui_kit::test]
    fn a_tab_closed_since_is_left_and_another_workspace_forgets(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let id = open(cx, &o, "src/e.txt");
        type_in(cx, &o, id, 3, "mine");
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        act(cx, &o, |s, _, cx| s.close_doc(id, cx));
        undo(cx, &o);
        assert_eq!(
            message(cx, &o),
            (
                "Put back 4 files".into(),
                "Left as they are, changed since: e.txt".into()
            )
        );
        replace_all(cx, &o);
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_ok()));
        let other = o.dir.path().join("other");
        write(&other, "x.txt", "x");
        act(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(other), w, cx)
        });
        cx.run_until_parked();
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_err()));
    }

    /// US3.4, FR-015: every file written has a save, closed or open.
    #[gpui_kit::test]
    fn each_file_written_is_in_its_timeline(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        open(cx, &o, "b.txt");
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        undo(cx, &o);
        let history = cx.update(|cx| o.shell.read(cx).timeline.history.clone());
        let history = history.lock().unwrap();
        for (rel, old, new) in [
            (
                "b.txt",
                "one\ncolour\ncolour colour\n",
                "one\ncolor\ncolor color\n",
            ),
            ("c.txt", "colour", "color"),
        ] {
            let saves = history.versions(&o.proj().join(rel)).unwrap();
            let texts: Vec<_> = (saves.iter())
                .map(|v| history.content(v.id).unwrap().unwrap())
                .collect();
            assert_eq!(texts, [old, new], "{rel}");
        }
    }

    /// A file edited in another window: that window asks, as for any change
    /// from outside.
    #[gpui_kit::test]
    fn another_window_with_unsaved_edits_is_told(cx: &mut TestAppContext) {
        let o = open_proj(cx, five);
        let user = o.dir.path().join("user2");
        let (window, shell) =
            crate::tests::open_second(cx, &o.shell, Workspace::single(o.proj()), &user);
        let path = o.proj().join("a.txt");
        with(cx, window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
        let id = cx.update(|cx| shell.read(cx).active_doc().unwrap());
        with(cx, window, |w, cx| {
            let state = shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone();
            state.update(cx, |state, cx| state.insert("mine", w, cx))
        });
        cx.run_until_parked();
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        assert_eq!(disk(&o, "a.txt"), "color color\ncolor\n");
        let root = o.proj();
        crate::tests::deliver(cx, window, &shell, coris_project::FsEvent::DirChanged(root));
        assert!(present(cx, window, "file-notice"));
        let kept = cx.update(|cx| shell.read(cx).editors.read(cx).text(id, cx).unwrap());
        assert_eq!(kept, "minecolour colour\ncolour\n");
    }

    /// FR-012: no hook runs and nothing is staged.
    #[gpui_kit::test]
    fn replacing_in_a_repository_runs_nothing_and_stages_nothing(cx: &mut TestAppContext) {
        let git = |proj: &Path, args: &[&str]| {
            let out = std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.com",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(proj)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        let o = open_proj(cx, |proj| {
            five(proj);
            git(proj, &["init", "-q"]);
            git(proj, &["add", "."]);
            git(proj, &["commit", "-qm", "one"]);
            let hook = format!("#!/bin/sh\ntouch {}\n", proj.join("ran").display());
            for name in ["pre-commit", "post-index-change", "post-checkout"] {
                write(proj, &format!(".git/hooks/{name}"), &hook);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let path = proj.join(".git/hooks").join(name);
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
                }
            }
        });
        search(cx, &o, "colour", "color");
        replace_all(cx, &o);
        assert_eq!(message(cx, &o).0, "Replaced 12 matches in 5 files");
        assert!(!o.proj().join("ran").exists());
        assert_eq!(git(&o.proj(), &["diff", "--cached", "--name-only"]), "");
    }

    /// A list cut at its limit: what it holds is replaced, then the search
    /// runs again for the rest. Undo by its command.
    #[gpui_kit::test]
    fn after_a_cut_list_the_rest_is_searched(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "a.txt", &"colour\n".repeat(10_003));
        });
        search(cx, &o, "colour", "color");
        assert!(label(cx, o.window, "search-summary").starts_with("10,000+ results"));
        replace_all(cx, &o);
        assert_eq!(message(cx, &o).0, "Replaced 10,000 matches in 1 file");
        assert!(label(cx, o.window, "search-summary").starts_with("3 results in 1 file"));
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::searching::UndoFilesChange), cx)
        });
        settle(cx, o.window);
        assert_eq!(disk(&o, "a.txt"), "colour\n".repeat(10_003));
    }

    /// SC-004: 10,000 matches in 1,000 files. Run with `--release`, `--ignored`
    /// and `--nocapture`: prints the longest turn of the interface and the
    /// whole time of the background, local history on disk included.
    #[gpui_kit::test]
    #[ignore]
    fn the_interface_stays_free_during_a_large_replacement(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            let text = format!("colour {}\n", "x".repeat(790)).repeat(10);
            for i in 0..1000 {
                write(proj, &format!("d{}/{i}.txt", i % 20), &text);
            }
        });
        for i in 0..5 {
            open(cx, &o, &format!("d{i}/{i}.txt"));
        }
        search(cx, &o, "colour", "color");
        click(cx, o.window, "search-replace-all");
        let mut longest = Duration::ZERO;
        let mut turn = |name: &str, spent: Duration| {
            println!("{name}: {spent:?}");
            longest = longest.max(spent);
        };
        let t = Instant::now();
        click_only(cx, &o, "dialog-confirm");
        turn("start", t.elapsed());
        for _ in 0..5 {
            let t = Instant::now();
            assert!(act(cx, &o, |s, w, cx| s.change_next_open(w, cx)));
            turn("an open file, and a frame", t.elapsed());
        }
        let (queue, with) = cx.update(|cx| {
            let running = o.shell.read(cx).replacing.running.as_ref().unwrap();
            (running.queue.clone(), running.with.clone())
        });
        let limits = coris_workspace::local_history::Limits::default();
        let dir = o.dir.path().join("history");
        let history = Mutex::new(LocalHistory::open(&dir, limits).unwrap());
        let done = Mutex::new(Vec::new());
        let t = Instant::now();
        std::thread::scope(|s| {
            let worker = s.spawn(|| {
                work_off(&queue, with.as_ref(), &history, &done);
                t.elapsed()
            });
            while !worker.is_finished() {
                std::thread::sleep(FLUSH);
                let batch = std::mem::take(&mut *done.lock().unwrap());
                let name = format!("a batch of {}, and a frame", batch.len());
                let t = Instant::now();
                act(cx, &o, |s, _, cx| s.files_done(batch, cx));
                turn(&name, t.elapsed());
            }
            println!("background: {:?}", worker.join().unwrap());
        });
        let text = format!("color {}\n", "x".repeat(790)).repeat(10);
        let saves: Vec<_> = (0..1000)
            .map(|i| (PathBuf::from(format!("/again/{i}.txt")), text.clone()))
            .collect();
        let t = Instant::now();
        for batch in saves.chunks(HISTORY_BATCH) {
            history.lock().unwrap().record_all(batch, now_ms()).unwrap();
        }
        println!("of it local history: {:?}", t.elapsed());
        let t = Instant::now();
        act(cx, &o, |s, w, cx| s.replacing_ended(w, cx));
        turn("the end", t.elapsed());
        println!("longest: {longest:?}");
        assert_eq!(message(cx, &o).0, "Replaced 10,000 matches in 1,000 files");
        assert!(longest < Duration::from_millis(16));
    }
}
