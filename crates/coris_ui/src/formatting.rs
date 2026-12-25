//! Format Document, Format Selection and format on save
//! (`specs/075-lsp-code-edits` US3), by the project's own formatter where the
//! user agreed to one (`specs/086-project-formatters`), else by the language
//! server. A save that waits for its format belongs
//! to the documents, not to what the user waits for otherwise: whatever ends
//! the wait, the files are written (R11).

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use coris_lsp::change::{ChangeError, Edit, Refused};
use coris_project::change::CHANGED;
use coris_project::doc::SavedMark;
use coris_project::formatter::Stop;
use coris_project::replace::FileError;
use futures::StreamExt as _;
use futures::stream::{self, FuturesUnordered};
use gpui_kit::{App, AsyncWindowContext, Context, Task, WeakEntity, Window};

use crate::Shell;
use crate::changing::{Kind, SAVING};
use crate::editor::{DocId, SaveAll, TabEdits};
use crate::project_formatter::{Ran, StopOnDrop};
use crate::replacing::some;
use crate::toast::{self, Toast};

/// How long a save waits for its format.
const SAVE_WAIT: Duration = Duration::from_secs(2);
/// How long all files of one save wait for formatters, of which a few run at
/// a time.
const SAVE_ALL_WAIT: Duration = Duration::from_secs(10);
pub(crate) const FORMATTERS: usize = 4;
/// How long Format Document waits for the project's formatter.
const FORMAT_WAIT: Duration = Duration::from_secs(10);
/// Why an answer is not used.
const EDITED: &str = "The file changed meanwhile";
const NOT_REACHED: &str = "There was no time left for the formatter";
const NOT_FORMATTED: &str = "Not formatted";

/// A Save or Save All whose files are being formatted.
pub(crate) struct WaitingSave {
    number: u64,
    /// The files not written yet. Taking one out ends its formatter.
    docs: Vec<(DocId, StopOnDrop)>,
    /// By Save All, which leaves out files that changed on disk.
    all: bool,
    pub(crate) since: Instant,
    _task: Task<()>,
}

/// What the formatter or the server answered for a file.
struct Answer {
    edits: Result<Vec<Edit>, Why>,
    /// The text it was asked about.
    text: SavedMark,
}

enum Why {
    /// The project's formatter: the whole reason.
    Formatter(String),
    Server(ChangeError),
}

type ServerAnswer = Result<Vec<Edit>, ChangeError>;

/// [`ask_either`] for a file of the save `number` whose turn has come. One
/// that was written meanwhile needs nothing any more.
async fn ask_in_turn(
    shell: WeakEntity<Shell>,
    number: u64,
    id: DocId,
    limit: Duration,
    stop: Stop,
    cx: &mut AsyncWindowContext,
) -> Option<Answer> {
    let text = shell.update(cx, |this, cx| {
        let save = this.saves.iter().find(|s| s.number == number)?;
        save.docs.iter().find(|(d, _)| *d == id)?;
        let doc = this.editors.read(cx).doc(id)?;
        Some(SavedMark::new(&doc.state.read(cx).value()))
    });
    let text = text.ok()??;
    if limit.is_zero() {
        let edits = Err(Why::Formatter(NOT_REACHED.into()));
        return Some(Answer { edits, text });
    }
    ask_either(shell, id, true, limit, stop, cx).await
}

/// Asks the project's formatter about a file. When none is on for it, or it
/// does not handle the file, the server is asked, in what is left of `limit`
/// if `save`: a failure never reaches it (`086` FR-012). `None` when nobody
/// formats the file.
async fn ask_either(
    shell: WeakEntity<Shell>,
    id: DocId,
    save: bool,
    limit: Duration,
    stop: Stop,
    cx: &mut AsyncWindowContext,
) -> Option<Answer> {
    let began = Instant::now();
    let run = shell.update(cx, |this, cx| this.formatter_run(id, cx));
    if let Some(run) = run.ok()? {
        let (file, text) = (run.file.clone(), SavedMark::new(&run.text));
        let ran = run.start(limit, stop).await.ok()?;
        shell
            .update(cx, |this, _| this.formatter_ran(&file, &ran))
            .ok()?;
        let edits = match ran {
            Ran::Edits(edits) => Some(Ok(edits
                .into_iter()
                .map(|(range, text)| Edit { range, text })
                .collect())),
            Ran::Failed(why) => Some(Err(Why::Formatter(why))),
            Ran::Stopped => return None,
            Ran::NotHandled(_) => None,
        };
        if let Some(edits) = edits {
            return Some(Answer { edits, text });
        }
    }
    let left = save.then(|| limit.saturating_sub(began.elapsed()));
    let asked = shell.update(cx, |this, cx| {
        (!save || this.formats_on_save(id, cx))
            .then(|| this.ask_server(id, left, cx))
            .flatten()
    });
    Some(asked.ok()??.await)
}

impl Shell {
    /// The file in front can be formatted: whole, or its selection.
    pub(crate) fn can_format(&self, selection: bool, cx: &App) -> bool {
        let Some(path) = self.active_path(cx).filter(|_| self.front(cx).editable) else {
            return false;
        };
        let offers = self.lsp.read(cx).registry.offers(&path);
        match selection {
            true => offers.format_selection && self.has_text_selection(cx),
            false => {
                let own = self.active_doc();
                offers.format || own.is_some_and(|id| self.formatter_offers(id, cx))
            }
        }
    }

    fn ask_format(
        &self,
        id: DocId,
        range: Option<Range<usize>>,
        timeout: Option<Duration>,
        cx: &App,
    ) -> Option<impl Future<Output = ServerAnswer> + use<>> {
        let doc = self.editors.read(cx).doc(id)?;
        let indent = (doc.indent.size, doc.indent.tabs);
        let registry = &self.lsp.read(cx).registry;
        registry.format(&doc.path, range, indent, timeout)
    }

    /// Asks the server about the whole file as it is now.
    fn ask_server(
        &self,
        id: DocId,
        timeout: Option<Duration>,
        cx: &App,
    ) -> Option<impl Future<Output = Answer> + use<>> {
        let doc = self.editors.read(cx).doc(id)?;
        let text = SavedMark::new(&doc.state.read(cx).value());
        let asked = self.ask_format(id, None, timeout, cx)?;
        Some(async move {
            Answer {
                edits: asked.await.map_err(Why::Server),
                text,
            }
        })
    }

    /// Format Document, or Format Selection.
    pub(crate) fn format(&mut self, selection: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc().filter(|_| self.can_format(selection, cx)) else {
            return;
        };
        if !selection {
            return self.format_document(id, window, cx);
        }
        let Some(doc) = self.editors.read(cx).doc(id) else {
            return;
        };
        let state = doc.state.read(cx);
        let (range, text) = (state.selected_range(), SavedMark::new(&state.value()));
        let Some(asked) = self.ask_format(id, Some(range), None, cx) else {
            return;
        };
        self.wait_for(SAVING, window, cx, async move |this, cx| {
            let edits = asked.await.map_err(Why::Server);
            this.update_in(cx, |this, window, cx| {
                this.finish_format(id, Some(Answer { edits, text }), window, cx)
            })
            .ok();
        });
    }

    fn format_document(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.wait_for(SAVING, window, cx, async move |this, cx| {
            // Cancelled, this wait is dropped and the program with it.
            let guard = StopOnDrop::default();
            let stop = guard.0.clone();
            let answer = ask_either(this.clone(), id, false, FORMAT_WAIT, stop, cx).await;
            this.update_in(cx, |this, window, cx| {
                this.finish_format(id, answer, window, cx)
            })
            .ok();
        });
    }

    fn finish_format(
        &mut self,
        id: DocId,
        answer: Option<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let why = match answer.map(|a| (a.edits, a.text)) {
            Some((Ok(edits), text)) => match self.make_format(id, edits, text, window, cx) {
                Ok(()) => return,
                Err(error) => return self.say(Kind::Fix.failed(&error.into()), window, cx),
            },
            Some((Err(Why::Server(why)), _)) => {
                return self.say(Kind::Fix.refused(&why), window, cx);
            }
            Some((Err(Why::Formatter(why)), _)) => why,
            None => "No formatter handles this file".into(),
        };
        let message = Toast::warning(NOT_FORMATTED).detail(why).wrap();
        toast::show(message, window, cx);
    }

    /// Makes the edits of an answer about `text` in the tab, as one undo
    /// step.
    fn make_format(
        &mut self,
        id: DocId,
        edits: Vec<Edit>,
        text: SavedMark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), FileError> {
        let Some(doc) = self.editors.read(cx).doc(id).filter(|_| !edits.is_empty()) else {
            return Ok(());
        };
        let tab = TabEdits {
            id,
            path: doc.path.clone(),
            text,
            edits: edits.into_iter().map(|e| (e.range, e.text)).collect(),
        };
        self.editors
            .update(cx, |editors, cx| editors.change_tab(&tab, window, cx))
    }

    /// Save, by its key or its menu item.
    pub(crate) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc() else { return };
        let at_once = self.format_first(vec![id], false, window, cx);
        if !at_once.is_empty() {
            self.save_active(cx);
            self.ask_about_formatter(at_once, false, window, cx);
        }
    }

    /// Save without Formatting.
    pub(crate) fn save_as_it_is(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc() else { return };
        let mut tabs = self.editors.read(cx).twins(id);
        tabs.push(id);
        if !self.write_waiting(Some(&tabs), cx) {
            self.save_active(cx);
        }
    }

    /// Formats and then writes those of `ids` whose folder has a formatter
    /// on, or asks for it and whose server can. Returns the others; a file whose save waits already
    /// is in neither.
    pub(crate) fn format_first(
        &mut self,
        ids: Vec<DocId>,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<DocId> {
        let (mut others, mut docs) = (Vec::new(), Vec::new());
        let (servers, mut own) = (FuturesUnordered::new(), Vec::new());
        for id in ids {
            let twins = self.editors.read(cx).twins(id);
            let waits = |id: &DocId| {
                self.saves
                    .iter()
                    .any(|s| s.docs.iter().any(|(d, _)| d == id))
            };
            if waits(&id) || twins.iter().any(waits) {
                continue;
            }
            let guard = StopOnDrop::default();
            if self.formatter_on(id, cx) {
                own.push((id, guard.0.clone()));
                docs.push((id, guard));
                continue;
            }
            let asked = (self.formats_on_save(id, cx))
                .then(|| self.ask_server(id, Some(SAVE_WAIT), cx))
                .flatten();
            let Some(asked) = asked else {
                others.push(id);
                continue;
            };
            docs.push((id, guard));
            servers.push(async move { (id, Some(asked.await)) });
        }
        if docs.is_empty() {
            return others;
        }
        self.waits += 1;
        let number = self.waits;
        let ids: Vec<DocId> = docs.iter().map(|(id, _)| *id).collect();
        let task = cx.spawn_in(window, async move |this, cx| {
            let until = Instant::now() + SAVE_ALL_WAIT;
            let (weak, asking) = (this.clone(), cx.clone());
            let own = stream::iter(own.into_iter().map(move |(id, stop)| {
                let (shell, mut cx) = (weak.clone(), asking.clone());
                async move {
                    let left = until.saturating_duration_since(Instant::now());
                    let limit = left.min(SAVE_WAIT);
                    (
                        id,
                        ask_in_turn(shell, number, id, limit, stop, &mut cx).await,
                    )
                }
            }));
            let own = std::pin::pin!(own.buffer_unordered(FORMATTERS));
            let mut answers = stream::select(servers, own);
            let mut unformatted: BTreeMap<String, Vec<String>> = BTreeMap::new();
            while let Some((id, answer)) = answers.next().await {
                this.update_in(cx, |this, window, cx| {
                    if let Some((name, why)) = this.finish_save(number, id, answer, window, cx) {
                        unformatted.entry(why).or_default().push(name);
                    }
                })
                .ok();
            }
            this.update_in(cx, |this, window, cx| {
                this.saves.retain(|s| s.number != number);
                if !unformatted.is_empty() {
                    let whys = unformatted.into_iter().map(|(why, names)| match all {
                        true => format!("{}: {why}", some(names)),
                        false => why,
                    });
                    let whys: Vec<String> = whys.collect();
                    let message = Toast::warning("Saved without formatting");
                    let message = message.detail(whys.join(" \u{b7} ")).wrap();
                    toast::show(message, window, cx);
                }
                this.ask_about_formatter(ids, all, window, cx);
                cx.notify();
            })
            .ok();
        });
        self.saves.push(WaitingSave {
            number,
            docs,
            all,
            since: cx.background_executor().now(),
            _task: task,
        });
        self.show_waiting_later(cx);
        others
    }

    fn formats_on_save(&self, id: DocId, cx: &App) -> bool {
        let Some(doc) = self.editors.read(cx).doc(id).filter(|d| !d.read_only) else {
            return false;
        };
        let projects = self.workspace.projects.iter().map(|p| p.root.as_path());
        let folder = projects
            .filter(|root| doc.path.starts_with(root))
            .max_by_key(|root| root.components().count());
        self.settings.resolve(folder).editor.format_on_save
    }

    /// One file of a waiting save was answered: it is formatted and written.
    /// Returns its name and why it was written as it is.
    fn finish_save(
        &mut self,
        number: u64,
        id: DocId,
        answer: Option<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(String, String)> {
        let wait = self.saves.iter_mut().find(|s| s.number == number)?;
        let all = wait.all;
        let at = wait.docs.iter().position(|(d, _)| *d == id)?;
        wait.docs.remove(at);
        if all {
            // Not written when it changed on disk: not formatted either.
            self.editors.update(cx, |e, cx| e.check(id, window, cx));
        }
        let doc = self.editors.read(cx).doc(id)?;
        let name = crate::replacing::file_name(&doc.path);
        let file = doc.key.clone();
        let skipped = all && doc.notice.is_some();
        let mut failed = false;
        let why = match answer.filter(|_| !skipped).map(|a| (a.edits, a.text)) {
            None => None,
            Some((Ok(edits), text)) => match self.make_format(id, edits, text, window, cx) {
                Ok(()) => {
                    self.formatter_worked(&file);
                    None
                }
                Err(error) if error.reason == CHANGED => Some(EDITED.into()),
                Err(error) => Kind::Fix.failed(&error.into()).1,
            },
            Some((Err(Why::Formatter(why)), _)) => {
                failed = true;
                Some(why)
            }
            Some((Err(Why::Server(ChangeError::Refused(Refused::Stale(_)))), _)) => {
                Some(EDITED.into())
            }
            Some((Err(Why::Server(why)), _)) => Kind::Fix.refused(&why).1,
        };
        let saved = if all {
            let result = self
                .editors
                .update(cx, |e, cx| e.save_all(vec![id], window, cx));
            let saved = result.failed.is_empty() && result.skipped.is_empty();
            self.tell_not_saved(result, window, cx);
            saved
        } else {
            self.editors.update(cx, |e, cx| e.save_reporting(id, cx))
        };
        let why = why.filter(|_| saved)?;
        (!failed || self.formatter_failed(&file, &why)).then_some((name, why))
    }

    /// Writes files whose save waits, as they are: those of `ids`, or all.
    /// Whether there was one.
    pub(crate) fn write_waiting(&mut self, ids: Option<&[DocId]>, cx: &mut Context<Self>) -> bool {
        let mut found = Vec::new();
        for save in &mut self.saves {
            let all = save.all;
            save.docs.retain(|(id, _)| {
                let taken = ids.is_none_or(|ids| ids.contains(id));
                if taken {
                    found.push((*id, all));
                }
                !taken
            });
        }
        self.saves.retain(|s| !s.docs.is_empty());
        for (id, all) in &found {
            self.editors.update(cx, |editors, cx| {
                let changed = editors.doc(*id).is_some_and(|d| d.notice.is_some());
                if !(*all && changed) {
                    editors.save_reporting(*id, cx);
                }
            });
        }
        if !found.is_empty() {
            cx.notify();
        }
        !found.is_empty()
    }

    /// One message for what Save All did not write.
    pub(crate) fn tell_not_saved(
        &self,
        result: SaveAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut message = result.failed;
        if !result.skipped.is_empty() {
            let names = result.skipped.join(", ");
            message.insert(
                0,
                format!("Not saved, changed or deleted on disk: {names}."),
            );
        }
        if !message.is_empty() {
            toast::show(Toast::note(message.join(" ")), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Undo;
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::{able, caps, put, text_edit, unsaved};
    use crate::code_actions::QuickFix;
    use crate::edit_commands::tests::{
        act, can, open, open_read_only, press, run, select, shown, type_in,
    };
    use crate::editing::Save;
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{fake_only, open_lsp, received, relaunch, wait};
    use crate::menus::{FormatDocument, FormatSelection, SaveAll, SaveWithoutFormatting};
    use crate::replacing::tests::{disk, message};

    const FORMAT: &str = "textDocument/formatting";
    const RANGE: &str = "textDocument/rangeFormatting";
    const SAVE: &str = if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    };

    /// Settings with Format on save, and servers on.
    fn on_save() -> Value {
        let mut settings = fake_only();
        settings["editor"] = json!({ "format_on_save": true });
        settings
    }

    /// `m.txt` in front, answered by `script`.
    fn open_text(
        cx: &mut TestAppContext,
        settings: Value,
        text: &str,
        script: Script,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, settings, true, &Script::default());
        put(&o, &[("m.txt", text), ("n.txt", "  two\n")]);
        let script = able(script);
        relaunch(cx, &o, &script);
        open(cx, &o, "m.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        wait(cx, "a server", |cx| can(cx, &o, &FormatDocument));
        (o, script)
    }

    /// Takes the two spaces off the first line.
    fn dedent() -> Script {
        Script::default().reply(FORMAT, json!([text_edit(0, 0, 2, "")]))
    }

    fn hanging() -> Script {
        Script {
            hang: vec![FORMAT.into()],
            ..Script::default()
        }
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::texts(w, cx))
    }

    fn saves(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).saves.len())
    }

    /// US3.1: the whole file in one answer, the cursor on its code.
    #[gpui_kit::test]
    fn formatting_a_file_is_one_step_and_keeps_the_place(cx: &mut TestAppContext) {
        let lines: String = (0..200).map(|n| format!("    line {n}\n")).collect();
        let new: String = (0..200).map(|n| format!("  line {n}\n")).collect();
        let whole = json!([{ "range": { "start": { "line": 0, "character": 0 },
                                        "end": { "line": 200, "character": 0 } },
                             "newText": new }]);
        let script = Script::default().reply(FORMAT, whole);
        let (o, script) = open_text(cx, fake_only(), &lines, script);
        let at = lines.find("ine 150").unwrap();
        act(cx, &o, |s, w, cx| {
            s.jump_to(s.active_doc().unwrap(), 150, 5, w, cx)
        });
        assert_eq!(shown(cx, &o).1[0].range, at..at);
        let scroll = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                let doc = s.editors.read(cx).doc(s.active_doc().unwrap()).unwrap();
                doc.state.read(cx).scroll_offset()
            })
        };
        let before = scroll(cx);
        press(cx, &o, "alt-shift-f");
        wait(cx, "the format", |cx| shown(cx, &o).0 == new);
        let at = new.find("ine 150").unwrap();
        assert_eq!(shown(cx, &o).1[0].range, at..at);
        assert_eq!(scroll(cx), before);
        assert_eq!(disk(&o, "m.txt"), lines, "left unsaved");
        let options = &script.recorder.with(FORMAT)[0]["params"]["options"];
        assert_eq!(*options, json!({ "tabSize": 4, "insertSpaces": true }));
        run(cx, &o, Undo);
        assert_eq!(shown(cx, &o).0, lines);
        assert!(toasts(cx, &o).is_empty());
    }

    /// US3.2, US3.3.
    #[gpui_kit::test]
    fn a_selection_is_formatted_alone(cx: &mut TestAppContext) {
        let script = Script::default().reply(RANGE, json!([text_edit(1, 0, 2, "")]));
        let (o, script) = open_text(cx, fake_only(), "  a\n  b\n", script);
        assert!(!can(cx, &o, &FormatSelection), "nothing is selected");
        select(cx, &o, &[(4..7, false)]);
        run(cx, &o, FormatSelection);
        wait(cx, "the format", |cx| shown(cx, &o).0 == "  a\nb\n");
        let range = &script.recorder.with(RANGE)[0]["params"]["range"];
        assert_eq!(range["start"], json!({ "line": 1, "character": 0 }));
        open_read_only(cx, &o, "n.txt");
        assert!(!can(cx, &o, &FormatDocument));

        let mut bare = caps();
        let bare = bare.as_object_mut().unwrap();
        bare.remove("documentFormattingProvider");
        bare.remove("documentRangeFormattingProvider");
        let script = Script {
            capabilities: Some(json!(bare)),
            ..Script::default()
        };
        let o = open_lsp(cx, on_save(), true, &script);
        open(cx, &o, "a.txt");
        wait(cx, "the server", |cx| can(cx, &o, &QuickFix));
        assert!(!can(cx, &o, &FormatDocument));
        // Saved, and nothing is said.
        type_in(cx, &o, "x");
        press(cx, &o, SAVE);
        assert_eq!(unsaved(cx, &o), 0);
        assert!(toasts(cx, &o).is_empty());
    }

    /// FR-002.
    #[gpui_kit::test]
    fn an_answer_for_an_older_text_is_dropped(cx: &mut TestAppContext) {
        let (o, script) = open_text(cx, fake_only(), "  a\n", hanging());
        press(cx, &o, "alt-shift-f");
        received(cx, &script, FORMAT, 1);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "status-waiting"), "Formatting\u{2026}");
        click(cx, o.window, "status-waiting-cancel");
        assert!(!present(cx, o.window, "status-waiting"));
        act(cx, &o, |s, w, cx| {
            let edit = Edit {
                range: 0..2,
                text: String::new(),
            };
            let id = s.active_doc().unwrap();
            let text = SavedMark::new(&s.editors.read(cx).text(id, cx).unwrap());
            s.make_format(id, vec![edit], text, w, cx).unwrap();
        });
        assert_eq!(shown(cx, &o).0, "a\n");
    }

    /// US3.4, US3.6: by key; and not by Save without Formatting.
    #[gpui_kit::test]
    fn a_save_formats_first(cx: &mut TestAppContext) {
        let (o, script) = open_text(cx, on_save(), "  a\n", dedent());
        select(cx, &o, &[(3..3, false)]);
        type_in(cx, &o, "b");
        run(cx, &o, SaveWithoutFormatting);
        assert_eq!(disk(&o, "m.txt"), "  ab\n");
        assert!(script.recorder.with(FORMAT).is_empty());
        type_in(cx, &o, "c");
        press(cx, &o, SAVE);
        wait(cx, "the save", |_| disk(&o, "m.txt") == "abc\n");
        assert_eq!(unsaved(cx, &o), 0);
        assert_eq!(saves(cx, &o), 0);
        assert!(toasts(cx, &o).is_empty());
        run(cx, &o, Undo);
        assert_eq!(shown(cx, &o).0, "  abc\n");
        run(cx, &o, Save);
        wait(cx, "the menu's save", |_| disk(&o, "m.txt") == "abc\n");
    }

    /// US3.5: auto save, and Save in the dialog of a closing tab.
    #[gpui_kit::test]
    fn other_ways_to_save_do_not_format(cx: &mut TestAppContext) {
        let mut settings = on_save();
        settings["editor"]["auto_save"] = "after_delay".into();
        let (o, script) = open_text(cx, settings, "  a\n", dedent());
        select(cx, &o, &[(3..3, false)]);
        type_in(cx, &o, "b");
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(disk(&o, "m.txt"), "  ab\n");
        type_in(cx, &o, "c");
        let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
        act(cx, &o, |s, w, cx| s.request_close(id, w, cx));
        click(cx, o.window, "dialog-confirm");
        assert_eq!(disk(&o, "m.txt"), "  abc\n");
        assert!(script.recorder.with(FORMAT).is_empty());
    }

    /// US3.4 for Save All, each file by its own folder's settings.
    #[gpui_kit::test]
    fn save_all_formats_the_files_whose_folder_asks_for_it(cx: &mut TestAppContext) {
        let (o, script) = open_text(cx, fake_only(), "  a\n", dedent());
        let project = json!({ "editor": { "format_on_save": true } });
        let dir = o.proj().join(".coris");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), project.to_string()).unwrap();
        let other = tempfile::tempdir().unwrap();
        let far = other.path().join("far.txt");
        std::fs::write(&far, "  f\n").unwrap();
        act(cx, &o, |s, _, cx| {
            s.settings.reload(&dir.join("settings.json"));
            s.apply_settings_change(cx)
        });
        for name in ["m.txt", "n.txt", far.to_str().unwrap()] {
            open(cx, &o, name);
            select(cx, &o, &[(3..3, false)]);
            type_in(cx, &o, "!");
        }
        assert_eq!(unsaved(cx, &o), 3);
        run(cx, &o, SaveAll);
        wait(cx, "the saves", |cx| unsaved(cx, &o) == 0);
        assert_eq!(disk(&o, "m.txt"), "a!\n");
        assert_eq!(disk(&o, "n.txt"), "t!wo\n");
        assert_eq!(std::fs::read_to_string(&far).unwrap(), "  f!\n");
        assert_eq!(script.recorder.with(FORMAT).len(), 2);
    }

    /// US3.7, and a second Save meanwhile.
    #[gpui_kit::test]
    fn a_hanging_server_holds_a_save_for_two_seconds(cx: &mut TestAppContext) {
        let (o, script) = open_text(cx, on_save(), "  a\n", hanging());
        select(cx, &o, &[(3..3, false)]);
        type_in(cx, &o, "b");
        press(cx, &o, SAVE);
        press(cx, &o, SAVE);
        assert_eq!(saves(cx, &o), 1);
        assert_eq!(disk(&o, "m.txt"), "  a\n");
        // What is typed meanwhile is kept and saved.
        type_in(cx, &o, "c");
        assert_eq!(received(cx, &script, FORMAT, 1).len(), 1);
        std::thread::sleep(SAVE_WAIT);
        wait(cx, "the save", |_| disk(&o, "m.txt") == "  abc\n");
        assert_eq!(unsaved(cx, &o), 0);
        let (said, why) = message(cx, &o);
        assert_eq!(said, "Saved without formatting");
        assert!(why.ends_with("did not answer"), "{why}");
    }

    /// R11: whatever ends the wait, the file is written.
    #[gpui_kit::test]
    fn a_waiting_save_is_never_lost(cx: &mut TestAppContext) {
        let (o, script) = open_text(cx, on_save(), "  a\n", hanging());
        let mut text = String::from("  a");
        let mut asked = 0;
        let mut save = |cx: &mut TestAppContext| {
            let end = text.len();
            select(cx, &o, &[(end..end, false)]);
            type_in(cx, &o, "x");
            text.push('x');
            press(cx, &o, SAVE);
            asked += 1;
            received(cx, &script, FORMAT, asked);
            assert_ne!(disk(&o, "m.txt"), format!("{text}\n"));
            format!("{text}\n")
        };
        // Another action leaves it waiting.
        let now = save(cx);
        act(cx, &o, |s, w, cx| s.quick_fix(None, w, cx));
        assert_eq!(saves(cx, &o), 1);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        wait(cx, "no other wait", |cx| {
            cx.update(|cx| o.shell.read(cx).waiting.is_none())
        });
        with(cx, o.window, |_, _| {});
        assert_eq!(label(cx, o.window, "status-waiting"), "Formatting\u{2026}");
        click(cx, o.window, "status-waiting-cancel");
        assert_eq!(disk(&o, "m.txt"), now);

        let now = save(cx);
        run(cx, &o, SaveWithoutFormatting);
        assert_eq!(disk(&o, "m.txt"), now);

        let now = save(cx);
        let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
        act(cx, &o, |s, w, cx| s.request_close(id, w, cx));
        assert_eq!(disk(&o, "m.txt"), now);
        assert!(!present(cx, o.window, "dialog-confirm"), "nothing is asked");

        open(cx, &o, "m.txt");
        let now = save(cx);
        assert!(act(cx, &o, |s, w, cx| s.close_requested(w, cx)));
        assert_eq!(disk(&o, "m.txt"), now);
        assert_eq!(saves(cx, &o), 0);
    }

    /// FR-010: Tab puts in what the file is indented by.
    #[gpui_kit::test]
    fn tab_follows_the_files_own_indentation(cx: &mut TestAppContext) {
        let o = open_lsp(cx, json!({}), true, &Script::default());
        put(
            &o,
            &[
                ("four.txt", "a\n    b\nc\n    d\n"),
                ("tabs.txt", "a\n\tb\n"),
                ("none.txt", "a\n"),
            ],
        );
        for (name, tab) in [("four.txt", "    "), ("tabs.txt", "\t"), ("none.txt", "  ")] {
            open(cx, &o, name);
            select(cx, &o, &[(0..0, false)]);
            press(cx, &o, "tab");
            assert!(shown(cx, &o).0.starts_with(&format!("{tab}a")), "{name}");
        }
        std::fs::write(o.proj().join("none.txt"), "a\n\tb\n").unwrap();
        act(cx, &o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            s.editors.update(cx, |e, cx| e.reload(id, w, cx));
        });
        select(cx, &o, &[(0..0, false)]);
        press(cx, &o, "tab");
        assert!(shown(cx, &o).0.starts_with("\ta"));
    }

    /// SC-006. By hand, with `rust-analyzer` and `cargo fmt` in the PATH.
    #[gpui_kit::test]
    #[ignore = "runs rust-analyzer and cargo"]
    fn rust_analyzer_formats_as_cargo_fmt_does(cx: &mut TestAppContext) {
        use crate::rename_symbol::tests::{open_rust, wait_long};
        let files = [
            (
                "src/main.rs",
                "mod wide ; mod odd;\nfn main( ) {\n  let  m=wide::sum( 1,2 );\n      \
                 println!(\"é {}\",m) ;\n}",
            ),
            (
                "src/wide.rs",
                "use std::{fmt,collections::HashMap};\n#[derive(Debug,Clone)] pub struct A{pub \
                 a:u32,b:HashMap<String,Vec<u32>>}\npub fn sum(a:u32,b:u32)->u32{match a{0=>{b}\n\
                 1=>a+b,_=>[a,b,a,b,a,b].iter().map(|n|n*2).filter(|n|n%3==0).chain([1,2,3])\
                 .sum::<u32>()}}\n",
            ),
            (
                "src/odd.rs",
                "// é ü\n/* a\n   b */\n\n\n\npub trait T{fn f(&self,\n  long_name_of_one: \
                 &'static str, long_name_of_two: &'static str, three: u8)->bool\n;}\n\n",
            ),
        ];
        let o = open_rust(cx, &files);
        let copy = tempfile::tempdir().unwrap();
        std::fs::create_dir(copy.path().join("src")).unwrap();
        for name in ["Cargo.toml", "src/main.rs", "src/wide.rs", "src/odd.rs"] {
            std::fs::copy(o.proj().join(name), copy.path().join(name)).unwrap();
        }
        let done = std::process::Command::new("cargo")
            .arg("fmt")
            .current_dir(copy.path())
            .status();
        assert!(done.unwrap().success());
        for (name, text) in files {
            let wanted = std::fs::read_to_string(copy.path().join(name)).unwrap();
            assert_ne!(wanted, text);
            open(cx, &o, name);
            wait_long(cx, "rust-analyzer", |cx| can(cx, &o, &FormatDocument));
            wait_long(cx, name, |cx| {
                if cx.update(|cx| o.shell.read(cx).waiting.is_none()) {
                    press(cx, &o, "alt-shift-f");
                }
                shown(cx, &o).0 == wanted
            });
            run(cx, &o, Undo);
            assert_eq!(shown(cx, &o).0, text);
        }
    }
}
