//! Rename Symbol (`specs/075-lsp-code-edits` US2): a field over the name, and
//! every use changed at once.

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use coris_lsp::change::{ChangeError, Refused};
use coris_project::change::changed_since;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, KeyDownEvent, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
    point, px,
};

use crate::Shell;
use crate::changing::Kind;
use crate::code_actions::{below, place_of, settle};
use crate::editor::DocId;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

gpui_kit::actions!(editor, [RenameSymbol]);

/// File systems round the time of a change down.
const CLOCK: Duration = Duration::from_secs(1);

pub(crate) struct RenameField {
    doc: DocId,
    version: Option<i32>,
    range: Range<usize>,
    name: String,
    input: Entity<InputState>,
    state: State,
    _events: Subscription,
}

enum State {
    Editing,
    /// The server works: the field takes no text.
    Asking,
    Refused(SharedString),
}

impl Shell {
    pub(crate) fn can_rename(&self, cx: &App) -> bool {
        let path = self.active_path(cx).filter(|_| self.front(cx).editable);
        path.is_some_and(|path| self.lsp.read(cx).registry.offers(&path).rename)
    }

    /// Opens the field over the name at the cursor, or says that there is
    /// none to change.
    pub(crate) fn rename_symbol(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_rename(cx) {
            return;
        }
        let editors = self.editors.read(cx);
        let Some(doc) = self.active_doc().and_then(|id| editors.doc(id)) else {
            return;
        };
        let (id, path, state) = (doc.id, doc.path.clone(), doc.state.clone());
        state.focus_handle(cx).focus(window, cx);
        let registry = &self.lsp.read(cx).registry;
        let version = registry.version(&path);
        let Some(asked) = registry.prepare_rename(&path, state.read(cx).cursor()) else {
            return;
        };
        self.rename = None;
        self.wait_for("Renaming\u{2026}", window, cx, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |this, window, cx| {
                let same = this.lsp.read(cx).registry.version(&path) == version;
                let refused = match answer {
                    Err(reason) => ChangeError::Server(reason),
                    _ if !same => ChangeError::Refused(Refused::Stale(path)),
                    _ if this.active_doc() != Some(id) => return,
                    Ok(None) => return this.note_at_cursor("This cannot be renamed", cx),
                    Ok(Some(found)) => {
                        return this.open_rename(id, version, found, window, cx);
                    }
                };
                this.say(Kind::Rename(String::new()).refused(&refused), window, cx);
            })
            .ok();
        });
    }

    fn open_rename(
        &mut self,
        doc: DocId,
        version: Option<i32>,
        (range, name): (Range<usize>, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| {
            input.set_value(name.clone(), window, cx);
            input.set_selected_range(0..name.len(), cx);
            input.focus(window, cx);
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            let Some(field) = &mut this.rename else {
                return;
            };
            match (event, &field.state) {
                (InputEvent::PressEnter { .. }, State::Editing | State::Refused(_)) => {
                    this.send_rename(window, cx)
                }
                (InputEvent::Change, State::Refused(_)) => {
                    field.state = State::Editing;
                    cx.notify();
                }
                // The user went elsewhere.
                (InputEvent::Blur, State::Editing | State::Refused(_)) => {
                    this.rename = None;
                    cx.notify();
                }
                _ => {}
            }
        });
        self.rename = Some(RenameField {
            doc,
            version,
            range,
            name,
            input,
            state: State::Editing,
            _events: events,
        });
        cx.notify();
    }

    /// Takes the field away and gives the keys back to the text.
    fn close_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.rename.take() else {
            return;
        };
        if self.active_doc() == Some(field.doc)
            && let Some(doc) = self.editors.read(cx).doc(field.doc)
        {
            doc.state.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// Escape in the field.
    fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if (self.rename.as_ref()).is_some_and(|f| matches!(f.state, State::Asking)) {
            self.waiting = None;
        }
        self.close_rename(window, cx);
    }

    /// The wait for a rename was cancelled: the name can be typed again.
    pub(crate) fn rename_cancelled(&mut self) {
        if let Some(field) = &mut self.rename {
            field.state = State::Editing;
        }
    }

    /// Something else is waited for in place of a rename.
    pub(crate) fn rename_given_up(&mut self) {
        self.rename
            .take_if(|field| matches!(field.state, State::Asking));
    }

    /// Enter: asks the server for the change and makes it.
    fn send_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.rename else { return };
        let name = field.input.read(cx).value().trim().to_owned();
        let path = self.editors.read(cx).doc(field.doc).map(|d| d.path.clone());
        let Some(path) = path.filter(|_| !name.is_empty() && name != field.name) else {
            return self.close_rename(window, cx);
        };
        let kind = Kind::Rename(name.clone());
        let (doc, version, offset) = (field.doc, field.version, field.range.start);
        if self.lsp.read(cx).registry.version(&path) != version {
            self.close_rename(window, cx);
            let stale = ChangeError::Refused(Refused::Stale(path));
            return self.say(kind.refused(&stale), window, cx);
        }
        let folders = self.workspace.projects.iter().filter(|p| p.available);
        let folders: Vec<PathBuf> = folders.map(|p| p.root.clone()).collect();
        let since = self.lsp.read(cx).walked;
        self.wait_for("Renaming\u{2026}", window, cx, async move |this, cx| {
            // The server may not know of files changed where Coris does not
            // watch (R1).
            let now = SystemTime::now();
            let changed: Vec<PathBuf> = cx
                .background_spawn(async move {
                    let changed = folders.iter().flat_map(|f| changed_since(f, since));
                    changed.collect()
                })
                .await;
            let asked = this.update(cx, |this, cx| {
                this.lsp.update(cx, |lsp, _| {
                    lsp.registry.files_changed(&changed);
                    lsp.walked = now - CLOCK;
                    let current = lsp.registry.version(&path) == version;
                    current.then(|| lsp.registry.rename(&path, offset, &name))
                })
            });
            let answer = match asked {
                Err(_) => return,
                Ok(None) => Err(ChangeError::Refused(Refused::Stale(path.clone()))),
                Ok(Some(None)) => Err(ChangeError::Server("The server stopped".into())),
                Ok(Some(Some(asked))) => asked.await,
            };
            let made = this.update_in(cx, |this, window, cx| {
                // The user may have gone elsewhere meanwhile.
                let field = this
                    .rename
                    .as_mut()
                    .filter(|f| f.doc == doc && f.input.focus_handle(cx).is_focused(window));
                match (field, answer) {
                    (Some(field), Err(ChangeError::Server(reason))) => {
                        field.state = State::Refused(reason.into());
                        cx.notify();
                        return None;
                    }
                    (Some(_), answer) => {
                        this.close_rename(window, cx);
                        answer
                    }
                    (None, answer) => {
                        this.rename = None;
                        answer
                    }
                }
                .map_err(|why| this.say(kind.refused(&why), window, cx))
                .map(|change| this.make_change(change, kind, &path, window, cx))
                .ok()
            });
            if let Ok(Some(made)) = made {
                made.await.ok();
            }
        });
        // After `wait_for`, which gives up an older wait.
        if let Some(field) = &mut self.rename {
            field.state = State::Asking;
        }
        cx.notify();
    }

    /// Another tab came to the front, or the file closed.
    pub(crate) fn follow_rename(&mut self) {
        let front = self.active_doc();
        self.rename.take_if(|field| Some(field.doc) != front);
    }

    pub(crate) fn render_rename(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(field) = &self.rename else {
            return Vec::new();
        };
        let editors = self.editors.read(cx);
        let Some(state) = editors.doc(field.doc).map(|d| d.state.clone()) else {
            return Vec::new();
        };
        let text = editors.font_size();
        let place = place_of(&state, field.range.start, cx);
        let settle = settle(&state, field.range.start, place.map(|p| p.origin), cx);
        let mut out = vec![settle.into_any_element()];
        let Some(place) = place else { return out };
        let (asking, reason) = match &field.state {
            State::Editing => (false, None),
            State::Asking => (true, None),
            State::Refused(reason) => (false, Some(reason.clone())),
        };
        let refused = reason.is_some();
        // As wide as the name, in a font whose letters are all as wide.
        let end = state
            .read(cx)
            .range_to_bounds(&(field.range.end..field.range.end));
        let old = field.name.chars().count().max(1) as f32;
        let letter = end.map_or(px(text * 0.6), |end| (end.left() - place.left()) / old);
        let typed = field.input.read(cx).value().chars().count() as f32;
        let wide = letter * (typed + 2.) + px(theme::RENAME_PADDING * 2.);
        let hint = reason.unwrap_or_else(|| "Enter to rename \u{b7} Esc to cancel".into());
        let border = if refused {
            theme::DANGER
        } else {
            theme::PRIMARY
        };
        let label = format!("New name for `{}`", field.name);
        let input = div()
            .id("rename-field")
            .aria_description(hint.clone())
            .w(wide.max(px(theme::RENAME_MIN_WIDTH)))
            .h(size(theme::RENAME_HEIGHT))
            .flex()
            .items_center()
            .px(px(theme::RENAME_PADDING - 1.))
            .border_1()
            .border_color(color(border))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN))
            .child(
                Input::new(&field.input)
                    .appearance(false)
                    .aria_label(label)
                    .readonly(asking)
                    .p_0()
                    .font_family(Fonts::mono(cx))
                    .text_size(px(text)),
            )
            .test_support();
        let hint = div()
            .id("rename-hint")
            .role(Role::Status)
            .aria_label(hint.clone())
            .max_w(size(theme::QUICK_FIX_MENU_MAX))
            .px(size(theme::SPACE_8))
            .py(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::ELEVATED))
            .text_size(px(text))
            .text_color(color(if refused { theme::DANGER } else { theme::MUTED }))
            .child(hint)
            .test_support();
        let above = (px(theme::RENAME_HEIGHT) - place.size.height) / 2.;
        let at = point(
            place.left() - px(theme::RENAME_PADDING),
            place.top() - above,
        );
        let card = div()
            .id("rename-symbol")
            .occlude()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.cancel_rename(window, cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .items_start()
            .gap(size(theme::SPACE_4))
            .child(input)
            .child(hint);
        out.push(below(at, card));
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Undo;
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::{able, put, text_edit, unsaved, uri};
    use crate::edit_commands::tests::{
        act, can, editors, open, open_read_only, press, run, select, shown, type_in,
    };
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present};
    use crate::lsp::tests::{open_lsp, received, relaunch, settings_on, wait, with_proj};
    use crate::replacing::tests::{disk, message};

    const PREPARE: &str = "textDocument/prepareRename";
    const RENAME: &str = "textDocument/rename";

    fn name_at(line: u32, start: u32, end: u32) -> Value {
        json!({ "range": { "start": { "line": line, "character": start },
                           "end": { "line": line, "character": end } },
                "placeholder": "old" })
    }

    /// `a.txt` in front with the cursor in its `old`; `b.txt` and `c.txt`
    /// use the name, too.
    fn open_names(
        cx: &mut TestAppContext,
        script: impl FnOnce(&Opened) -> Script,
    ) -> (Opened, Script) {
        let o = open_lsp(cx, settings_on(), true, &Script::default());
        put(
            &o,
            &[
                ("a.txt", "fn old()\n"),
                ("b.txt", "old()\n"),
                ("c.txt", "old()\n"),
            ],
        );
        let script = able(script(&o));
        relaunch(cx, &o, &script);
        open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        wait(cx, "a server", |cx| can(cx, &o, &RenameSymbol));
        select(cx, &o, &[(5..5, false)]);
        (o, script)
    }

    /// Every use becomes `new`.
    fn everywhere(o: &Opened) -> Value {
        let at = |name: &str, start: u32| {
            json!({ "textDocument": { "uri": uri(o, name), "version": null },
                    "edits": [text_edit(0, start, start + 3, "new")] })
        };
        json!({ "documentChanges": [at("a.txt", 3), at("b.txt", 0), at("c.txt", 0)] })
    }

    fn ask(cx: &mut TestAppContext, o: &Opened) {
        press(cx, o, "f2");
        wait(cx, "the field", |cx| present(cx, o.window, "rename-field"));
    }

    fn hint(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "rename-hint")
    }

    fn field(cx: &mut TestAppContext, o: &Opened) -> bool {
        cx.update(|cx| o.shell.read(cx).rename.is_some())
    }

    /// US2.1, US2.2, SC-002: open, unsaved and closed files, and Undo.
    #[gpui_kit::test]
    fn a_rename_changes_every_use_and_undo_puts_them_back(cx: &mut TestAppContext) {
        let (o, script) = open_names(cx, |o| {
            Script::default()
                .reply(PREPARE, name_at(0, 3, 6))
                .reply(RENAME, everywhere(o))
        });
        open(cx, &o, "b.txt");
        type_in(cx, &o, "x");
        run(cx, &o, Undo);
        select(cx, &o, &[(5..5, false)]);
        type_in(cx, &o, " // mine");
        assert_eq!(unsaved(cx, &o), 1);
        open(cx, &o, "a.txt");
        select(cx, &o, &[(5..5, false)]);
        ask(cx, &o);
        let (typed, chosen) = cx.update(|cx| {
            let input = &o.shell.read(cx).rename.as_ref().unwrap().input;
            let input = input.read(cx);
            (input.value().to_string(), input.selected_range())
        });
        assert_eq!((typed.as_str(), chosen), ("old", 0..3));
        assert_eq!(hint(cx, &o), "Enter to rename \u{b7} Esc to cancel");
        cx.simulate_input(o.window.into(), "new");
        press(cx, &o, "enter");
        wait(cx, "the message", |cx| {
            message(cx, &o).0 == "Renamed to `new`"
        });
        assert_eq!(
            message(cx, &o).1,
            "3 places in 3 files \u{b7} b.txt left unsaved"
        );
        assert!(!field(cx, &o));
        assert_eq!(shown(cx, &o).0, "fn new()\n");
        assert_eq!(disk(&o, "a.txt"), "fn new()\n");
        assert_eq!(disk(&o, "b.txt"), "old()\n");
        assert_eq!(disk(&o, "c.txt"), "new()\n");
        let sent = &script.recorder.with(RENAME)[0]["params"];
        assert_eq!(sent["newName"], "new");
        assert_eq!(sent["position"], json!({ "line": 0, "character": 3 }));
        open(cx, &o, "b.txt");
        assert_eq!(shown(cx, &o).0, "new() // mine\n");

        click(cx, o.window, "files-change-action");
        wait(cx, "Undo", |_| disk(&o, "c.txt") == "old()\n");
        assert_eq!(disk(&o, "a.txt"), "fn old()\n");
        assert_eq!(shown(cx, &o).0, "old() // mine\n");
    }

    /// US2.4: the reason stays by the name until another is typed.
    #[gpui_kit::test]
    fn a_refused_name_keeps_the_field_with_the_reason(cx: &mut TestAppContext) {
        let (o, _) = open_names(cx, |_| {
            let refusal = json!({ "code": -32602, "message": "`1x` is not a name" });
            Script::default()
                .reply(PREPARE, name_at(0, 3, 6))
                .reply(RENAME, json!({ "error": refusal }))
        });
        ask(cx, &o);
        cx.simulate_input(o.window.into(), "1x");
        press(cx, &o, "enter");
        wait(cx, "the reason", |cx| {
            hint(cx, &o).contains("is not a name")
        });
        assert_eq!(shown(cx, &o).0, "fn old()\n");
        cx.simulate_input(o.window.into(), "y");
        assert_eq!(hint(cx, &o), "Enter to rename \u{b7} Esc to cancel");
        press(cx, &o, "escape");
        assert!(!field(cx, &o));
        // The keys are the text's again.
        type_in(cx, &o, "z");
        assert_eq!(shown(cx, &o).0, "fn olzd()\n");
    }

    /// US2.5: nothing is asked for the same name or none.
    #[gpui_kit::test]
    fn the_same_name_or_none_closes_the_field(cx: &mut TestAppContext) {
        let (o, script) = open_names(cx, |_| Script::default().reply(PREPARE, name_at(0, 3, 6)));
        ask(cx, &o);
        press(cx, &o, "enter");
        assert!(!field(cx, &o));
        ask(cx, &o);
        press(cx, &o, "backspace");
        press(cx, &o, "enter");
        assert!(!field(cx, &o));
        assert!(script.recorder.with(RENAME).is_empty());
        // Another tab in front: the field goes.
        ask(cx, &o);
        open(cx, &o, "b.txt");
        assert!(!field(cx, &o));
    }

    /// US2.3.
    #[gpui_kit::test]
    fn a_place_without_a_name_gets_a_note(cx: &mut TestAppContext) {
        let (o, _) = open_names(cx, |_| Script::default().reply(PREPARE, Value::Null));
        press(cx, &o, "f2");
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        assert_eq!(label(cx, o.window, "code-note"), "This cannot be renamed");
        assert!(!field(cx, &o));
        open_read_only(cx, &o, "b.txt");
        assert!(!can(cx, &o, &RenameSymbol));
    }

    /// SC-003: one file that cannot be changed, and nothing is.
    #[gpui_kit::test]
    fn nothing_is_renamed_when_one_file_refuses(cx: &mut TestAppContext) {
        let out = tempfile::tempdir().unwrap();
        let outside = out.path().join("x.txt");
        std::fs::write(&outside, "old\n").unwrap();
        let there = format!("file://{}", outside.display());
        let moved = json!({ "documentChanges": [
            { "kind": "rename", "oldUri": there, "newUri": there }] });
        let answers = |o: &Opened| {
            let mut far = everywhere(o);
            far["documentChanges"][2]["textDocument"]["uri"] = there.clone().into();
            Script {
                calls: [(RENAME.to_owned(), vec![far, moved, everywhere(o)])].into(),
                ..Script::default().reply(PREPARE, name_at(0, 3, 6))
            }
        };
        let (o, _) = open_names(cx, answers);
        let rename = |cx: &mut TestAppContext, why: &str| {
            ask(cx, &o);
            cx.simulate_input(o.window.into(), "new");
            press(cx, &o, "enter");
            wait(cx, why, |cx| message(cx, &o).1.contains(why));
            assert_eq!(message(cx, &o).0, "Nothing was renamed");
            assert_eq!(shown(cx, &o).0, "fn old()\n");
            assert_eq!(disk(&o, "a.txt"), "fn old()\n");
            assert_eq!(disk(&o, "b.txt"), "old()\n");
        };
        rename(cx, "outside this workspace");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "old\n");
        rename(cx, "cannot rename files");
        let c = o.proj().join("c.txt");
        let mut mode = std::fs::metadata(&c).unwrap().permissions();
        mode.set_readonly(true);
        std::fs::set_permissions(&c, mode).unwrap();
        rename(cx, "c.txt is read-only");
    }

    /// R1: the server hears of a file changed where nobody watches before it
    /// is asked.
    #[gpui_kit::test]
    fn files_changed_on_disk_are_told_before_the_rename(cx: &mut TestAppContext) {
        let (o, script) = open_names(cx, |o| {
            Script::default()
                .reply(PREPARE, name_at(0, 3, 6))
                .reply(RENAME, everywhere(o))
        });
        ask(cx, &o);
        std::fs::create_dir_all(o.proj().join("deep/down")).unwrap();
        std::fs::write(o.proj().join("deep/down/d.txt"), "old\n").unwrap();
        cx.simulate_input(o.window.into(), "new");
        press(cx, &o, "enter");
        received(cx, &script, RENAME, 1);
        let messages = script.recorder.messages();
        let asked = messages.iter().position(|m| m["method"] == RENAME);
        let told = messages.iter().position(|m| {
            m["method"] == "workspace/didChangeWatchedFiles"
                && m["params"].to_string().contains("deep/down/d.txt")
        });
        assert!(told.expect("it was told") < asked.unwrap());
    }

    /// FR-002: an edit while the server works.
    #[gpui_kit::test]
    fn a_text_edited_meanwhile_is_not_renamed(cx: &mut TestAppContext) {
        let (o, _) = open_names(cx, |o| {
            Script::default()
                .reply(PREPARE, name_at(0, 3, 6))
                .reply(RENAME, everywhere(o))
        });
        ask(cx, &o);
        let editors = editors(cx, &o);
        act(cx, &o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            let state = editors.read(cx).doc(id).unwrap().state.clone();
            state.update(cx, |state, cx| state.replace_all("fn older()\n", w, cx));
        });
        cx.simulate_input(o.window.into(), "new");
        press(cx, &o, "enter");
        wait(cx, "the message", |cx| {
            message(cx, &o).0 == "The file changed; try again"
        });
        assert_eq!(shown(cx, &o).0, "fn older()\n");
        assert_eq!(disk(&o, "b.txt"), "old()\n");
        assert!(!field(cx, &o));
    }

    /// FR-015: Cancel after a second; the name can be sent again.
    #[gpui_kit::test]
    fn a_hanging_rename_can_be_cancelled(cx: &mut TestAppContext) {
        let (o, script) = open_names(cx, |_| Script {
            hang: vec![RENAME.into()],
            ..Script::default().reply(PREPARE, name_at(0, 3, 6))
        });
        ask(cx, &o);
        cx.simulate_input(o.window.into(), "new");
        press(cx, &o, "enter");
        received(cx, &script, RENAME, 1);
        assert!(!present(cx, o.window, "status-waiting"));
        // The field takes no text meanwhile.
        cx.simulate_input(o.window.into(), "er");
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "status-waiting"), "Renaming\u{2026}");
        click(cx, o.window, "status-waiting-cancel");
        wait(cx, "the cancel", |_| {
            !script.recorder.with("$/cancelRequest").is_empty()
        });
        assert!(field(cx, &o));
        press(cx, &o, "enter");
        received(cx, &script, RENAME, 2);
        let again = &script.recorder.with(RENAME)[1]["params"];
        assert_eq!(again["newName"], "new");
        press(cx, &o, "escape");
        assert!(!field(cx, &o));
        assert_eq!(shown(cx, &o).0, "fn old()\n");
    }

    /// A folder of `files` with the real rust-analyzer running in it.
    pub(crate) fn open_rust(cx: &mut TestAppContext, files: &[(&str, &str)]) -> Opened {
        let o = open_proj(cx, |proj| {
            let manifest =
                "[package]\nname = \"scratch\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
            write(proj, "Cargo.toml", manifest);
            for (name, text) in files {
                write(proj, name, text);
            }
            let settings = json!({ "lsp": { "folders": { "<proj>": { "enabled": true } } } });
            write(
                &proj.parent().unwrap().join("user"),
                "settings.json",
                &with_proj(&settings.to_string(), proj),
            );
        });
        let root = o.proj();
        act(cx, &o, move |shell, _, cx| {
            shell.state.set_trusted(&root, true).unwrap();
            shell.set_lsp_launcher(coris_lsp::Launcher::Process, cx);
            let env = std::env::vars_os().collect();
            shell.lsp.update(cx, |lsp, _| lsp.set_env(env));
            shell.refresh_lsp(cx);
        });
        o
    }

    /// [`wait`] for a server that reads a project.
    pub(crate) fn wait_long(
        cx: &mut TestAppContext,
        what: &str,
        mut done: impl FnMut(&mut TestAppContext) -> bool,
    ) {
        let end = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            assert!(std::time::Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// SC-002, and R1 for a closed file with a byte order mark. By hand, with
    /// `rust-analyzer` and `cargo` in the PATH.
    #[gpui_kit::test]
    #[ignore = "runs rust-analyzer and cargo"]
    fn renames_by_rust_analyzer_build_and_undo_to_the_same_bytes(cx: &mut TestAppContext) {
        let files = [
            (
                "src/main.rs",
                "mod pay;\nmod shape;\nuse shape::{Shape, Square};\n\nfn main() {\n    \
                 let s = Square { side: 2 };\n    println!(\"é {} {}\", pay::refund(1, 2), \
                 s.area());\n}\n",
            ),
            (
                "src/pay.rs",
                "\u{feff}pub fn refund(id: u32, cents: u32) -> u32 { id + cents }\r\n\
                 pub fn twice() -> u32 { refund(1, 1) + refund(2, 2) }\r\n",
            ),
            (
                "src/shape.rs",
                "pub trait Shape {\n    fn area(&self) -> u32;\n}\n\npub struct Square {\n    \
                 pub side: u32,\n}\n\nimpl Shape for Square {\n    fn area(&self) -> u32 {\n        \
                 self.side * self.side + crate::pay::twice()\n    }\n}\n",
            ),
        ];
        let o = open_rust(cx, &files);
        let target = tempfile::tempdir().unwrap();
        let builds = |o: &Opened| {
            let mut check = std::process::Command::new("cargo");
            check.args(["check", "--offline"]).current_dir(o.proj());
            check.env("CARGO_TARGET_DIR", target.path());
            let out = check.output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let bytes = |o: &Opened| files.map(|(name, _)| std::fs::read(o.proj().join(name)).unwrap());
        let before = bytes(&o);
        builds(&o);
        // The first line of a closed file with a byte order mark: not guessed.
        let mut marked = true;
        let marked_file = ChangeError::Refused(Refused::Marked(o.proj().join("src/pay.rs")));
        for (file, old, new, changed) in [
            ("src/main.rs", "refund", "pay_back", "4 places in 2 files"),
            ("src/shape.rs", "Square", "Tile", "4 places in 2 files"),
            ("src/shape.rs", "Shape", "Figure", "3 places in 2 files"),
            ("src/shape.rs", "area", "surface", "3 places in 2 files"),
        ] {
            open(cx, &o, file);
            let path = o.proj().join(file);
            let at = shown(cx, &o).0.find(old).unwrap() + 1;
            select(cx, &o, &[(at..at, false)]);
            // Until the folder is read, it knows no name.
            wait_long(cx, "rust-analyzer", |cx| {
                let asked = act(cx, &o, |s, _, cx| {
                    s.lsp.read(cx).registry.rename(&path, at, "probe")
                });
                let change = asked.map(futures::executor::block_on);
                match change {
                    Some(Ok(change)) => change.files.len() == 2,
                    Some(Err(why)) => why == marked_file,
                    None => false,
                }
            });
            press(cx, &o, "f2");
            wait_long(cx, "the field", |cx| field(cx, &o));
            cx.simulate_input(o.window.into(), new);
            press(cx, &o, "enter");
            if std::mem::take(&mut marked) {
                wait_long(cx, "the refusal", |cx| {
                    message(cx, &o).1.contains("byte order mark")
                });
                assert_eq!(bytes(&o), before);
                open(cx, &o, "src/pay.rs");
                open(cx, &o, file);
                press(cx, &o, "f2");
                wait_long(cx, "the field", |cx| field(cx, &o));
                cx.simulate_input(o.window.into(), new);
                press(cx, &o, "enter");
            }
            wait_long(cx, new, |cx| {
                message(cx, &o).0 == format!("Renamed to `{new}`")
            });
            assert_eq!(message(cx, &o).1, changed, "{new}");
            builds(&o);
            click(cx, o.window, "files-change-action");
            wait_long(cx, "Undo", |_| bytes(&o) == before);
        }
    }
}
