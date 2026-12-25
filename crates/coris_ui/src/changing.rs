//! Changes a language server asks for, made in all their files or in none
//! (`specs/075-lsp-code-edits` R2), and the one request the user waits for
//! (R16).
//!
//! Files in no tab are checked and written in the background; then all the
//! tabs are checked, written and changed in one turn, so nothing is typed in
//! between. When one fails, what was written is put back. Undo is that of
//! [`crate::replacing`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use coris_lsp::ServerKey;
use coris_lsp::change::{Change, ChangeError, Raw, Refused, Seen};
use coris_project::change::{self, CHANGED, Failed, FileChange, OUTSIDE, Written};
use coris_project::doc::{DiskVersion, SavedMark, normalize};
use coris_project::replace::{FileError, UndoText};
use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};
use gpui_kit::{App, AppContext as _, AsyncWindowContext, Context, Task, WeakEntity, Window};

use crate::Shell;
use crate::editor::TabEdits;
use crate::replacing::{UndoFile, count, file_name, files, some};
use crate::settings_view::short_path;
use crate::timelining::now_ms;
use crate::toast::{self, Toast};

/// Said when a file is not as the change was made for.
const CHANGED_MEANWHILE: &str = "The file changed; try again";
/// Shorter waits show nothing.
const SHOW_AFTER: Duration = Duration::from_secs(1);
/// Said while a save waits for its format.
pub(crate) const SAVING: &str = "Formatting\u{2026}";
/// How long after a command its changes are still taken: more than the pause
/// of the event pump.
const LATE_EDITS: Duration = Duration::from_millis(100);

/// What the user asked for and waits on. Dropped, it is cancelled.
pub(crate) struct Waiting {
    label: &'static str,
    since: Instant,
    number: u64,
    _task: Task<()>,
}

/// What a change is for: the words of its messages.
#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Fix,
    /// To this name.
    Rename(String),
}

/// What a change did, for its message.
#[derive(Debug, Default)]
struct Made {
    places: usize,
    files: usize,
    unsaved: Vec<PathBuf>,
}

/// The first line and the details of a message.
type Said = (String, Option<String>);

impl Kind {
    fn nothing(&self) -> String {
        match self {
            Self::Fix => "Nothing was changed".into(),
            Self::Rename(_) => "Nothing was renamed".into(),
        }
    }

    fn done(&self, made: &Made) -> Said {
        let mut parts = Vec::new();
        let text = match self {
            Self::Fix => format!("Changed {}", files(made.files)),
            Self::Rename(name) => {
                let places = count(made.places, "place", "places");
                parts.push(format!("{places} in {}", files(made.files)));
                format!("Renamed to `{name}`")
            }
        };
        if !made.unsaved.is_empty() {
            let names = made.unsaved.iter().map(|p| file_name(p)).collect();
            parts.push(format!("{} left unsaved", some(names)));
        }
        (text, (!parts.is_empty()).then(|| parts.join(" \u{b7} ")))
    }

    /// Why nothing was changed.
    pub(crate) fn refused(&self, why: &ChangeError) -> Said {
        let detail = match why {
            ChangeError::Refused(Refused::Stale(_)) => {
                return (CHANGED_MEANWHILE.into(), Some(self.nothing()));
            }
            ChangeError::Refused(Refused::FilesMoved) => {
                "Coris cannot rename files as part of a change yet".into()
            }
            ChangeError::Refused(Refused::Unreadable(path)) => {
                format!("{} cannot be read", file_name(path))
            }
            ChangeError::Refused(Refused::Marked(path)) => {
                let name = file_name(path);
                format!("{name} starts with a byte order mark: open it and try again")
            }
            ChangeError::Refused(Refused::Invalid) => {
                "The language server's answer makes no sense".into()
            }
            ChangeError::Refused(Refused::Foreign) => {
                "This fix needs something only another editor has".into()
            }
            ChangeError::Server(reason) => reason.clone(),
        };
        (self.nothing(), Some(detail))
    }

    /// Why no file, or none but those of `left`, was changed.
    pub(crate) fn failed(&self, failed: &Failed) -> Said {
        let FileError { path, reason } = &failed.error;
        if !failed.left.is_empty() {
            let names = failed.left.iter().map(|e| file_name(&e.path)).collect();
            let each = failed.left.iter().map(|e| {
                let name = file_name(&e.path);
                format!("{name} could not be put back: {}", e.reason)
            });
            return (
                format!("{}, except in {}", self.nothing(), some(names)),
                Some(each.collect::<Vec<_>>().join(" \u{b7} ")),
            );
        }
        let name = file_name(path);
        let detail = match reason.as_str() {
            CHANGED => return self.refused(&ChangeError::Refused(Refused::Stale(path.clone()))),
            OUTSIDE | "inside .git" | "reached through a link" => {
                let what = match self {
                    Self::Fix => "fix",
                    Self::Rename(_) => "rename",
                };
                format!("The {what} would edit {}, {reason}", short_path(path))
            }
            "read-only" | "not a file" | "larger than 5 MiB" | "a binary file"
            | "not UTF-8 text" | "no longer there" | "no longer open" => {
                format!("{name} is {reason}")
            }
            _ => format!("{name}: {reason}"),
        };
        (self.nothing(), Some(detail))
    }
}

type NewTexts = Vec<(PathBuf, String)>;

/// Files in no tab: checked, then written; also their new texts, as editors
/// hold them, for local history.
fn write_closed(
    roots: &[PathBuf],
    open: &[PathBuf],
    closed: &[FileChange],
) -> Result<(Vec<Written>, NewTexts), Failed> {
    for path in open {
        change::check_place(roots, path)?;
    }
    let prepared = closed.iter().map(|file| change::prepare(roots, file));
    let written = change::write_all(prepared.collect::<Result<_, _>>()?, false)?;
    let texts = (written.iter())
        .map(|w| (w.path(), normalize(&w.applied.text).0))
        .collect();
    Ok((written, texts))
}

/// Runs the command of a picked entry and makes the changes its server asks
/// for meanwhile (R4). The error is the server's.
pub(crate) async fn run_command(
    shell: &WeakEntity<Shell>,
    server: &ServerKey,
    command: &Raw,
    asked_in: &Path,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let (sender, mut edits) = mpsc::unbounded();
    let request = shell.update(cx, |this, cx| {
        this.lsp.update(cx, |lsp, _| {
            lsp.edits = Some(sender);
            lsp.registry.run_command(server, command)
        })
    });
    let Ok(Some(request)) = request else {
        return Ok(());
    };
    let mut request = Box::pin(request.fuse());
    let mut answer = None;
    loop {
        // The last of them may still be on its way when the command ends.
        let late = cx.background_executor().timer(LATE_EDITS);
        let mut late = if answer.is_some() {
            late.left_future()
        } else {
            futures::future::pending().right_future()
        }
        .fuse();
        let (change, reply) = futures::select_biased! {
            edit = edits.next() => match edit {
                Some(edit) => edit,
                None => break,
            },
            ended = request => {
                answer = Some(ended);
                continue;
            }
            _ = late => break,
        };
        let made = shell.update_in(cx, |this, window, cx| match change {
            Ok(change) => Some(this.make_change(change, Kind::Fix, asked_in, window, cx)),
            Err(refused) => {
                let why = ChangeError::Refused(refused);
                this.say(Kind::Fix.refused(&why), window, cx);
                None
            }
        });
        if let Ok(Some(made)) = made
            && made.await == Ok(true)
        {
            reply.applied();
        }
    }
    answer.unwrap_or(Ok(()))
}

fn is_long(since: Instant, cx: &App) -> bool {
    cx.background_executor().now().duration_since(since) >= SHOW_AFTER
}

impl Shell {
    /// Starts what the user asked for in place of what they waited for
    /// before, which is cancelled.
    pub(crate) fn wait_for(
        &mut self,
        label: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl AsyncFnOnce(WeakEntity<Self>, &mut AsyncWindowContext) + 'static,
    ) {
        self.rename_given_up();
        self.waits += 1;
        let number = self.waits;
        let task = cx.spawn_in(window, async move |this, cx| {
            work(this.clone(), cx).await;
            this.update(cx, |this, cx| {
                this.waiting.take_if(|w| w.number == number);
                cx.notify();
            })
            .ok();
        });
        self.waiting = Some(Waiting {
            label,
            since: cx.background_executor().now(),
            number,
            _task: task,
        });
        self.show_waiting_later(cx);
    }

    /// Draws the status bar again once a wait that began now is worth
    /// showing.
    pub(crate) fn show_waiting_later(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOW_AFTER).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// What the status bar says the user waits for.
    pub(crate) fn waiting_label(&self, cx: &Context<Self>) -> Option<&'static str> {
        let saving = || self.saves.iter().any(|s| is_long(s.since, cx));
        (self.long_wait(cx).map(|w| w.label)).or_else(|| saving().then_some(SAVING))
    }

    fn long_wait(&self, cx: &App) -> Option<&Waiting> {
        self.waiting.as_ref().filter(|w| is_long(w.since, cx))
    }

    /// Cancel in the status bar.
    pub(crate) fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        // The files of a save that waits are written as they are.
        if self.long_wait(cx).is_some() {
            self.waiting = None;
            self.rename_cancelled();
        } else {
            self.write_waiting(None, cx);
        }
        cx.notify();
    }

    pub(crate) fn say(&self, (text, detail): Said, window: &mut Window, cx: &mut Context<Self>) {
        let mut message = if text == CHANGED_MEANWHILE {
            Toast::warning(text)
        } else {
            Toast::error(text)
        };
        if let Some(detail) = detail {
            message = message.detail(detail).wrap();
        }
        toast::show(message, window, cx);
    }

    /// Makes `change` and tells what became of it; the answer is whether it
    /// was made. A fix that only touches the tab it was asked in is an edit
    /// of that tab, and says nothing (FR-004). Once begun it goes on to its
    /// end, whoever still waits for it.
    pub(crate) fn make_change(
        &mut self,
        change: Change,
        kind: Kind,
        asked_in: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<bool> {
        let (done, made) = oneshot::channel();
        if change.files.is_empty() {
            if let Kind::Rename(_) = kind {
                self.say((kind.nothing(), None), window, cx);
            }
            done.send(true).ok();
            return made;
        }
        if let Err(reason) = self.replacing.free() {
            self.say((kind.nothing(), Some(reason.into())), window, cx);
            return made;
        }
        let (tabs, closed) = match self.sort_files(change, cx) {
            Ok(sorted) => sorted,
            Err(error) => {
                self.say(kind.failed(&error.into()), window, cx);
                return made;
            }
        };
        if let (Kind::Fix, [tab], []) = (&kind, &tabs[..], &closed[..])
            && tab.path == asked_in
        {
            let result = self
                .editors
                .update(cx, |editors, cx| editors.change_tab(tab, window, cx));
            match result {
                Ok(()) => _ = done.send(true),
                Err(error) => self.say(kind.failed(&error.into()), window, cx),
            }
            return made;
        }
        let projects = self.workspace.projects.iter();
        let roots: Vec<PathBuf> = projects.map(|p| p.root.clone()).collect();
        let places = (tabs.iter().map(|t| t.edits.len()))
            .chain(closed.iter().map(|f| f.edits.len()))
            .sum();
        let open: Vec<PathBuf> = tabs.iter().map(|t| t.path.clone()).collect();
        let history = self.timeline.history.clone();
        self.replacing.changing = true;
        cx.spawn_in(window, async move |this, cx| {
            let within = roots.clone();
            let result = cx
                .background_spawn(async move { write_closed(&within, &open, &closed) })
                .await;
            let (written, texts) = match result {
                Ok(done) => done,
                Err(failed) => {
                    this.update_in(cx, |this, window, cx| {
                        this.replacing.changing = false;
                        this.say(kind.failed(&failed), window, cx);
                    })
                    .ok();
                    return;
                }
            };
            let in_tabs = this.update_in(cx, |this, window, cx| {
                this.editors
                    .update(cx, |e, cx| e.change_files(&roots, &tabs, window, cx))
            });
            // The window closed meanwhile: nothing is left half done.
            let in_tabs = in_tabs.unwrap_or_else(|_| {
                Err(Failed::from(FileError {
                    path: PathBuf::new(),
                    reason: CHANGED.into(),
                }))
            });
            let in_tabs = match in_tabs {
                Ok(in_tabs) => in_tabs,
                Err(mut failed) => {
                    let left = cx
                        .background_spawn(async move { change::put_back(written) })
                        .await;
                    failed.left.extend(left);
                    this.update_in(cx, |this, window, cx| {
                        this.replacing.changing = false;
                        this.look_at_disk(window, cx);
                        this.say(kind.failed(&failed), window, cx);
                    })
                    .ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.replacing.changing = false;
                let paths: Vec<PathBuf> = written.iter().map(Written::path).collect();
                this.lsp
                    .update(cx, |lsp, _| lsp.registry.files_changed(&paths));
                let made = Made {
                    places,
                    files: written.len() + in_tabs.len(),
                    unsaved: (in_tabs.iter().filter(|t| t.unsaved))
                        .map(|t| t.rel.clone())
                        .collect(),
                };
                let undo = written.into_iter().map(|w| UndoFile {
                    text: UndoText::new(&w.applied),
                    root: w.root,
                    rel: w.rel,
                    tab: false,
                });
                let undo = undo.chain(in_tabs.into_iter().map(|t| UndoFile {
                    root: t.root,
                    rel: t.rel,
                    text: t.undo,
                    tab: t.unsaved,
                }));
                this.replacing.keep(undo.collect());
                this.look_at_disk(window, cx);
                let (text, detail) = kind.done(&made);
                let mut message = Toast::done(text);
                if let Some(detail) = detail {
                    message = message.detail(detail).wrap();
                }
                this.show_files_change(message, true, window, cx);
            })
            .ok();
            done.send(true).ok();
            if !texts.is_empty() {
                cx.background_spawn(async move {
                    if let Ok(mut history) = history.lock() {
                        let _ = history.record_all(&texts, now_ms());
                    }
                })
                .await;
                this.update(cx, |this, cx| this.timeline_reread_soon(cx))
                    .ok();
            }
        })
        .detach();
        made
    }

    /// The files of `change` that are open in tabs, and the others; an error
    /// when one is not as the edits were made for.
    fn sort_files(
        &self,
        change: Change,
        cx: &Context<Self>,
    ) -> Result<(Vec<TabEdits>, Vec<FileChange>), FileError> {
        let registry = &self.lsp.read(cx).registry;
        let editors = self.editors.read(cx);
        let (mut tabs, mut closed) = (Vec::new(), Vec::new());
        for file in change.files {
            let refuse = |reason: &str| FileError {
                path: file.path.clone(),
                reason: reason.into(),
            };
            let edits = file.edits.into_iter().map(|e| (e.range, e.text)).collect();
            match file.seen {
                Seen::Open { version } => {
                    let doc = editors.docs().iter().find(|d| d.path == file.path);
                    let current = registry.version(&file.path) == Some(version);
                    let doc = doc.filter(|_| current).ok_or_else(|| refuse(CHANGED))?;
                    if doc.read_only {
                        return Err(refuse("read-only"));
                    }
                    tabs.push(TabEdits {
                        id: doc.id,
                        text: SavedMark::new(&doc.state.read(cx).value()),
                        path: file.path,
                        edits,
                    });
                }
                Seen::Disk { modified, len } => {
                    // Opened since, or by another name: written as a closed
                    // file and read again, unless there is something to lose.
                    let ids = editors.docs_of(&file.path);
                    if ids.iter().any(|id| editors.is_modified(*id)) {
                        return Err(refuse(CHANGED));
                    }
                    closed.push(FileChange {
                        path: file.path,
                        edits,
                        disk: DiskVersion { modified, len },
                    });
                }
            }
        }
        Ok((tabs, closed))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use coris_lsp::testing::Script;
    use gpui_kit::{EntityInputHandler as _, TestAppContext};
    use serde_json::{Value, json};

    use super::*;
    use crate::edit_commands::tests::{act, open, run, select, shown, type_in};
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, present, with};
    use crate::lsp::tests::{fake_only, open_lsp, received, relaunch, wait};
    use crate::replacing::tests::{disk, message};

    /// All that a server can offer.
    pub(crate) fn caps() -> Value {
        let mut caps = Script::default_capabilities();
        let more = json!({
            "codeActionProvider": { "resolveProvider": true },
            "executeCommandProvider": { "commands": ["fake.fix"] },
            "renameProvider": { "prepareProvider": true },
            "documentFormattingProvider": true,
            "documentRangeFormattingProvider": true
        });
        let more = more.as_object().unwrap().clone();
        caps.as_object_mut().unwrap().extend(more);
        caps
    }

    pub(crate) fn able(script: Script) -> Script {
        Script {
            capabilities: Some(script.capabilities.clone().unwrap_or_else(caps)),
            ..script
        }
    }

    /// An answer that a test gives once it knows the folder.
    pub(crate) type Later = Arc<Mutex<Value>>;

    /// The test folder with a server whose answer to `method` is set later.
    pub(crate) fn open_later(
        cx: &mut TestAppContext,
        method: &str,
        script: Script,
    ) -> (Opened, Script, Later) {
        let later = Later::default();
        let script = able(Script {
            shared_reply: Some((method.into(), later.clone())),
            ..script
        });
        let o = open_lsp(cx, fake_only(), true, &script);
        (o, script, later)
    }

    pub(crate) fn uri(o: &Opened, rel: &str) -> String {
        format!("file://{}", o.proj().join(rel).display())
    }

    pub(crate) fn text_edit(line: u32, start: u32, end: u32, new: &str) -> Value {
        json!({ "range": { "start": { "line": line, "character": start },
                           "end": { "line": line, "character": end } },
                "newText": new })
    }

    /// The same edits in each file.
    pub(crate) fn edits(o: &Opened, files: &[&str], edits: &[Value]) -> Value {
        let files = files.iter().map(|rel| (uri(o, rel), json!(edits)));
        json!({ "changes": files.collect::<serde_json::Map<_, _>>() })
    }

    /// Writes files later than a coarse clock could miss.
    pub(crate) fn put(o: &Opened, files: &[(&str, &str)]) {
        for (rel, text) in files {
            write(&o.proj(), rel, text);
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    /// Asks for a rename in `a.txt` and makes what is answered, up to the
    /// first pause; `then` runs in that same turn.
    fn change_and(
        cx: &mut TestAppContext,
        o: &Opened,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
    ) {
        let a = o.proj().join("a.txt");
        let asked = act(cx, o, |s, _, cx| {
            s.lsp.read(cx).registry.rename(&a, 1, "new")
        });
        let change = futures::executor::block_on(asked.expect("a server")).unwrap();
        act(cx, o, |s, w, cx| {
            drop(s.make_change(change, Kind::Rename("new".into()), &a, w, cx));
            then(s, w, cx);
        });
        done(cx, o);
    }

    fn done(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the change", |cx| {
            cx.update(|cx| o.shell.read(cx).replacing.free().is_ok())
        });
        with(cx, o.window, |_, _| {});
    }

    fn change(cx: &mut TestAppContext, o: &Opened) {
        change_and(cx, o, |_, _, _| {});
    }

    pub(crate) fn unsaved(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).editors.read(cx).modified_ids().len())
    }

    #[test]
    fn messages_name_what_was_done_and_why_not() {
        let rename = Kind::Rename("total".into());
        let made = |places, files, unsaved: &[&str]| Made {
            places,
            files,
            unsaved: unsaved.iter().map(PathBuf::from).collect(),
        };
        let text = |(text, detail): Said| format!("{text} | {}", detail.unwrap_or_default());
        assert_eq!(
            text(rename.done(&made(9, 4, &["src/orders.rs"]))),
            "Renamed to `total` | 9 places in 4 files \u{b7} orders.rs left unsaved"
        );
        assert_eq!(
            text(rename.done(&made(1, 1, &[]))),
            "Renamed to `total` | 1 place in 1 file"
        );
        assert_eq!(text(Kind::Fix.done(&made(5, 4, &[]))), "Changed 4 files | ");
        assert_eq!(
            text(Kind::Fix.done(&made(2, 1, &["a", "b"]))),
            "Changed 1 file | a and b left unsaved"
        );
        let refused = |kind: &Kind, why| text(kind.refused(&ChangeError::Refused(why)));
        assert_eq!(
            refused(&rename, Refused::Stale("a".into())),
            "The file changed; try again | Nothing was renamed"
        );
        assert_eq!(
            refused(&rename, Refused::FilesMoved),
            "Nothing was renamed | Coris cannot rename files as part of a change yet"
        );
        assert_eq!(
            refused(&Kind::Fix, Refused::Foreign),
            "Nothing was changed | This fix needs something only another editor has"
        );
        let failed = |path: &str, reason: &str, left: &[&str]| {
            let error = |path: &str, reason: &str| FileError {
                path: path.into(),
                reason: reason.into(),
            };
            text(Kind::Fix.failed(&Failed {
                error: error(path, reason),
                left: left.iter().map(|p| error(p, "read-only")).collect(),
            }))
        };
        assert_eq!(
            failed("src/payments.rs", "read-only", &[]),
            "Nothing was changed | payments.rs is read-only"
        );
        assert_eq!(
            failed("/lib/std.rs", OUTSIDE, &[]),
            "Nothing was changed | The fix would edit /lib/std.rs, outside this workspace"
        );
        assert_eq!(
            failed("b", CHANGED, &[]),
            "The file changed; try again | Nothing was changed"
        );
        assert_eq!(
            failed("b", "no space left", &["src/a.rs"]),
            "Nothing was changed, except in a.rs | a.rs could not be put back: read-only"
        );
    }

    /// US2.2, US2.3: files closed, open and open with unsaved edits.
    #[gpui_kit::test]
    fn a_change_is_made_in_every_file_and_undone(cx: &mut TestAppContext) {
        let (o, script, later) = open_later(cx, "textDocument/rename", Script::default());
        put(
            &o,
            &[
                ("b.txt", "one old\r\nold\n"),
                ("src/c.txt", "one old"),
                ("a.txt", "one old\nold\n"),
            ],
        );
        open(cx, &o, "b.txt");
        open(cx, &o, "a.txt");
        select(cx, &o, &[(8..8, false)]);
        type_in(cx, &o, "x");
        received(cx, &script, "textDocument/didChange", 1);
        *later.lock().unwrap() = edits(
            &o,
            &["a.txt", "b.txt", "src/c.txt"],
            &[text_edit(0, 4, 7, "newer"), text_edit(0, 0, 0, "- ")],
        );
        for from_message in [true, false] {
            change(cx, &o);
            assert_eq!(shown(cx, &o).0, "- one newer\nxold\n");
            assert_eq!(shown(cx, &o).1[0].range, 13..13, "with the text");
            assert_eq!(disk(&o, "a.txt"), "one old\nold\n");
            assert_eq!(disk(&o, "b.txt"), "- one newer\r\nold\n");
            assert_eq!(disk(&o, "src/c.txt"), "- one newer");
            assert_eq!(unsaved(cx, &o), 1);
            assert_eq!(
                message(cx, &o),
                (
                    "Renamed to `new`".into(),
                    "6 places in 3 files \u{b7} a.txt left unsaved".into()
                )
            );
            let b = open(cx, &o, "b.txt");
            assert_eq!(shown(cx, &o).0, "- one newer\nold\n");
            open(cx, &o, "a.txt");
            if from_message {
                click(cx, o.window, "files-change-action");
            } else {
                run(cx, &o, crate::searching::UndoFilesChange);
            }
            done(cx, &o);
            assert_eq!(shown(cx, &o).0, "one old\nxold\n");
            assert_eq!(disk(&o, "b.txt"), "one old\r\nold\n");
            assert_eq!(disk(&o, "src/c.txt"), "one old");
            act(cx, &o, |s, _, cx| {
                assert_eq!(s.editors.read(cx).text(b, cx).unwrap(), "one old\nold\n")
            });
            std::thread::sleep(Duration::from_millis(20));
        }
        // In a tab the change is one step of its own Undo as well.
        change(cx, &o);
        run(cx, &o, gpui_kit::component::input::Undo);
        assert_eq!(shown(cx, &o).0, "one old\nxold\n");
    }

    /// FR-005: one file that may not be changed, and none is.
    #[gpui_kit::test]
    fn one_refused_file_leaves_all_as_they_were(cx: &mut TestAppContext) {
        let (o, script, later) = open_later(cx, "textDocument/rename", Script::default());
        let outside = o.proj().parent().unwrap().join("outside.txt");
        std::fs::write(&outside, "old\n").unwrap();
        put(
            &o,
            &[
                ("a.txt", "old\n"),
                ("b.txt", "old\n"),
                (".git/c.txt", "old\n"),
            ],
        );
        for (name, why) in [
            ("../outside.txt", "outside this workspace"),
            (".git/c.txt", "inside .git"),
        ] {
            let path = match name.strip_prefix("../") {
                Some(_) => outside.clone(),
                None => o.proj().join(name),
            };
            let tab = act(cx, &o, |s, w, cx| {
                s.open_file(path.clone(), w, cx);
                s.active_doc().unwrap()
            });
            select(cx, &o, &[(4..4, false)]);
            type_in(cx, &o, "x");
            open(cx, &o, "a.txt");
            received(cx, &script, "textDocument/didOpen", 1);
            let mut answer = edits(&o, &["a.txt", "b.txt"], &[text_edit(0, 0, 3, "new")]);
            answer["changes"][format!("file://{}", path.display())] =
                json!([text_edit(0, 0, 3, "new")]);
            *later.lock().unwrap() = answer;
            change(cx, &o);
            let (first, detail) = message(cx, &o);
            assert_eq!(first, "Nothing was renamed");
            assert!(detail.starts_with("The rename would edit"), "{detail}");
            assert!(detail.ends_with(why), "{detail}");
            assert_eq!(disk(&o, "a.txt") + &disk(&o, "b.txt"), "old\nold\n");
            assert_eq!(shown(cx, &o).0, "old\n");
            act(cx, &o, |s, _, cx| {
                assert_eq!(s.editors.read(cx).text(tab, cx).unwrap(), "old\nx");
                s.close_doc(tab, cx);
            });
        }
        assert!(cx.update(|cx| o.shell.read(cx).can_undo_files().is_err()));
    }

    /// The last look at the tabs is after the closed files are written: they
    /// are put back.
    #[gpui_kit::test]
    fn a_tab_that_cannot_change_puts_the_written_files_back(cx: &mut TestAppContext) {
        let (o, script, later) = open_later(cx, "textDocument/rename", Script::default());
        put(&o, &[("a.txt", "old\n"), ("b.txt", "old\n")]);
        let a = open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        *later.lock().unwrap() = edits(&o, &["a.txt", "b.txt"], &[text_edit(0, 0, 3, "new")]);

        // Typed in while the others are written.
        change_and(cx, &o, |s, w, cx| {
            let state = s.editors.read(cx).doc(a).unwrap().state.clone();
            state.update(cx, |state, cx| state.insert("x", w, cx));
        });
        assert_eq!(message(cx, &o).0, "The file changed; try again");
        assert_eq!(disk(&o, "a.txt") + &disk(&o, "b.txt"), "old\nold\n");
        assert_eq!(shown(cx, &o).0, "xold\n");
        run(cx, &o, gpui_kit::component::input::Undo);
        std::thread::sleep(Duration::from_millis(20));

        // A character is being composed.
        change_and(cx, &o, |s, w, cx| {
            let state = s.editors.read(cx).doc(a).unwrap().state.clone();
            state.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "", None, w, cx);
                state.replace_and_mark_text_in_range(None, "e", None, w, cx);
            });
        });
        assert_eq!(disk(&o, "b.txt"), "old\n");
        act(cx, &o, |s, w, cx| {
            let state = s.editors.read(cx).doc(a).unwrap().state.clone();
            state.update(cx, |state, cx| state.unmark_text(w, cx));
        });
        run(cx, &o, gpui_kit::component::input::Undo);
        std::thread::sleep(Duration::from_millis(20));

        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.set_read_only(a, cx))
        });
        change(cx, &o);
        assert_eq!(
            message(cx, &o),
            ("Nothing was renamed".into(), "a.txt is read-only".into())
        );
        assert_eq!(disk(&o, "b.txt"), "old\n");
    }

    /// SC-004: only a command the user picked lets a server change files.
    #[gpui_kit::test]
    fn a_server_changes_files_only_while_a_command_runs(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        put(&o, &[("a.txt", "old\n"), ("b.txt", "old\n")]);
        let both = |new: &str| edits(&o, &["a.txt", "b.txt"], &[text_edit(0, 0, 3, new)]);
        let script = able(Script {
            edit_at_start: Some(both("BAD")),
            edit_during: vec![both("new")],
            ..Script::default()
        });
        relaunch(cx, &o, &script);
        open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        wait(cx, "the refusal", |_| {
            script.recorder.answer("edit-start").is_some()
        });
        let refused = script.recorder.answer("edit-start").unwrap();
        assert_eq!(refused["result"]["applied"], false);
        assert_eq!(disk(&o, "a.txt") + &disk(&o, "b.txt"), "old\nold\n");
        assert_eq!(shown(cx, &o).0, "old\n");

        let a = o.proj().join("a.txt");
        let bare = json!([{ "title": "Fix", "command": "fake.fix" }]);
        let picked = {
            let script = script.clone().reply("textDocument/codeAction", bare);
            relaunch(cx, &o, &script);
            received(cx, &script, "textDocument/didOpen", 2);
            let asked = act(cx, &o, |s, _, cx| {
                let mut asked = s.lsp.read(cx).registry.code_actions(&a, 0..0, false);
                asked.pop().unwrap().1
            });
            let actions = futures::executor::block_on(asked).unwrap();
            let action = actions[0].clone();
            let picked = act(cx, &o, |s, _, cx| {
                s.lsp.read(cx).registry.pick_action(&action)
            });
            let picked = futures::executor::block_on(picked.unwrap()).unwrap();
            (action.server, picked.command.unwrap())
        };
        act(cx, &o, |s, w, cx| {
            s.wait_for("Applying the fix\u{2026}", w, cx, async move |this, cx| {
                run_command(&this, &picked.0, &picked.1, &a, cx)
                    .await
                    .unwrap();
            })
        });
        wait(cx, "the answer", |_| {
            script.recorder.answer("edit-0").is_some()
        });
        assert_eq!(
            script.recorder.answer("edit-0").unwrap()["result"]["applied"],
            true
        );
        assert_eq!(disk(&o, "a.txt") + &disk(&o, "b.txt"), "new\nnew\n");
        assert_eq!(message(cx, &o).0, "Changed 2 files");
        wait(cx, "the end of the wait", |cx| {
            cx.update(|cx| o.shell.read(cx).waiting.is_none())
        });
    }

    /// R16: shown after a second, cancelled by its button and by the next.
    #[gpui_kit::test]
    fn a_long_wait_shows_with_cancel(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let ended = Arc::new(Mutex::new(0));
        let start = |cx: &mut TestAppContext, label: &'static str| {
            let ended = ended.clone();
            act(cx, &o, |s, w, cx| {
                s.wait_for(label, w, cx, async move |_, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    *ended.lock().unwrap() += 1;
                })
            });
        };
        let pass = |cx: &mut TestAppContext, millis| {
            cx.executor().advance_clock(Duration::from_millis(millis));
            cx.run_until_parked();
            with(cx, o.window, |_, _| {});
        };
        start(cx, "Renaming\u{2026}");
        pass(cx, 900);
        assert!(!present(cx, o.window, "status-waiting"));
        start(cx, "Formatting\u{2026}");
        pass(cx, 900);
        assert!(!present(cx, o.window, "status-waiting"), "a new wait");
        pass(cx, 200);
        let label = crate::git_panel::tests::label(cx, o.window, "status-waiting");
        assert_eq!(label, "Formatting\u{2026}");
        click(cx, o.window, "status-waiting-cancel");
        assert!(!present(cx, o.window, "status-waiting"));
        pass(cx, 6000);
        assert_eq!(*ended.lock().unwrap(), 0, "both were cancelled");
        start(cx, "Renaming\u{2026}");
        pass(cx, 5100);
        assert_eq!(*ended.lock().unwrap(), 1);
        assert!(!present(cx, o.window, "status-waiting"));
    }

    /// R2: all tabs change in one turn, which must stay short.
    #[gpui_kit::test]
    fn twenty_open_tabs_change_in_one_turn(cx: &mut TestAppContext) {
        let (o, script, later) = open_later(cx, "textDocument/rename", Script::default());
        let names: Vec<String> = (0..19).map(|i| format!("{i}.txt")).collect();
        let text = "old line of text\n".repeat(2000);
        put(&o, &[("a.txt", &text)]);
        for name in &names {
            put(&o, &[(name, &text)]);
            open(cx, &o, name);
        }
        let id = open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 20);
        let mut all: Vec<&str> = names.iter().map(String::as_str).collect();
        all.push("a.txt");
        let each: Vec<Value> = (0..5).map(|i| text_edit(i * 300, 0, 3, "new")).collect();
        *later.lock().unwrap() = edits(&o, &all, &each);
        let a = o.proj().join("a.txt");
        let change = act(cx, &o, |s, _, cx| {
            s.lsp.read(cx).registry.rename(&a, 1, "new")
        });
        let change = futures::executor::block_on(change.unwrap()).unwrap();
        let took = act(cx, &o, |s, w, cx| {
            let (tabs, closed) = s.sort_files(change, cx).unwrap();
            assert_eq!((tabs.len(), closed.len()), (20, 0));
            let roots = [o.proj()];
            let start = Instant::now();
            let done = s
                .editors
                .update(cx, |e, cx| e.change_files(&roots, &tabs, w, cx));
            assert_eq!(done.unwrap().len(), 20);
            start.elapsed()
        });
        eprintln!("20 tabs in one turn: {took:?}");
        assert!(took < Duration::from_secs(1), "{took:?}");
        let new = act(cx, &o, |s, _, cx| s.editors.read(cx).text(id, cx).unwrap());
        assert_eq!(new.matches("new").count(), 5);
        assert_eq!(disk(&o, "3.txt"), new);
        // The user's own, as far as the agents' marks go.
        assert!(cx.update(|cx| o.shell.read(cx).last_edit.is_some()));
    }
}
