//! What the window does for its terminals: opening a link, and the items of
//! the Terminal menu (`specs/071-terminal-links-find-split`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_terminal::{LinkTarget, command_bytes, is_executable, quote_path};
use coris_workspace::command::FileTarget;
use gpui_kit::base::input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Context, Div, Entity, InteractiveElement as _, Stateful, Window};

use crate::editor::DocId;
use crate::git_panel::unique_names;
use crate::menus::{
    ClearTerminal, KillTerminal, NewTerminalInFolder, RunActiveFile, RunSelectedText, SplitTerminal,
};
use crate::terminal_view::TerminalPane;
use crate::terminals::{FocusNextTerminal, FocusPreviousTerminal};
use crate::toast::{self, Toast};
use crate::{CenterTab, RightTab, Shell, dialog};

/// How often a new terminal is asked whether its shell is ready, how long a
/// shell that never says so is given, and when the text is given up (R12).
const ASK_EVERY: Duration = Duration::from_millis(50);
const SAYS_NOTHING: Duration = Duration::from_secs(1);
const GIVE_UP: Duration = Duration::from_secs(5);

/// The palette's "New Terminal in Folder: <folder>", then the folder's path.
const IN_FOLDER: &str = "terminal.in_folder\u{1f}";

impl Shell {
    pub(crate) fn open_link(
        &mut self,
        target: &LinkTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !target.still_there() {
            let gone = Toast::error("This is no longer on disk").detail(target.label());
            toast::show(gone, window, cx);
            return;
        }
        match target {
            LinkTarget::Web(address) => cx.open_url(address),
            LinkTarget::File { path, line, column } => {
                self.nav_sync(cx);
                let file = FileTarget {
                    path: path.clone(),
                    line: *line,
                    column: *column,
                };
                // What the editor refuses, it has told.
                let Ok(id) = self.open_file_at(&file, true, window, cx) else {
                    return;
                };
                if let Some(line) = line {
                    let column = column.unwrap_or(1).saturating_sub(1);
                    self.jump_to(id, line.saturating_sub(1), column, window, cx);
                }
            }
            LinkTarget::Folder(path) => {
                self.show_right(RightTab::Files, cx);
                self.files.update(cx, |files, cx| files.reveal(path, cx));
            }
        }
    }

    /// The handlers of the Terminal menu's items, each only while its item
    /// can act (contracts/commands.md).
    pub(crate) fn terminal_handlers(
        &self,
        el: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let has_workspace = !self.workspace.projects.is_empty();
        let active = self.terminals.active_tab().map(|t| t.pane.read(cx));
        let can_clear = active.is_some_and(|p| !p.terminal.modes().alt_screen);
        let has_terminal = active.is_some();
        let can_split = self.can_split_terminal(cx);
        let in_split = self.terminals.neighbour(true).is_some();
        let has_text = self.front(cx).text;
        let can_run = self.active_command(cx).is_some();
        // The palette has the focus the terminal had (FR-008).
        let find = self.palette.is_some().then(|| self.text_pane(cx)).flatten();
        el.when(can_split, |el| {
            el.on_action(
                cx.listener(|this, _: &SplitTerminal, window, cx| this.split_terminal(window, cx)),
            )
        })
        .when(in_split, |el| {
            el.on_action(cx.listener(|this, _: &FocusPreviousTerminal, window, cx| {
                this.focus_neighbour(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusNextTerminal, window, cx| {
                this.focus_neighbour(true, window, cx)
            }))
        })
        .when(has_workspace, |el| {
            el.on_action(
                cx.listener(|this, folder: &NewTerminalInFolder, window, cx| {
                    let project = this.workspace.projects.get(folder.index);
                    if let Some(root) = project.map(|p| p.root.clone()) {
                        this.new_terminal_in(root, window, cx);
                    }
                }),
            )
        })
        .when(can_clear, |el| {
            el.on_action(cx.listener(|this, _: &ClearTerminal, _, cx| {
                if let Some(tab) = this.terminals.active_tab() {
                    tab.pane.clone().update(cx, |pane, cx| pane.clear(cx));
                }
            }))
        })
        .when(has_terminal, |el| {
            el.on_action(cx.listener(|this, _: &KillTerminal, window, cx| {
                if let Some(id) = this.terminals.active {
                    this.request_close_terminal(id, window, cx);
                }
            }))
        })
        .when(has_text, |el| {
            el.on_action(cx.listener(|this, _: &RunSelectedText, window, cx| {
                this.run_selected_text(window, cx)
            }))
        })
        .when(can_run, |el| {
            el.on_action(
                cx.listener(|this, _: &RunActiveFile, window, cx| this.run_active_file(window, cx)),
            )
        })
        .when_some(find, |el, pane| {
            el.on_action(cx.listener(move |_, _: &input::Search, window, cx| {
                pane.update(cx, |pane, cx| pane.open_find(window, cx));
            }))
        })
    }

    /// The terminal, or the task's output, that the center shows.
    fn text_pane(&self, cx: &App) -> Option<Entity<TerminalPane>> {
        match self.center {
            CenterTab::Terminal => Some(self.terminals.active_tab()?.pane.clone()),
            CenterTab::TaskOutput(id) => Some(self.task_output(id)?.read(cx).pane().clone()),
            _ => None,
        }
    }

    /// The palette's "New Terminal in Folder", one for each folder.
    pub(crate) fn terminal_folder_commands(&self) -> Vec<(String, String)> {
        let projects = &self.workspace.projects;
        let names = unique_names(projects.iter().map(|p| p.name.as_str()));
        projects
            .iter()
            .zip(names)
            .map(|(p, name)| {
                (
                    format!("{IN_FOLDER}{}", p.root.display()),
                    format!("New Terminal in Folder: {name}"),
                )
            })
            .collect()
    }

    /// Runs one of [`Self::terminal_folder_commands`]; false when `id` is
    /// not one.
    pub(crate) fn run_terminal_folder_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(folder) = id.strip_prefix(IN_FOLDER) else {
            return false;
        };
        self.new_terminal_in(PathBuf::from(folder), window, cx);
        true
    }

    /// Run Selected Text: the selection of the file in front, else the line
    /// of the cursor.
    fn run_selected_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editors = self.editors.read(cx);
        let Some(doc) = self.active_doc().and_then(|id| editors.doc(id)) else {
            return;
        };
        let state = doc.state.read(cx);
        let (text, selected) = (state.value(), state.selected_range());
        let range = if selected.is_empty() {
            let start = text[..selected.start].rfind('\n').map_or(0, |at| at + 1);
            let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
            start..end
        } else {
            selected
        };
        let text = text[range].to_owned();
        self.type_command(text, true, window, cx);
    }

    /// The file in front as a command, when it may be run.
    fn active_command(&self, cx: &App) -> Option<String> {
        let path = self.active_path(cx)?;
        is_executable(&path).then(|| quote_path(&path)).flatten()
    }

    /// Run Active File: the folder's trust, then the save, then the file
    /// (R13).
    fn run_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(path)) = (self.active_doc(), self.active_path(cx)) else {
            return;
        };
        let projects = self.workspace.projects.iter().map(|p| &p.root);
        let folder = projects
            .chain(self.tasks.worktrees.keys())
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .cloned();
        if let Some(folder) = folder {
            let name = file_name(&path);
            self.when_trusted(
                &folder,
                |folder, confirm, window, cx| {
                    dialog::trust_file(folder, &name, confirm, window, cx)
                },
                Rc::new(move |this, window, cx| this.save_and_run(id, window, cx)),
                window,
                cx,
            );
        } else if self.state.is_trusted(&path).unwrap_or(false) {
            self.save_and_run(id, window, cx);
        } else {
            let shell = cx.entity().downgrade();
            dialog::run_outside_file(
                path.display().to_string(),
                Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| this.save_and_run(id, window, cx))
                        .ok();
                }),
                window,
                cx,
            );
        }
    }

    /// Runs the file of `id` as it is in the editor; not at all when it
    /// cannot be saved.
    fn save_and_run(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.editors.update(cx, |e, cx| e.check(id, window, cx));
        let editors = self.editors.read(cx);
        let Some(doc) = editors.doc(id) else { return };
        let path = doc.path.clone();
        if doc.notice.is_some() {
            let name = file_name(&path);
            let text = format!("{name} was not run: it changed or was deleted on disk");
            toast::show(Toast::error(text), window, cx);
            return;
        }
        // A save that fails is told by the editor.
        if editors.is_modified(id) && !self.editors.update(cx, |e, cx| e.save_reporting(id, cx)) {
            return;
        }
        if let Some(command) = quote_path(&path) {
            self.type_command(command, true, window, cx);
        }
    }

    /// Types `text` at a prompt for the user to run: Coris does not.
    pub(crate) fn type_at_prompt(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.type_command(text, false, window, cx);
    }

    /// Types `text` at the prompt of the active terminal, or of a new one
    /// when that one is not at its prompt: no program but a shell gets it
    /// (FR-013).
    fn type_command(
        &mut self,
        text: String,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if command_bytes(&text, false).is_empty() {
            return;
        }
        if let Some(tab) = self.terminals.active_tab()
            && tab.pane.read(cx).terminal.at_prompt()
        {
            let pane = tab.pane.clone();
            type_in(&pane.read(cx).terminal, &text, run);
            self.select_center(CenterTab::Terminal, cx);
            TerminalPane::focus_pane(&pane, window, cx);
            return;
        }
        let before = self.terminals.active;
        self.new_terminal(window, cx);
        // One that did not start was told.
        let opened = self.terminals.active_tab();
        let Some(pane) = opened
            .filter(|t| Some(t.id) != before)
            .map(|t| t.pane.downgrade())
        else {
            return;
        };
        cx.spawn_in(window, async move |_, cx| {
            let mut waited = Duration::ZERO;
            loop {
                cx.background_executor().timer(ASK_EVERY).await;
                waited += ASK_EVERY;
                let done = pane.update_in(cx, |pane, window, cx| {
                    let terminal = &pane.terminal;
                    // A shell asks for bracketed paste when it reads a line.
                    let ready = terminal.modes().bracketed_paste || waited >= SAYS_NOTHING;
                    if ready && terminal.at_prompt() {
                        type_in(terminal, &text, run);
                        return true;
                    }
                    let given_up = waited >= GIVE_UP || terminal.exit().is_some();
                    if given_up {
                        let what = if run { "run" } else { "typed" };
                        let text =
                            format!("Nothing was {what}: the new terminal is not at a prompt");
                        toast::show(Toast::error(text), window, cx);
                    }
                    given_up
                });
                // Closed meanwhile.
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }
}

/// Types `text` at a prompt, and Enter only to `run` it.
fn type_in(terminal: &coris_terminal::Terminal, text: &str, run: bool) {
    match run {
        true => terminal.run(text),
        false => terminal.paste(text),
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use gpui_kit::{
        AppContext as _, ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point,
        TestAppContext, VisualTestContext, point,
    };

    use super::*;
    use crate::CenterTab;
    use crate::edit_commands::tests::{act, can, open, press, run, select, text, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, present};
    use crate::terminal_view::TerminalPane;
    use crate::terminals::tests::{
        open_terminal, pane, screen_text, tab_count, use_program, wait_text, wait_until,
    };
    use coris_workspace::palette::Mode;

    /// A project of ten lines in `src/orders.rs`, and a terminal in it that
    /// ran `script`, which must print "done".
    fn printed(cx: &mut TestAppContext, script: &'static str) -> (Opened, Entity<TerminalPane>) {
        let o = open_proj(cx, |proj| {
            write(proj, "src/orders.rs", &"a line of it\n".repeat(10));
            write(proj, "script.sh", script);
        });
        use_program(cx, &o, "/bin/sh", &["script.sh"]);
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        wait_text(cx, &p, "done");
        cx.run_until_parked();
        (o, p)
    }

    /// The middle of the first character of `needle` on the screen.
    pub(crate) fn place(
        cx: &mut TestAppContext,
        p: &Entity<TerminalPane>,
        needle: &str,
    ) -> Point<Pixels> {
        cx.update(|cx| {
            let p = p.read(cx);
            let text = p.terminal.screen().text();
            let mut lines = text.lines().enumerate();
            let (row, col) = lines
                .find_map(|(row, line)| Some((row, line.find(needle)?)))
                .unwrap_or_else(|| panic!("no {needle:?} in\n{text}"));
            p.grid.origin
                + point(
                    p.cell.width * (col as f32 + 0.5),
                    p.cell.height * (row as f32 + 0.5),
                )
        })
    }

    fn held(cx: &mut TestAppContext) -> Modifiers {
        cx.update(|cx| Modifiers::secondary_key(cx))
    }

    fn mouse(cx: &TestAppContext, o: &Opened) -> VisualTestContext {
        VisualTestContext::from_window(o.window.into(), cx)
    }

    fn move_to(cx: &mut TestAppContext, o: &Opened, at: Point<Pixels>, held: Modifiers) {
        mouse(cx, o).simulate_mouse_move(at, None, held);
    }

    fn underlined(cx: &mut TestAppContext, o: &Opened) -> bool {
        present(cx, o.window, "terminal-link-0")
    }

    /// Lets `ms` pass, for look-ups that must not come.
    fn wait(cx: &mut TestAppContext, ms: u64) {
        for _ in 0..ms / 10 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(10));
        }
        cx.run_until_parked();
    }

    /// Holds the key over `needle`, waits for the link and clicks it.
    pub(crate) fn follow(
        cx: &mut TestAppContext,
        o: &Opened,
        p: &Entity<TerminalPane>,
        needle: &str,
    ) {
        let (at, held) = (place(cx, p, needle), held(cx));
        move_to(cx, o, at, held);
        wait_until(cx, "the underline", |cx| underlined(cx, o));
        mouse(cx, o).simulate_click(at, held);
        cx.run_until_parked();
    }

    /// The file in front, and its cursor's line and column from 0.
    pub(crate) fn in_front(cx: &mut TestAppContext, o: &Opened) -> Option<(String, u32, u32)> {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let CenterTab::File(id) = shell.center else {
                return None;
            };
            let doc = shell.editors.read(cx).doc(id)?;
            let at = doc.state.read(cx).cursor_position();
            let name = doc.path.file_name()?.to_string_lossy().into_owned();
            Some((name, at.line, at.character))
        })
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update_window(o.window.into(), |_, window, cx| toast::texts(window, cx))
            .unwrap()
    }

    #[gpui_kit::test]
    fn a_position_opens_with_the_key_and_not_without(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo 'src/orders.rs:4:3: x'; echo done; exec cat");
        let at = place(cx, &p, "src/");
        mouse(cx, &o).simulate_click(at, Modifiers::default());
        wait(cx, 150);
        assert!(!underlined(cx, &o));
        assert_eq!(in_front(cx, &o), None);
        assert_eq!(cx.update(|cx| p.read(cx).look_ups), 0, "no key, no disk");

        follow(cx, &o, &p, "orders");
        assert_eq!(in_front(cx, &o), Some(("orders.rs".into(), 3, 2)));
        assert_eq!(cx.update(|cx| p.read(cx).terminal.selected_text()), None);
        let tabs = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).editors.read(cx).docs().len())
        };
        assert_eq!(tabs(cx), 1);
        // The same file again, now named in full: no second tab, though the
        // shell reports its folder with symbolic links resolved.
        cx.update_window(o.window.into(), |_, window, cx| {
            o.shell.update(cx, |s, cx| s.show_terminal(window, cx))
        })
        .unwrap();
        follow(cx, &o, &p, "orders");
        assert_eq!(tabs(cx), 1);
    }

    #[gpui_kit::test]
    fn the_key_alone_shows_and_hides_the_link(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo src/orders.rs; echo none.rs; echo done; exec cat");
        let (at, key) = (place(cx, &p, "src/"), held(cx));
        move_to(cx, &o, at, Modifiers::default());
        wait(cx, 50);
        assert!(!underlined(cx, &o));
        mouse(cx, &o).simulate_modifiers_change(key);
        wait_until(cx, "the underline", |cx| underlined(cx, &o));
        mouse(cx, &o).simulate_modifiers_change(Modifiers::default());
        assert!(!underlined(cx, &o));
        let nothing = place(cx, &p, "none.rs");
        move_to(cx, &o, nothing, key);
        wait(cx, 200);
        assert!(!underlined(cx, &o), "a file that does not exist");
    }

    #[gpui_kit::test]
    fn a_release_beside_the_link_opens_nothing(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo src/orders.rs; echo done; exec cat");
        let (at, off, key) = (place(cx, &p, "src/"), place(cx, &p, "done"), held(cx));
        move_to(cx, &o, at, key);
        wait_until(cx, "the underline", |cx| underlined(cx, &o));
        mouse(cx, &o).simulate_mouse_down(at, MouseButton::Left, key);
        mouse(cx, &o).simulate_mouse_up(off, MouseButton::Left, key);
        assert_eq!(in_front(cx, &o), None);
    }

    /// The program gets no byte for the link, and every one elsewhere.
    #[gpui_kit::test]
    fn a_program_that_reads_the_mouse_does_not_see_the_link(cx: &mut TestAppContext) {
        let (o, p) = printed(
            cx,
            "printf '\\033[?1000h\\033[?1006h'; echo src/orders.rs; echo done; stty -echo; exec cat -v",
        );
        follow(cx, &o, &p, "src/");
        assert_eq!(in_front(cx, &o).map(|f| f.0), Some("orders.rs".into()));
        cx.update_window(o.window.into(), |_, window, cx| {
            o.shell.update(cx, |s, cx| s.show_terminal(window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        let (at, key) = (place(cx, &p, "done"), held(cx));
        mouse(cx, &o).simulate_click(at, key);
        cx.simulate_keystrokes(o.window.into(), "enter");
        wait_text(cx, &p, "^[[<");
        let text = cx.update(|cx| p.read(cx).terminal.screen().text());
        // A press and a release, both on the row of "done".
        assert_eq!(text.matches("^[[<").count(), 2, "{text}");
        assert_eq!(text.matches(";2").count(), 2, "{text}");
    }

    #[gpui_kit::test]
    fn text_that_changes_under_the_pointer_takes_the_link_away(cx: &mut TestAppContext) {
        let (o, p) = printed(
            cx,
            "echo src/orders.rs; echo done; read x; printf '\\033[Hanother text here\\r\\n'; exec cat",
        );
        let (at, key) = (place(cx, &p, "src/"), held(cx));
        move_to(cx, &o, at, key);
        wait_until(cx, "the underline", |cx| underlined(cx, &o));
        cx.simulate_keystrokes(o.window.into(), "enter");
        wait_text(cx, &p, "another text");
        cx.run_until_parked();
        assert!(!underlined(cx, &o));
        mouse(cx, &o).simulate_click(at, key);
        assert_eq!(in_front(cx, &o), None);
    }

    /// FR-004: output that runs past a still pointer reaches no disk.
    #[gpui_kit::test]
    fn running_output_is_not_looked_up(cx: &mut TestAppContext) {
        let (o, p) = printed(
            cx,
            "echo done; read x; i=0; while [ $i -lt 60 ]; do i=$((i+1)); echo a$i.rs; sleep 0.02; done; echo end; exec cat",
        );
        let (at, key) = (place(cx, &p, "done"), held(cx));
        cx.simulate_keystrokes(o.window.into(), "enter");
        wait_text(cx, &p, "a50.rs");
        move_to(cx, &o, at, key);
        let before = cx.update(|cx| p.read(cx).look_ups);
        wait_text(cx, &p, "end");
        let after = cx.update(|cx| p.read(cx).look_ups);
        assert!(after - before <= 1, "{before} then {after}");
    }

    #[gpui_kit::test]
    fn a_file_deleted_before_the_click_is_told(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo src/orders.rs; echo done; exec cat");
        let (at, key) = (place(cx, &p, "src/"), held(cx));
        move_to(cx, &o, at, key);
        wait_until(cx, "the underline", |cx| underlined(cx, &o));
        std::fs::remove_file(o.proj().join("src/orders.rs")).unwrap();
        mouse(cx, &o).simulate_click(at, key);
        assert_eq!(in_front(cx, &o), None);
        assert!(toasts(cx, &o).iter().any(|t| t.contains("no longer")));
    }

    #[gpui_kit::test]
    fn every_kind_of_file_opens_as_from_the_explorer(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "short.txt", "one\ntwo");
            write(proj, "big.txt", &"x".repeat(6 << 20));
            std::fs::write(proj.join("raw.bin"), [0u8, 1, 2, 0]).unwrap();
            std::fs::write(proj.join("a.png"), crate::image_view::tests::PNG).unwrap();
            write(proj.parent().unwrap(), "outside.txt", "out");
        });
        use_program(
            cx,
            &o,
            "/bin/sh",
            &[
                "-c",
                "printf 'short.txt:99:9\\nbig.txt\\nraw.bin\\na.png\\n../outside.txt\\ndone\\n'; exec cat",
            ],
        );
        open_terminal(cx, o.window);
        let p = pane(cx, &o);
        wait_text(cx, &p, "done");
        let back = |cx: &mut TestAppContext| {
            cx.update_window(o.window.into(), |_, window, cx| {
                o.shell.update(cx, |s, cx| s.show_terminal(window, cx))
            })
            .unwrap();
            cx.run_until_parked();
        };
        follow(cx, &o, &p, "short.txt");
        assert_eq!(
            in_front(cx, &o),
            Some(("short.txt".into(), 1, 3)),
            "held to the end"
        );
        back(cx);
        follow(cx, &o, &p, "../outside");
        assert_eq!(in_front(cx, &o).map(|f| f.0), Some("outside.txt".into()));
        back(cx);
        follow(cx, &o, &p, "a.png");
        assert_eq!(in_front(cx, &o).map(|f| f.0), Some("a.png".into()));
        for refused in ["big.txt", "raw.bin"] {
            back(cx);
            let before = toasts(cx, &o).len();
            follow(cx, &o, &p, refused);
            assert_eq!(in_front(cx, &o), None, "{refused}");
            assert_eq!(toasts(cx, &o).len(), before + 1, "{refused}");
        }
    }

    #[gpui_kit::test]
    fn folders_and_addresses_open_where_they_belong(cx: &mut TestAppContext) {
        let (o, p) = printed(
            cx,
            "echo src/; echo https://x.dev/a.; printf '\\033]8;;ftp://x.dev\\033\\\\src/orders.rs\\033]8;;\\033\\\\ marked\\n'; echo done; exec cat",
        );
        let (at, key) = (place(cx, &p, "orders.rs"), held(cx));
        move_to(cx, &o, at, key);
        wait(cx, 200);
        assert!(!underlined(cx, &o), "a marked link with a refused target");
        follow(cx, &o, &p, "https");
        assert_eq!(cx.opened_url().as_deref(), Some("https://x.dev/a"));
        follow(cx, &o, &p, "src/");
        let shown = cx.update(|cx| o.shell.read(cx).right);
        assert_eq!(shown, RightTab::Files);
        let selected = cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            files.selected().map(|s| s.1.to_path_buf())
        });
        assert_eq!(selected.as_deref(), Some(Path::new("src")));
    }

    #[gpui_kit::test]
    fn a_link_in_the_history_opens(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo src/orders.rs:2; seq 1 300; echo done; exec cat");
        cx.update(|cx| {
            p.update(cx, |p, cx| {
                p.terminal.scroll_to_top();
                cx.notify();
            })
        });
        cx.run_until_parked();
        follow(cx, &o, &p, "src/");
        assert_eq!(in_front(cx, &o), Some(("orders.rs".into(), 1, 0)));
    }

    #[gpui_kit::test]
    fn the_menu_starts_with_the_link_it_was_opened_on(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo src/orders.rs:2; echo done; exec cat");
        let right = |cx: &mut TestAppContext, needle: &str| {
            let at = place(cx, &p, needle);
            mouse(cx, &o).simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            mouse(cx, &o).simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            wait_until(cx, "the menu", |cx| present(cx, o.window, "terminal-menu"));
        };
        right(cx, "done");
        assert!(!present(cx, o.window, "terminal-menu-open-link"));
        cx.simulate_keystrokes(o.window.into(), "escape");
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
        right(cx, "src/");
        click(cx, o.window, "terminal-menu-copy-link");
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert!(copied.unwrap().ends_with("proj/src/orders.rs:2"));
        right(cx, "src/");
        click(cx, o.window, "terminal-menu-open-link");
        assert_eq!(in_front(cx, &o), Some(("orders.rs".into(), 1, 0)));
    }

    /// A project with `go.sh`, which may be executed and prints "it ran in
    /// <folder>", and a shell for every terminal that is opened.
    fn with_shell(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, |proj| {
            write(proj, "a.txt", "echo h''i\necho s''econd\n   \n");
            write(proj, "a.md", "echo h''i\n");
            script(proj, "go.sh", "#!/bin/sh\necho it r''an\n");
        });
        use_program(cx, &o, "/bin/sh", &["-i"]);
        o
    }

    fn script(dir: &Path, name: &str, text: &str) {
        write(dir, name, text);
        mode(&dir.join(name), 0o755);
    }

    fn mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Whether the Terminal tab shows and the active terminal has the focus.
    fn terminal_in_front(cx: &mut TestAppContext, o: &Opened) -> bool {
        let p = pane(cx, o);
        let front = cx.update(|cx| o.shell.read(cx).center == CenterTab::Terminal);
        front && act(cx, o, |_, w, cx| p.read(cx).focus.is_focused(w))
    }

    fn trust(cx: &mut TestAppContext, o: &Opened, folder: &Path) {
        cx.update(|cx| o.shell.read(cx).state.set_trusted(folder, true).unwrap());
    }

    /// `074` US6.2: the command stands at the prompt and did not run.
    #[gpui_kit::test]
    fn a_command_can_be_typed_for_the_user_to_run(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        for tabs in [1, 1] {
            act(cx, &o, |s, w, cx| {
                s.type_at_prompt("echo r''an".into(), w, cx)
            });
            let p = pane(cx, &o);
            wait_text(cx, &p, "echo r''an");
            wait(cx, 200);
            assert!(!screen_text(cx, &p).contains("\nran"));
            assert_eq!(tab_count(cx, &o), tabs);
            assert!(terminal_in_front(cx, &o));
        }
        press(cx, &o, "enter");
        let p = pane(cx, &o);
        wait_text(cx, &p, "\nran");
    }

    /// US4.4 and 4.5: the line of the cursor, then a selection of several
    /// lines, in one terminal.
    #[gpui_kit::test]
    fn the_line_or_the_selection_runs_at_the_prompt(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        open(cx, &o, "a.txt");
        run(cx, &o, RunSelectedText);
        assert_eq!(tab_count(cx, &o), 1, "a new terminal");
        assert!(terminal_in_front(cx, &o));
        let p = pane(cx, &o);
        wait_text(cx, &p, "\nhi");
        wait_until(cx, "the prompt", |cx| {
            cx.update(|cx| p.read(cx).terminal.at_prompt())
        });
        assert!(!screen_text(cx, &p).contains("second"));

        open(cx, &o, "a.txt");
        select(cx, &o, &[(0..23, false)]);
        run(cx, &o, RunSelectedText);
        // Not at the start of a line: a shell without bracketed paste (dash)
        // prints it right after its prompt.
        wait_text(cx, &p, "second");
        assert_eq!(screen_text(cx, &p).matches("\nhi").count(), 2);
        assert_eq!(tab_count(cx, &o), 1, "the same terminal");
        assert!(terminal_in_front(cx, &o));
    }

    #[gpui_kit::test]
    fn a_blank_line_runs_nothing(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        open(cx, &o, "a.txt");
        select(cx, &o, &[(24..24, false)]);
        run(cx, &o, RunSelectedText);
        assert_eq!(tab_count(cx, &o), 0);
        assert!(!terminal_shown(cx, &o));
    }

    fn terminal_shown(cx: &mut TestAppContext, o: &Opened) -> bool {
        cx.update(|cx| o.shell.read(cx).center == CenterTab::Terminal)
    }

    /// US4.5: no program but a shell at its prompt is typed into.
    #[gpui_kit::test]
    fn a_program_or_a_cli_receives_nothing(cx: &mut TestAppContext) {
        for cli in [false, true] {
            let o = with_shell(cx);
            if cli {
                // Started directly, as an agent's CLI is: here a shell, which
                // is no less a program of its own.
                let command = coris_terminal::SpawnCommand::default();
                act(cx, &o, |s, w, cx| {
                    s.open_terminal_with(command, w, cx);
                });
            } else {
                use_program(cx, &o, "/bin/sh", &["-c", "echo ready; exec cat"]);
                open_terminal(cx, o.window);
                let p = pane(cx, &o);
                wait_text(cx, &p, "ready");
                wait_until(cx, "cat", |cx| {
                    cx.update(|cx| !p.read(cx).terminal.at_prompt())
                });
                use_program(cx, &o, "/bin/sh", &["-i"]);
            }
            let first = pane(cx, &o);
            wait(cx, 200);
            let before = screen_text(cx, &first);
            open(cx, &o, "a.txt");
            run(cx, &o, RunSelectedText);
            assert_eq!(tab_count(cx, &o), 2, "cli: {cli}");
            let second = pane(cx, &o);
            wait_text(cx, &second, "\nhi");
            assert_eq!(screen_text(cx, &first), before, "cli: {cli}");
        }
    }

    /// F1: a start-up file that hands the terminal to another program.
    #[gpui_kit::test]
    fn a_new_shell_that_becomes_another_program_receives_nothing(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        use_program(cx, &o, "/bin/sh", &["-c", "exec cat"]);
        open(cx, &o, "a.txt");
        run(cx, &o, RunSelectedText);
        let p = pane(cx, &o);
        wait(cx, 300);
        for _ in 0..110 {
            cx.executor().advance_clock(ASK_EVERY);
            cx.run_until_parked();
        }
        wait(cx, 100);
        assert_eq!(screen_text(cx, &p).trim(), "");
        let told = toasts(cx, &o);
        assert!(
            told.iter().any(|t| t.contains("Nothing was run")),
            "{told:?}"
        );
    }

    /// US4.6 and 4.7: refused, then given; saved before it runs.
    #[gpui_kit::test]
    fn a_file_runs_after_the_folder_is_trusted_and_the_file_saved(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        open(cx, &o, "go.sh");
        select(cx, &o, &[(10..10, false)]);
        type_in(cx, &o, "echo e''dited\n");
        let saved = |o: &Opened| std::fs::read_to_string(o.proj().join("go.sh")).unwrap();
        run(cx, &o, RunActiveFile);
        assert!(present(cx, o.window, "dialog-confirm"));
        press(cx, &o, "escape");
        assert_eq!(tab_count(cx, &o), 0);
        assert!(!saved(&o).contains("dited"), "nothing is saved either");
        let trusted = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).state.is_trusted(&o.proj()).unwrap())
        };
        assert!(!trusted(cx));

        run(cx, &o, RunActiveFile);
        click(cx, o.window, "dialog-confirm");
        assert!(trusted(cx));
        assert!(saved(&o).contains("e''dited"));
        let p = pane(cx, &o);
        wait_text(cx, &p, "it ran");
        assert!(screen_text(cx, &p).contains("edited"));
        assert!(terminal_in_front(cx, &o));
        // Trusted now: no question.
        open(cx, &o, "go.sh");
        run(cx, &o, RunActiveFile);
        assert!(!present(cx, o.window, "dialog-confirm"));
        assert!(terminal_shown(cx, &o));
    }

    #[gpui_kit::test]
    fn trust_is_inherited_from_a_folder_above_and_by_a_worktree(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        let above = o.proj().parent().unwrap().to_path_buf();
        trust(cx, &o, &above);
        open(cx, &o, "go.sh");
        run(cx, &o, RunActiveFile);
        assert!(!present(cx, o.window, "dialog-confirm"));
        assert_eq!(tab_count(cx, &o), 1);

        let o = with_shell(cx);
        let proj = o.proj();
        trust(cx, &o, &proj);
        let tree = proj.parent().unwrap().join("tree");
        script(&tree, "go.sh", "#!/bin/sh\necho in the t''ree\n");
        act(cx, &o, |s, w, cx| {
            s.open_file(tree.join("go.sh"), w, cx);
            s.tasks.worktrees.insert(tree.clone(), proj.clone());
        });
        run(cx, &o, RunActiveFile);
        assert!(!present(cx, o.window, "dialog-confirm"));
        let p = pane(cx, &o);
        wait_text(cx, &p, "in the tree");
    }

    #[gpui_kit::test]
    fn a_file_outside_the_workspace_is_asked_about_each_time(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        let proj = o.proj();
        trust(cx, &o, &proj);
        let out = proj.parent().unwrap().join("out");
        script(&out, "x.sh", "#!/bin/sh\necho it r''an\n");
        for _ in 0..2 {
            act(cx, &o, |s, w, cx| s.open_file(out.join("x.sh"), w, cx));
            run(cx, &o, RunActiveFile);
            assert!(present(cx, o.window, "dialog-confirm"));
            click(cx, o.window, "dialog-confirm");
            let p = pane(cx, &o);
            wait_text(cx, &p, "it ran");
            for path in [&out, &out.join("x.sh")] {
                let trusted = cx.update(|cx| o.shell.read(cx).state.is_trusted(path).unwrap());
                assert!(!trusted, "no trust is saved");
            }
        }
    }

    #[gpui_kit::test]
    fn a_file_that_cannot_be_saved_is_not_run(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        let proj = o.proj();
        trust(cx, &o, &proj);
        // Changed on disk while it has edits here.
        open(cx, &o, "go.sh");
        type_in(cx, &o, "#");
        script(&proj, "go.sh", "#!/bin/sh\necho from outside\n");
        run(cx, &o, RunActiveFile);
        assert_eq!(tab_count(cx, &o), 0);
        assert!(toasts(cx, &o).iter().any(|t| t.contains("was not run")));
        assert!(text(cx, &o).starts_with("##"), "the edits are kept");

        // Its place on disk became one that cannot be written.
        script(&proj, "two.sh", "#!/bin/sh\necho two\n");
        open(cx, &o, "two.sh");
        type_in(cx, &o, "#");
        mode(&proj.join("two.sh"), 0o555);
        let before = toasts(cx, &o).len();
        run(cx, &o, RunActiveFile);
        assert_eq!(tab_count(cx, &o), 0);
        assert!(toasts(cx, &o).len() > before);
    }

    /// Every item in each situation of contracts/commands.md.
    #[gpui_kit::test]
    fn each_item_can_act_only_when_it_says_so(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        // New Terminal in Folder, Split, Clear, Kill, Run Selected Text, Run
        // Active File.
        let all = |cx: &mut TestAppContext| {
            [
                can(cx, &o, &NewTerminalInFolder { index: 0 }),
                can(cx, &o, &SplitTerminal),
                can(cx, &o, &ClearTerminal),
                can(cx, &o, &KillTerminal),
                can(cx, &o, &RunSelectedText),
                can(cx, &o, &RunActiveFile),
            ]
        };
        let (y, n) = (true, false);
        assert_eq!(all(cx), [y, n, n, n, n, n], "nothing open");
        open(cx, &o, "a.txt");
        assert_eq!(all(cx), [y, n, n, n, y, n], "a text");
        open(cx, &o, "go.sh");
        assert_eq!(all(cx), [y, n, n, n, y, y], "a script");
        let id = open(cx, &o, "a.md");
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.set_preview(id, true, cx));
        });
        assert_eq!(all(cx), [y, n, n, n, n, n], "rendered Markdown");
        open_terminal(cx, o.window);
        assert_eq!(all(cx), [y, y, y, y, n, n], "a terminal");
        open(cx, &o, "go.sh");
        assert_eq!(all(cx), [y, y, y, y, y, y], "a script before a terminal");
        use_program(
            cx,
            &o,
            "/bin/sh",
            &["-c", "printf '\\033[?1049hfull'; exec cat"],
        );
        act(cx, &o, |s, w, cx| s.new_terminal(w, cx));
        let p = pane(cx, &o);
        wait_text(cx, &p, "full");
        act(cx, &o, |_, _, cx| cx.notify());
        assert_eq!(all(cx), [y, y, n, y, n, n], "a full-screen program");
    }

    /// US4.2 and 4.3, with another tab in front.
    #[gpui_kit::test]
    fn clear_and_kill_act_on_the_active_terminal(cx: &mut TestAppContext) {
        let (o, p) = printed(cx, "echo done; exec cat");
        open(cx, &o, "script.sh");
        run(cx, &o, ClearTerminal);
        wait_until(cx, "the clear", |cx| !screen_text(cx, &p).contains("done"));
        run(cx, &o, KillTerminal);
        if present(cx, o.window, "dialog-confirm") {
            click(cx, o.window, "dialog-confirm");
        }
        assert_eq!(tab_count(cx, &o), 0);
    }

    /// US4.1, from the menu and from the palette.
    #[gpui_kit::test]
    fn a_new_terminal_starts_in_the_picked_folder(cx: &mut TestAppContext) {
        let o = with_shell(cx);
        let start = |cx: &mut TestAppContext| {
            let p = pane(cx, &o);
            cx.update(|cx| p.read(cx).terminal.start_folder().map(Path::to_path_buf))
        };
        run(cx, &o, NewTerminalInFolder { index: 0 });
        assert_eq!(start(cx).unwrap().canonicalize().unwrap(), o.proj());
        act(cx, &o, |s, w, cx| {
            s.open_quick_pick(Mode::Commands, ">Terminal: New Terminal in Folder", w, cx)
        });
        press(cx, &o, "enter");
        assert_eq!(tab_count(cx, &o), 1, "the picker is open");
        press(cx, &o, "enter");
        assert_eq!(tab_count(cx, &o), 2);
        assert_eq!(start(cx).unwrap().canonicalize().unwrap(), o.proj());
    }

    #[gpui_kit::test]
    fn find_from_the_palette_opens_the_bar_of_the_terminal(cx: &mut TestAppContext) {
        let (o, _) = printed(cx, "echo done; exec cat");
        act(cx, &o, |s, w, cx| {
            s.open_quick_pick(Mode::Commands, ">Edit: Find", w, cx)
        });
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "terminal-find"));
    }
}
