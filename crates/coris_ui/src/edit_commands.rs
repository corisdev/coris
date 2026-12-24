//! The editor commands of the menus (`specs/068-editor-commands`): their
//! keys, when each can act (contracts/commands.md), and what the shell does
//! for them. The rules that change a text are in `coris_project::edit`.

use std::path::{Path, PathBuf};

use coris_lsp::actions::Group;
use coris_project::edit::{self, Edit, Sel, comment_forms};
use coris_workspace::command::FileTarget;
use coris_workspace::palette::Mode;
use gpui_kit::base::input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, Focusable as _, InteractiveElement as _, KeyBinding, NoAction, Stateful,
    Window,
};

use crate::code_actions::{QuickFix, Refactor};
use crate::editor::{DocId, Notice};
use crate::editor_menu::EXPLAIN;
use crate::menus::*;
use crate::parameter_hints::ParameterHints;
use crate::rename_symbol::RenameSymbol;
use crate::{CenterTab, Shell, editing, terminal_view};

gpui_kit::actions!(agent, [AddFileToChat, AddSelectionToChat, ExplainSelection]);

/// The key context around a file's text.
pub const FILE_EDITOR: &str = "FileEditor";
/// The text itself: not the fields of its find bar, which are inputs too.
/// Written as GPUI prints it, for [`crate::palette::binding_of_action`].
pub const CONTEXT: &str = "FileEditor > Input && mode == editor";

fn key(linux: &'static str, macos: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        macos
    } else {
        linux
    }
}

pub fn init(cx: &mut App) {
    let shell = Some(editing::CONTEXT);
    let terminal = Some(terminal_view::CONTEXT);
    let text = Some(CONTEXT);
    let open = key("ctrl-o", "cmd-o");
    let save_as = key("ctrl-shift-s", "cmd-shift-s");
    cx.bind_keys([
        KeyBinding::new(open, OpenFile, shell),
        KeyBinding::new(open, NoAction, terminal),
        KeyBinding::new(save_as, SaveAs, shell),
        KeyBinding::new(save_as, NoAction, terminal),
        KeyBinding::new(key("ctrl-/", "cmd-/"), ToggleLineComment, text),
        KeyBinding::new("alt-up", MoveLineUp, text),
        KeyBinding::new("alt-down", MoveLineDown, text),
        KeyBinding::new(key("ctrl-shift-alt-up", "shift-alt-up"), CopyLineUp, text),
        KeyBinding::new(
            key("ctrl-shift-alt-down", "shift-alt-down"),
            CopyLineDown,
            text,
        ),
        // Before the component's own, whose actions they run.
        KeyBinding::new(key("shift-alt-up", "cmd-alt-up"), AddCursorAbove, text),
        KeyBinding::new(key("shift-alt-down", "cmd-alt-down"), AddCursorBelow, text),
        KeyBinding::new(key("ctrl-d", "cmd-d"), AddNextOccurrence, text),
        // Of two keys the menus show the last (`084` R7).
        KeyBinding::new(key("ctrl-f2", "cmd-f2"), SelectAllOccurrences, text),
        KeyBinding::new(
            key("ctrl-shift-l", "cmd-shift-l"),
            SelectAllOccurrences,
            text,
        ),
        KeyBinding::new(
            key("alt-shift-right", "ctrl-shift-cmd-right"),
            ExpandSelection,
            text,
        ),
        KeyBinding::new(
            key("alt-shift-left", "ctrl-shift-cmd-left"),
            ShrinkSelection,
            text,
        ),
        // Over the component's own menu (`075` R8).
        KeyBinding::new(key("ctrl-.", "cmd-."), QuickFix, text),
        KeyBinding::new("f2", RenameSymbol, text),
        KeyBinding::new("alt-shift-f", FormatDocument, text),
        KeyBinding::new(
            key("ctrl-shift-space", "cmd-shift-space"),
            ParameterHints,
            text,
        ),
        KeyBinding::new("ctrl-g", GoToLine, text),
        KeyBinding::new("alt-f3", NextChange, text),
        KeyBinding::new("shift-alt-f3", PreviousChange, text),
    ]);
}

/// Where the user's last edit ended (FR-008).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastEdit {
    pub path: PathBuf,
    /// From 0.
    pub line: u32,
    pub column: u32,
}

/// What the file in front lets the commands do.
#[derive(Default)]
pub(crate) struct Front {
    /// It has text, shown or rendered.
    file: bool,
    /// The text is shown.
    pub(crate) text: bool,
    /// The text is shown and can be changed.
    pub(crate) editable: bool,
    line_comment: bool,
    block_comment: bool,
    revert: bool,
}

impl Shell {
    pub(crate) fn front(&self, cx: &App) -> Front {
        let editors = self.editors.read(cx);
        let Some(doc) = self.active_doc().and_then(|id| editors.doc(id)) else {
            return Front::default();
        };
        let file = doc.picture.as_ref().is_none_or(|p| !p.kind.is_raster());
        let text = file && !doc.preview;
        let editable = text && !doc.read_only;
        let forms = comment_forms(&doc.path);
        Front {
            file,
            text,
            editable,
            line_comment: editable && (forms.line.is_some() || forms.block.is_some()),
            block_comment: editable && forms.block.is_some(),
            revert: !doc.read_only
                && doc.notice != Some(Notice::Deleted)
                && (editors.is_modified(doc.id) || doc.notice == Some(Notice::Changed)),
        }
    }

    /// The handlers of the editor commands, each only while its item can act.
    pub(crate) fn edit_handlers(&self, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let front = self.front(cx);
        let editors = self.editors.read(cx);
        let modified = !editors.modified_ids().is_empty();
        let can_visit_changes = match self.center {
            CenterTab::File(id) => front.file && self.has_line_changes(id),
            CenterTab::Diff(id) => self.diffs.read(cx).has_changes(id),
            _ => false,
        };
        let can_go_to_last_edit = self.last_edit.as_ref().is_some_and(|last| {
            editors.docs().iter().any(|d| d.path == last.path) || last.path.is_file()
        });
        let has_folder = self.workspace.projects.iter().any(|p| p.available);
        el.on_action(
            cx.listener(|this, _: &OpenFile, window, cx| this.open_file_dialog(window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &ToggleAutoSave, window, cx| this.toggle_auto_save(window, cx)),
        )
        .on_action(cx.listener(|this, _: &ToggleRenderWhitespace, window, cx| {
            this.toggle_render_whitespace(window, cx)
        }))
        .when(has_folder, |el| {
            el.on_action(cx.listener(|this, _: &NewFile, window, cx| this.new_file(window, cx)))
        })
        .when(modified, |el| {
            el.on_action(cx.listener(|this, _: &SaveAll, window, cx| this.save_all(window, cx)))
        })
        .when(front.revert, |el| {
            el.on_action(
                cx.listener(|this, _: &RevertFile, window, cx| this.revert_file(window, cx)),
            )
        })
        .when(front.file, |el| {
            el.on_action(
                cx.listener(|this, _: &SaveAs, window, cx| this.save_as_file_dialog(window, cx)),
            )
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| {
                this.open_quick_pick(Mode::Files, ":", window, cx)
            }))
        })
        .when(can_go_to_last_edit, |el| {
            el.on_action(cx.listener(|this, _: &LastEditLocation, window, cx| {
                this.go_to_last_edit(window, cx)
            }))
        })
        .when(can_visit_changes, |el| {
            el.on_action(
                cx.listener(|this, _: &NextChange, window, cx| this.go_to_change(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousChange, window, cx| {
                this.go_to_change(false, window, cx)
            }))
        })
        .when(front.text, |el| {
            el.on_action(cx.listener(|this, _: &AddCursorAbove, window, cx| {
                this.dispatch_to_editor(&input::AddCursorAbove, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AddCursorBelow, window, cx| {
                this.dispatch_to_editor(&input::AddCursorBelow, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AddCursorsToLineEnds, window, cx| {
                this.in_editor(window, cx, |e, id, _, cx| e.cursors_to_line_ends(id, cx))
            }))
            .on_action(cx.listener(|this, _: &AddNextOccurrence, window, cx| {
                this.in_editor(window, cx, |e, id, _, cx| e.add_next_occurrence(id, cx))
            }))
            .on_action(cx.listener(|this, _: &SelectAllOccurrences, window, cx| {
                this.in_editor(window, cx, |e, id, _, cx| e.select_all_occurrences(id, cx))
            }))
            .on_action(cx.listener(|this, _: &ExpandSelection, window, cx| {
                this.in_editor(window, cx, |e, id, _, cx| e.expand_selection(id, cx))
            }))
            .on_action(cx.listener(|this, _: &ShrinkSelection, window, cx| {
                this.in_editor(window, cx, |e, id, _, cx| e.shrink_selection(id, cx))
            }))
            .on_action(
                cx.listener(|this, _: &AddFileToChat, window, cx| {
                    this.add_file_to_chat(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &AddSelectionToChat, window, cx| {
                this.add_selection_to_chat(" ", window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExplainSelection, window, cx| {
                this.add_selection_to_chat(EXPLAIN, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoToBracket, window, cx| {
                this.nav_sync(cx);
                this.in_editor(window, cx, |e, id, window, cx| {
                    e.go_to_bracket(id, window, cx)
                });
                this.record_place(cx);
            }))
        })
        .when(front.editable, |el| {
            el.on_action(cx.listener(|this, _: &MoveLineUp, window, cx| {
                this.edit(window, cx, |t, s| edit::move_lines(t, s, false))
            }))
            .on_action(cx.listener(|this, _: &MoveLineDown, window, cx| {
                this.edit(window, cx, |t, s| edit::move_lines(t, s, true))
            }))
            .on_action(cx.listener(|this, _: &CopyLineUp, window, cx| {
                this.edit(window, cx, |t, s| edit::copy_lines(t, s, false))
            }))
            .on_action(cx.listener(|this, _: &CopyLineDown, window, cx| {
                this.edit(window, cx, |t, s| edit::copy_lines(t, s, true))
            }))
            .on_action(cx.listener(|this, _: &DuplicateSelection, window, cx| {
                this.edit(window, cx, edit::duplicate)
            }))
        })
        .when(self.can_fix(cx), |el| {
            el.on_action(
                cx.listener(|this, _: &QuickFix, window, cx| this.quick_fix(None, window, cx)),
            )
        })
        .when(self.offers_fixes(cx), |el| {
            el.on_action(cx.listener(|this, _: &Refactor, window, cx| {
                this.quick_fix(Some(Group::Refactor), window, cx)
            }))
        })
        .when(self.can_rename(cx), |el| {
            el.on_action(
                cx.listener(|this, _: &RenameSymbol, window, cx| this.rename_symbol(window, cx)),
            )
        })
        .when(self.can_hint(cx), |el| {
            el.on_action(
                cx.listener(|this, _: &ParameterHints, window, cx| {
                    this.parameter_hints(window, cx)
                }),
            )
        })
        .when(self.can_format(false, cx), |el| {
            el.on_action(
                cx.listener(|this, _: &FormatDocument, window, cx| this.format(false, window, cx)),
            )
        })
        .when(self.can_format(true, cx), |el| {
            el.on_action(
                cx.listener(|this, _: &FormatSelection, window, cx| this.format(true, window, cx)),
            )
        })
        .when(front.line_comment, |el| {
            el.on_action(cx.listener(|this, _: &ToggleLineComment, window, cx| {
                let forms = this.active_path(cx).map(|p| comment_forms(&p));
                let forms = forms.unwrap_or_default();
                this.edit(window, cx, |t, s| edit::toggle_line_comment(t, s, &forms))
            }))
        })
        .when(front.block_comment, |el| {
            el.on_action(cx.listener(|this, _: &ToggleBlockComment, window, cx| {
                let forms = this.active_path(cx).map(|p| comment_forms(&p));
                let forms = forms.unwrap_or_default();
                this.edit(window, cx, |t, s| edit::toggle_block_comment(t, s, &forms))
            }))
        })
    }

    pub(crate) fn active_path(&self, cx: &App) -> Option<PathBuf> {
        let id = self.active_doc()?;
        Some(self.editors.read(cx).doc(id)?.path.clone())
    }

    /// Runs `command` on the file in front and leaves the focus in it: the
    /// menu and the palette take it away.
    fn in_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        command: impl FnOnce(
            &mut crate::editor::Editors,
            DocId,
            &mut Window,
            &mut Context<crate::editor::Editors>,
        ),
    ) {
        let Some(id) = self.active_doc() else { return };
        self.editors.update(cx, |editors, cx| {
            command(editors, id, window, cx);
            if let Some(doc) = editors.doc(id) {
                doc.state.focus_handle(cx).focus(window, cx);
            }
        });
    }

    fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        command: impl FnOnce(&str, &[Sel]) -> Option<Edit>,
    ) {
        self.in_editor(window, cx, |editors, id, window, cx| {
            editors.apply_edit(id, command, window, cx)
        });
    }

    /// Runs one of the component's own actions in the file in front.
    fn dispatch_to_editor(
        &mut self,
        action: &dyn gpui_kit::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_editor(window, cx, |_, _, _, _| ());
        let doc = self.active_doc();
        if let Some(doc) = doc.and_then(|id| self.editors.read(cx).doc(id)) {
            let (focus, action) = (doc.state.focus_handle(cx), action.boxed_clone());
            window.defer(cx, move |window, cx| {
                focus.dispatch_action(&*action, window, cx)
            });
        }
    }

    /// Goes to a place in an open file and records it for Back (`008`):
    /// `line` and `column` count from 0.
    pub(crate) fn jump_to(
        &mut self,
        id: DocId,
        line: u32,
        column: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav_sync(cx);
        self.editors
            .update(cx, |e, cx| e.jump(id, line, column, window, cx));
        self.record_place(cx);
    }

    /// Next Change or Previous Change: in a diff, what its toolbar does.
    fn go_to_change(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let CenterTab::Diff(id) = self.center {
            let step = if forward { 1 } else { -1 };
            self.diffs
                .update(cx, |diffs, cx| diffs.go_to_change(id, step, cx));
        } else {
            self.go_to_line_change(forward, window, cx);
        }
    }

    /// The user edited `id`: Last Edit Location goes there.
    pub(crate) fn note_edit(&mut self, id: DocId, cx: &App) {
        if let Some(doc) = self.editors.read(cx).doc(id) {
            let cursor = doc.state.read(cx).cursor_position();
            self.last_edit = Some(LastEdit {
                path: doc.path.clone(),
                line: cursor.line,
                column: cursor.character,
            });
        }
    }

    /// `from` is now `to`: the last edit was made there.
    pub(crate) fn move_last_edit(&mut self, from: &Path, to: &Path) {
        if let Some(last) = &mut self.last_edit
            && let Ok(rest) = last.path.strip_prefix(from)
        {
            last.path = if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            };
        }
    }

    fn go_to_last_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.last_edit.clone() else {
            return;
        };
        self.nav_sync(cx);
        let target = FileTarget {
            path: last.path,
            line: Some(last.line + 1),
            column: Some(last.column + 1),
        };
        if let Ok(id) = self.open_file_at(&target, true, window, cx) {
            // Shown already: in the middle of the view.
            self.jump_to(id, last.line, last.column, window, cx);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::ops::Range;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Action, Entity, TestAppContext};

    use super::*;
    use crate::agent_sessions::window_tests::wait_until;
    use crate::editor::Editors;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{label, present, with};
    use crate::menus;
    use crate::palette::{GoBack, OpenCommands};

    pub(crate) fn act<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let shell = o.shell.clone();
        let out = with(cx, o.window, move |window, cx| {
            shell.update(cx, |shell, cx| f(shell, window, cx))
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        out
    }

    pub(crate) fn open(cx: &mut TestAppContext, o: &Opened, name: &str) -> DocId {
        let path = o.proj().join(name);
        act(cx, o, |s, w, cx| {
            s.open_file(path, w, cx);
            s.active_doc().expect("the file is in front")
        })
    }

    pub(crate) fn editors(cx: &mut TestAppContext, o: &Opened) -> Entity<Editors> {
        cx.update(|cx| o.shell.read(cx).editors.clone())
    }

    /// The text of the file in front and its selections, the active first.
    pub(crate) fn shown(cx: &mut TestAppContext, o: &Opened) -> (String, Vec<Sel>) {
        let editors = editors(cx, o);
        cx.update(|cx| {
            let id = o.shell.read(cx).active_doc().expect("a file is in front");
            let editors = editors.read(cx);
            (editors.text(id, cx).unwrap(), editors.selections(id, cx))
        })
    }

    pub(crate) fn text(cx: &mut TestAppContext, o: &Opened) -> String {
        shown(cx, o).0
    }

    pub(crate) fn ranges(cx: &mut TestAppContext, o: &Opened) -> Vec<Range<usize>> {
        shown(cx, o).1.into_iter().map(|s| s.range).collect()
    }

    /// The line and column shown in the status bar.
    pub(crate) fn place(cx: &mut TestAppContext, o: &Opened) -> (u32, u32) {
        let editors = editors(cx, o);
        cx.update(|cx| {
            let id = o.shell.read(cx).active_doc().expect("a file is in front");
            editors.read(cx).position(id, cx).unwrap()
        })
    }

    pub(crate) fn select(cx: &mut TestAppContext, o: &Opened, sels: &[(Range<usize>, bool)]) {
        let sels = sels.to_vec();
        act(cx, o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            state.update(cx, |state, cx| {
                state.focus(w, cx);
                state.set_selections(sels, cx)
            });
        });
    }

    pub(crate) fn go(cx: &mut TestAppContext, o: &Opened, line: u32) {
        act(cx, o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            s.editors.update(cx, |e, cx| e.jump(id, line - 1, 0, w, cx));
        });
    }

    pub(crate) fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |w, cx| w.press(&key, cx));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// Types into the focused text, at every cursor.
    pub(crate) fn type_in(cx: &mut TestAppContext, o: &Opened, text: &str) {
        cx.simulate_input(o.window.into(), text);
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    pub(crate) fn can(cx: &mut TestAppContext, o: &Opened, action: &dyn Action) -> bool {
        let action = action.boxed_clone();
        with(cx, o.window, |w, cx| w.is_action_available(&*action, cx))
    }

    pub(crate) fn run(cx: &mut TestAppContext, o: &Opened, action: impl Action) {
        assert!(can(cx, o, &action), "{} is disabled", action.name());
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(action), cx)
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=Ann", "-c", "user.email=ann@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(ok.status.success(), "git {args:?}");
    }

    pub(crate) fn commit(proj: &Path) {
        git(proj, &["init", "-q"]);
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "one"]);
    }

    pub(crate) fn comment_key() -> &'static str {
        key("ctrl-/", "cmd-/")
    }

    /// Copy Line Up and Copy Line Down.
    pub(crate) fn copy_keys() -> [&'static str; 2] {
        [
            key("ctrl-shift-alt-up", "shift-alt-up"),
            key("ctrl-shift-alt-down", "shift-alt-down"),
        ]
    }

    pub(crate) fn numbered(lines: usize) -> String {
        (1..=lines).map(|i| format!("line {i}\n")).collect()
    }

    /// A read-only tab of `name`, as a definition outside the folders opens.
    pub(crate) fn open_read_only(cx: &mut TestAppContext, o: &Opened, name: &str) -> DocId {
        let id = open(cx, o, name);
        act(cx, o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.set_read_only(id, cx))
        });
        id
    }

    fn line_hint(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
        present(cx, o.window, "quick-pick-line-hint")
            .then(|| label(cx, o.window, "quick-pick-line-hint"))
    }

    fn type_query(cx: &mut TestAppContext, o: &Opened, text: &'static str) {
        act(cx, o, |s, w, cx| {
            let palette = s.palette.clone().expect("the palette is open");
            palette.update(cx, |p, cx| p.set_query(text, w, cx));
        });
    }

    /// US1.1 to 1.3 and 1.8.
    #[gpui_kit::test]
    fn go_to_line_goes_to_a_line_and_a_column(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", &numbered(200)));
        assert!(!can(cx, &o, &menus::GoToLine));
        open(cx, &o, "a.rs");
        go(cx, &o, 12);
        press(cx, &o, "ctrl-g");
        let hint = "Current line: 12 of 201. Type a line number to go to.";
        assert_eq!(line_hint(cx, &o).as_deref(), Some(hint));
        // Nothing to go to: Enter leaves the palette open.
        for text in [":", ":0", ":x"] {
            type_query(cx, &o, text);
            assert_eq!(line_hint(cx, &o).as_deref(), Some(hint));
            press(cx, &o, "enter");
            assert!(present(cx, o.window, "quick-pick"), "{text}");
        }
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(place(cx, &o), (12, 1));

        press(cx, &o, "ctrl-g");
        type_query(cx, &o, ":142:3");
        assert_eq!(
            label(cx, o.window, "quick-pick-line"),
            "Go to line 142, column 3."
        );
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "quick-pick"));
        assert_eq!(place(cx, &o), (142, 3));
        // The editor has the focus and the line is in the middle.
        press(cx, &o, "right");
        assert_eq!(place(cx, &o), (142, 4));
        act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.read(cx);
            let rows = state.visible_row_range().unwrap();
            let middle = (rows.start + rows.end) / 2;
            assert!(middle.abs_diff(141) <= 3, "{rows:?}");
        });
        run(cx, &o, GoBack);
        assert_eq!(place(cx, &o), (12, 1));

        // Past the end: the last line and its last column.
        for (text, at) in [(":99999999999", (201, 1)), (":7:99", (7, 7))] {
            press(cx, &o, "ctrl-g");
            type_query(cx, &o, text);
            press(cx, &o, "enter");
            assert_eq!(place(cx, &o), at);
        }
    }

    #[gpui_kit::test]
    fn go_to_line_without_a_file_says_so(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        press(cx, &o, crate::palette::FILES_KEY);
        type_query(cx, &o, ":4");
        assert_eq!(
            line_hint(cx, &o).as_deref(),
            Some("Open a file to go to a line.")
        );
    }

    /// Edge cases: rendered Markdown switches to its text, pictures have
    /// none, a read-only file can be moved through.
    #[gpui_kit::test]
    fn rendered_pictures_and_read_only_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.md", &numbered(60));
            write(p, "a.png", "not a picture");
            write(p, "a.rs", "fn a() {}\n");
        });
        let id = open(cx, &o, "a.md");
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.set_preview(id, true, cx));
        });
        assert!(can(cx, &o, &menus::SaveAs));
        for action in text_items().iter().chain(&edit_items()) {
            assert!(!can(cx, &o, &**action), "{}", action.name());
        }
        run(cx, &o, menus::GoToLine);
        type_query(cx, &o, ":30");
        press(cx, &o, "enter");
        let editors = editors(cx, &o);
        assert!(cx.update(|cx| !editors.read(cx).doc(id).unwrap().preview));
        assert_eq!(place(cx, &o), (30, 1));

        open(cx, &o, "a.png");
        for action in text_items().iter().chain(&edit_items()) {
            assert!(!can(cx, &o, &**action), "{}", action.name());
        }
        assert!(!can(cx, &o, &menus::GoToLine));
        assert!(!can(cx, &o, &menus::SaveAs));

        open_read_only(cx, &o, "a.rs");
        for action in text_items() {
            assert!(can(cx, &o, &*action), "{}", action.name());
        }
        for action in edit_items() {
            assert!(!can(cx, &o, &*action), "{}", action.name());
        }
        assert!(can(cx, &o, &menus::GoToLine) && can(cx, &o, &menus::SaveAs));

        // The chat in front: nothing to act on, but the setting.
        act(cx, &o, |s, _, cx| s.select_center(CenterTab::Chat, cx));
        for action in text_items().iter().chain(&edit_items()) {
            assert!(!can(cx, &o, &**action), "{}", action.name());
        }
        assert!(can(cx, &o, &menus::ToggleRenderWhitespace));
    }

    /// The items that need the text shown.
    fn text_items() -> Vec<Box<dyn Action>> {
        vec![
            Box::new(menus::ExpandSelection),
            Box::new(menus::ShrinkSelection),
            Box::new(menus::AddCursorAbove),
            Box::new(menus::AddCursorBelow),
            Box::new(menus::AddCursorsToLineEnds),
            Box::new(menus::AddNextOccurrence),
            Box::new(menus::SelectAllOccurrences),
            Box::new(menus::GoToBracket),
        ]
    }

    /// The items that change it.
    fn edit_items() -> Vec<Box<dyn Action>> {
        vec![
            Box::new(menus::ToggleLineComment),
            Box::new(menus::ToggleBlockComment),
            Box::new(menus::CopyLineUp),
            Box::new(menus::CopyLineDown),
            Box::new(menus::MoveLineUp),
            Box::new(menus::MoveLineDown),
            Box::new(menus::DuplicateSelection),
        ]
    }

    /// The comment items follow the language (FR-015).
    #[gpui_kit::test]
    fn comment_items_follow_the_language(cx: &mut TestAppContext) {
        let files = [
            ("a.rs", true, true),
            ("a.py", true, false),
            ("a.css", true, true),
            ("a.json", false, false),
            ("a.jsonc", true, true),
            ("a.txt", false, false),
        ];
        let o = open_proj(cx, |p| files.iter().for_each(|f| write(p, f.0, "a\n")));
        for (name, line, block) in files {
            open(cx, &o, name);
            assert_eq!(can(cx, &o, &menus::ToggleLineComment), line, "{name}");
            assert_eq!(can(cx, &o, &menus::ToggleBlockComment), block, "{name}");
        }
    }

    /// US1.7 and 1.8: the user's edits only.
    #[gpui_kit::test]
    fn last_edit_location_returns_to_the_users_last_edit(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.rs", &numbered(100));
            write(p, "b.rs", &numbered(100));
        });
        let a = open(cx, &o, "a.rs");
        assert!(!can(cx, &o, &menus::LastEditLocation));
        go(cx, &o, 40);
        type_in(cx, &o, "xy");
        go(cx, &o, 80);
        run(cx, &o, menus::LastEditLocation);
        assert_eq!(place(cx, &o), (40, 3));
        run(cx, &o, GoBack);
        assert_eq!(place(cx, &o), (80, 1));

        // An agent writes, and the file is read again from disk: not the
        // user's edits.
        let b = open(cx, &o, "b.rs");
        act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| {
                e.write_through(b, "agent\n".into(), w, cx).unwrap();
            })
        });
        type_in(cx, &o, "z");
        let last = act(cx, &o, |s, _, _| s.last_edit.clone().unwrap());
        assert!(last.path.ends_with("b.rs"));
        act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| e.reload(b, w, cx));
        });
        assert_eq!(act(cx, &o, |s, _, _| s.last_edit.clone().unwrap()), last);

        // A closed file opens again, under its new name after a rename.
        open(cx, &o, "a.rs");
        type_in(cx, &o, "!");
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.save(a, cx)).unwrap();
            s.close_doc(a, cx);
        });
        let (from, to) = (o.proj().join("a.rs"), o.proj().join("c.rs"));
        std::fs::rename(&from, &to).unwrap();
        act(cx, &o, |s, w, cx| s.entry_renamed(&from, &to, w, cx));
        run(cx, &o, menus::LastEditLocation);
        let path = act(cx, &o, |s, _, cx| s.active_path(cx).unwrap());
        assert_eq!(path, to);
        assert!(text(cx, &o).contains('!'));

        // Gone from disk and closed: disabled.
        act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            s.close_doc(id, cx);
        });
        std::fs::remove_file(&to).unwrap();
        act(cx, &o, |_, _, cx| cx.notify());
        assert!(!can(cx, &o, &menus::LastEditLocation));
    }

    /// The other tab of a file is brought along by Coris; the edit is still
    /// the user's, once.
    #[gpui_kit::test]
    fn an_edit_in_a_file_open_twice_is_where_it_was_made(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", &numbered(50)));
        let a = open(cx, &o, "a.rs");
        act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| e.open_twin(a, w, cx));
        });
        go(cx, &o, 30);
        type_in(cx, &o, "x");
        let last = act(cx, &o, |s, _, _| s.last_edit.clone().unwrap());
        assert_eq!((last.line, last.column), (29, 1));
    }

    /// Edge case: the keys do nothing in other text fields.
    #[gpui_kit::test]
    fn the_keys_do_nothing_in_other_fields(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "foo foo\nfoo\n"));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(1..1, false)]);
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(input::Search), cx)
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        let before = shown(cx, &o);
        for k in [
            "ctrl-g",
            key("ctrl-d", "cmd-d"),
            "alt-down",
            key("ctrl-/", "cmd-/"),
        ] {
            press(cx, &o, k);
            assert!(!present(cx, o.window, "quick-pick"));
            assert_eq!(shown(cx, &o), before, "{k}");
        }
        // Nor in a field outside the file, with the file still in front.
        press(cx, &o, crate::searching::FIND_KEY);
        for k in ["ctrl-g", key("ctrl-d", "cmd-d"), "alt-down"] {
            press(cx, &o, k);
            assert!(!present(cx, o.window, "quick-pick"));
            assert_eq!(shown(cx, &o), before, "{k}, searching");
        }
    }

    /// The palette's row runs the command and shows its key (FR-001).
    #[gpui_kit::test]
    fn the_palette_runs_a_command_in_the_editor(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\nb\n"));
        open(cx, &o, "a.rs");
        run(cx, &o, OpenCommands);
        type_query(cx, &o, ">Move Line Down");
        wait_until(cx, "the command", |cx| {
            present(cx, o.window, "quick-pick-row-0")
        });
        assert_eq!(
            label(cx, o.window, "quick-pick-row-0"),
            "Selection: Move Line Down"
        );
        press(cx, &o, "enter");
        assert_eq!(text(cx, &o), "b\na\n");
        // The editor has the focus back.
        press(cx, &o, "alt-up");
        assert_eq!(text(cx, &o), "a\nb\n");
        let keys = with(cx, o.window, |w, cx| {
            let context = gpui_kit::KeyContext::parse(editing::CONTEXT).ok();
            crate::palette::binding_of_action(w, &menus::MoveLineDown, &context, cx)
        });
        assert!(!keys.is_empty());
    }

    // --- US4 ---

    #[gpui_kit::test]
    fn cursors_are_added_above_below_and_at_line_ends(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "abcd\nab\nabcd\n"));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(3..3, false)]);
        press(cx, &o, key("shift-alt-down", "cmd-alt-down"));
        // The line below is shorter: its end.
        let mut at = ranges(cx, &o);
        at.sort_by_key(|r| r.start);
        assert_eq!(at, [3..3, 7..7]);
        press(cx, &o, "escape");
        assert_eq!(ranges(cx, &o).len(), 1);
        select(cx, &o, &[(8..8, false)]);
        run(cx, &o, menus::AddCursorAbove);
        assert_eq!(ranges(cx, &o).len(), 2);

        select(cx, &o, &[(1..10, false)]);
        run(cx, &o, menus::AddCursorsToLineEnds);
        let mut at = ranges(cx, &o);
        at.sort_by_key(|r| r.start);
        assert_eq!(at, [4..4, 7..7, 12..12]);
        type_in(cx, &o, ";;");
        assert_eq!(text(cx, &o), "abcd;;\nab;;\nabcd;;\n");
        press(cx, &o, key("ctrl-z", "cmd-z"));
        assert_eq!(text(cx, &o), "abcd\nab\nabcd\n");
    }

    /// US4.3 to 4.6.
    #[gpui_kit::test]
    fn occurrences_are_selected_one_by_one_or_all(cx: &mut TestAppContext) {
        let source = "foo Foo foox\nfoo foo\nfoo\n";
        let o = open_proj(cx, |p| write(p, "a.rs", source));
        open(cx, &o, "a.rs");
        let next = key("ctrl-d", "cmd-d");
        // From a cursor: whole words, wrapping, until all are selected.
        select(cx, &o, &[(14..14, false)]);
        press(cx, &o, next);
        assert_eq!(ranges(cx, &o), std::slice::from_ref(&(13..16)));
        for active in [17..20, 21..24, 0..3, 0..3] {
            press(cx, &o, next);
            assert_eq!(ranges(cx, &o)[0], active);
        }
        assert_eq!(ranges(cx, &o).len(), 4);
        type_in(cx, &o, "bar");
        assert_eq!(text(cx, &o), "bar Foo foox\nbar bar\nbar\n");
        // The component makes the key that replaces a selection a step of its
        // own, with one cursor as with many; each step is undone everywhere.
        press(cx, &o, key("ctrl-z", "cmd-z"));
        assert_eq!(text(cx, &o), "b Foo foox\nb b\nb\n");
        press(cx, &o, key("ctrl-z", "cmd-z"));
        assert_eq!(text(cx, &o), source);

        // From a selection: anywhere.
        select(cx, &o, &[(0..3, false)]);
        press(cx, &o, next);
        assert_eq!(ranges(cx, &o), [8..11, 0..3]);
        press(cx, &o, key("ctrl-shift-l", "cmd-shift-l"));
        assert_eq!(ranges(cx, &o).len(), 5);
        press(cx, &o, "escape");
        assert_eq!(ranges(cx, &o).len(), 1);

        select(cx, &o, &[(18..18, false)]);
        run(cx, &o, menus::SelectAllOccurrences);
        assert_eq!(ranges(cx, &o), [17..20, 0..3, 13..16, 21..24]);
        // A selection made in between begins anew: any text, not whole words.
        select(cx, &o, &[(13..16, false)]);
        press(cx, &o, key("ctrl-shift-l", "cmd-shift-l"));
        assert_eq!(ranges(cx, &o).len(), 5);

        // A read-only file: selecting works.
        open_read_only(cx, &o, "a.rs");
        select(cx, &o, &[(1..1, false)]);
        press(cx, &o, next);
        assert_eq!(ranges(cx, &o), std::slice::from_ref(&(0..3)));
    }

    // --- US5 ---

    /// US5.1.
    #[gpui_kit::test]
    fn go_to_bracket_passes_strings(cx: &mut TestAppContext) {
        let source = "fn a() {\n    b(\"}\"); // }\n}\n";
        let o = open_proj(cx, |p| write(p, "a.rs", source));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(7..7, false)]);
        run(cx, &o, menus::GoToBracket);
        assert_eq!(place(cx, &o), (3, 1));
        run(cx, &o, menus::GoToBracket);
        assert_eq!(place(cx, &o), (1, 8));
        // Inside a pair: its end. With no pair it stays.
        select(cx, &o, &[(9..9, false)]);
        run(cx, &o, menus::GoToBracket);
        assert_eq!(place(cx, &o), (3, 1));
        select(cx, &o, &[(1..1, false)]);
        run(cx, &o, menus::GoToBracket);
        assert_eq!(place(cx, &o), (1, 2));
    }

    /// US5.2.
    #[gpui_kit::test]
    fn expand_and_shrink_walk_the_same_steps(cx: &mut TestAppContext) {
        let source = "f(aa, [bb]);\ng(cc);\n";
        let o = open_proj(cx, |p| write(p, "a.rs", source));
        open(cx, &o, "a.rs");
        let expand = key("alt-shift-right", "ctrl-shift-cmd-right");
        let shrink = key("alt-shift-left", "ctrl-shift-cmd-left");
        select(cx, &o, &[(8..8, false)]);
        let steps = [7..9, 6..10, 2..10, 1..11, 0..source.len()];
        for step in &steps {
            press(cx, &o, expand);
            assert_eq!(ranges(cx, &o), std::slice::from_ref(step));
        }
        press(cx, &o, expand);
        for step in steps[..4].iter().rev().chain([&(8..8)]) {
            press(cx, &o, shrink);
            assert_eq!(ranges(cx, &o), std::slice::from_ref(step));
        }
        press(cx, &o, shrink);
        assert_eq!(ranges(cx, &o), std::slice::from_ref(&(8..8)));

        // Several cursors grow on their own; a move or an edit ends it.
        select(cx, &o, &[(3..3, false), (16..16, false)]);
        run(cx, &o, menus::ExpandSelection);
        assert_eq!(ranges(cx, &o), [2..4, 15..17]);
        select(cx, &o, &[(3..3, false)]);
        run(cx, &o, menus::ShrinkSelection);
        assert_eq!(ranges(cx, &o), std::slice::from_ref(&(3..3)));
        run(cx, &o, menus::ExpandSelection);
        type_in(cx, &o, "x");
        let after = ranges(cx, &o);
        run(cx, &o, menus::ShrinkSelection);
        assert_eq!(ranges(cx, &o), after);
    }

    /// US5.3.
    #[gpui_kit::test]
    fn render_whitespace_is_a_setting_of_every_file(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.rs", "a \tb\n");
            write(p, "b.rs", "b\n");
        });
        let a = open(cx, &o, "a.rs");
        let b = open(cx, &o, "b.rs");
        let editors = editors(cx, &o);
        let shows = |cx: &mut TestAppContext, id| {
            cx.update(|cx| editors.read(cx).shows_whitespace(id).unwrap())
        };
        assert!(!shows(cx, a) && !shows(cx, b));
        run(cx, &o, menus::ToggleRenderWhitespace);
        assert!(shows(cx, a) && shows(cx, b));
        let checked = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let state = o.shell.read(cx).menu_state(cx);
                state.checks.contains(&"menu::ToggleRenderWhitespace")
            })
        };
        assert!(checked(cx));
        // Written to the user's settings, which the next start reads.
        let file = act(cx, &o, |s, _, _| s.settings.user_file().to_path_buf());
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(json["editor"]["render_whitespace"], true);
        write(&o.proj(), "c.rs", "c \n");
        let c = open(cx, &o, "c.rs");
        assert!(shows(cx, c));
        assert_eq!(text(cx, &o), "c \n");
        run(cx, &o, menus::ToggleRenderWhitespace);
        assert!(!shows(cx, a) && !checked(cx));
    }
}
