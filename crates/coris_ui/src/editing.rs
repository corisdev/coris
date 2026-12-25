//! What the shell does with open files (`specs/018-editor`): open, switch,
//! save, close with the Save changes dialog, and keep the layout.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_project::NewEntry;
use coris_project::diagram::is_diagram_file;
use coris_project::media::MediaKind;
use coris_settings::{AutoSave, EditorSettings};
use coris_workspace::command::FileTarget;
use coris_workspace::groups::Groups;
use coris_workspace::{Layout, OpenTab};
use gpui_kit::{App, Context, Focusable as _, KeyBinding, PathPromptOptions, Window, actions};

use crate::dialog::{self, SaveChanges};
use crate::editor::{DocId, Editors};
use crate::{CenterTab, Shell};

actions!(
    editor,
    [
        Save,
        CloseTab,
        ToggleWordWrap,
        ToggleMarkdownPreview,
        ToggleFileBlame,
        CopyRemoteUrl
    ]
);

pub const CONTEXT: &str = "Shell";

/// Cmd on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
pub(crate) const SAVE_KEY: &str = "cmd-s";
#[cfg(target_os = "macos")]
pub(crate) const CLOSE_KEY: &str = "cmd-w";
#[cfg(not(target_os = "macos"))]
pub(crate) const SAVE_KEY: &str = "ctrl-s";
#[cfg(not(target_os = "macos"))]
pub(crate) const CLOSE_KEY: &str = "ctrl-w";
#[cfg(target_os = "macos")]
const PREVIEW_KEY: &str = "cmd-shift-v";
#[cfg(not(target_os = "macos"))]
const PREVIEW_KEY: &str = "ctrl-shift-v";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(SAVE_KEY, Save, Some(CONTEXT)),
        KeyBinding::new(CLOSE_KEY, CloseTab, Some(CONTEXT)),
        KeyBinding::new("alt-z", ToggleWordWrap, Some(CONTEXT)),
        KeyBinding::new(PREVIEW_KEY, ToggleMarkdownPreview, Some(CONTEXT)),
    ]);
}

/// Runs once every changed buffer in question has been dealt with.
pub type Done = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

impl Shell {
    /// The editor settings that apply here: those of the first folder.
    pub(crate) fn editor_settings(&self) -> EditorSettings {
        self.settings
            .resolve(self.workspace.projects.first().map(|p| p.root.as_path()))
            .editor
    }

    /// The editor settings, and the text sizes of the terminals and the chat
    /// and the Claude Code it uses, which follow the same settings changes.
    pub(crate) fn sync_editor_settings(&mut self, cx: &mut Context<Self>) {
        let all = self
            .settings
            .resolve(self.workspace.projects.first().map(|p| p.root.as_path()));
        if all.appearance != self.appearance {
            self.appearance = all.appearance.clone();
            crate::apply_theme(&all.appearance, cx);
            if let Some(picker) = &self.theme_picker {
                picker.update(cx, |picker, _| picker.saved = all.appearance);
            }
        }
        let settings = all.editor;
        self.editors.update(cx, |e, _| {
            e.set_auto_save(settings.auto_save);
            e.set_word_wrap(settings.word_wrap);
            e.set_render_whitespace(settings.render_whitespace);
            e.set_font_size(f32::from(settings.font_size.px()));
        });
        let terminal = f32::from(all.terminal.font_size.px());
        for tab in &self.terminals.tabs {
            tab.pane
                .update(cx, |pane, cx| pane.set_font_size(terminal, cx));
        }
        self.task_outputs.set_font_size(terminal, cx);
        let chat = f32::from(all.chat.font_size.px());
        self.agents.update(cx, |a, cx| {
            a.set_chat_font_size(chat);
            a.set_installed_claude(all.chat.installed_claude_code);
            a.set_suggestions(all.chat.suggest_next, cx);
        });
        self.sync_draft_agent(cx);
    }

    /// View › Word Wrap (Alt Z): flips `editor.word_wrap` in the user's
    /// settings, like VS Code, and rewraps every open buffer.
    pub(crate) fn toggle_word_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wrap = !self.editor_settings().word_wrap;
        if self.write_editor_setting("word_wrap", "Word Wrap", wrap.into(), window, cx) {
            self.editors
                .update(cx, |e, cx| e.apply_word_wrap(window, cx));
        }
    }

    /// Writes `editor.<key>` in the user's settings and applies it; a failure
    /// shows a message that names `label`.
    fn write_editor_setting(
        &mut self,
        key: &str,
        label: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.write_user_setting(&format!("editor.{key}"), label, value, window, cx)
    }

    /// The same for any `key` of the user's settings.
    pub(crate) fn write_user_setting(
        &mut self,
        key: &str,
        label: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let written = self.settings.write(coris_settings::Scope::User, key, value);
        if let Err(error) = written {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save {label}: {error}")),
                window,
                cx,
            );
            return false;
        }
        self.apply_settings_change(cx);
        true
    }

    /// View › Render Whitespace: flips `editor.render_whitespace` as Word
    /// Wrap is, in every open buffer.
    pub(crate) fn toggle_render_whitespace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = !self.editor_settings().render_whitespace;
        let label = "Render Whitespace";
        if self.write_editor_setting("render_whitespace", label, show.into(), window, cx) {
            self.editors
                .update(cx, |e, cx| e.apply_render_whitespace(window, cx));
        }
    }

    /// File › Auto Save: off, or "After delay" when it is off.
    pub(crate) fn toggle_auto_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match self.editor_settings().auto_save {
            AutoSave::Off => "after_delay",
            _ => "off",
        };
        self.write_editor_setting("auto_save", "Auto Save", mode.into(), window, cx);
    }

    pub(crate) fn active_doc(&self) -> Option<DocId> {
        match self.center {
            CenterTab::File(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let file = FileTarget {
            path,
            line: None,
            column: None,
        };
        let _ = self.open_file_at(&file, true, window, cx);
    }

    /// Opens a file with the cursor where `file` says; one the editor
    /// refuses is shown and returned. Without `select` its tab opens behind
    /// what the center shows, and the focus stays (`058` US7.4).
    pub(crate) fn open_file_at(
        &mut self,
        file: &FileTarget,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<DocId, String> {
        let open = self.editors.read(cx).docs_of(&file.path);
        let opened = self
            .editors
            .update(cx, |editors, cx| editors.open(&file.path, window, cx));
        let mut id = opened.map_err(|e| {
            crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
            e.to_string()
        })?;
        if select {
            id = self.doc_here(id, &open, window, cx);
        }
        if let Some(line) = file.line {
            let column = file.column.unwrap_or(1).saturating_sub(1);
            self.editors.update(cx, |editors, cx| {
                editors.set_pending(id, line.saturating_sub(1), column, cx)
            });
        }
        if select {
            self.select_doc(id, window, cx);
        } else {
            self.sync_doc_watches(cx);
        }
        Ok(id)
    }

    /// Opened from outside the tab bars, a file shows in the focused group:
    /// its tab there, else a new tab of it beside the one in another group,
    /// so two groups can show one file (`011` US4). `open` lists the tabs
    /// the file had before; `id` is one of them, or a new tab.
    fn doc_here(
        &mut self,
        id: DocId,
        open: &[DocId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DocId {
        let here = self.groups.focused();
        if let Some(local) = open
            .iter()
            .copied()
            .find(|d| self.groups.owner(&CenterTab::File(*d)) == here)
        {
            return local;
        }
        if open.is_empty() {
            return id;
        }
        self.editors
            .update(cx, |editors, cx| editors.open_twin(id, window, cx))
            .unwrap_or(id)
    }

    /// Whether a file opens rendered: a Markdown file as
    /// `editor.markdown_preview` says, an SVG always, and a Mermaid file never
    /// (`079` US2.3).
    fn opens_drawn(&self, path: &Path) -> bool {
        MediaKind::of(path) == Some(MediaKind::Svg)
            || self.editor_settings().markdown_preview && !is_diagram_file(path)
    }

    /// Opens `path`; a Markdown file shows rendered when
    /// `editor.markdown_preview` is on, an SVG always (from the Explorer,
    /// Open file in Changes and links in a preview).
    pub(crate) fn open_file_preview(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.opens_drawn(&path);
        let file = FileTarget {
            path,
            line: None,
            column: None,
        };
        let Ok(id) = self.open_file_at(&file, true, window, cx) else {
            return;
        };
        // Opened to stay, unlike a search result (`010` US2).
        self.editors.update(cx, |e, cx| e.keep_open(id, cx));
        if shown {
            self.editors.update(cx, |e, cx| e.set_preview(id, true, cx));
        }
    }

    /// Ctrl Shift V: the active Markdown, SVG or Mermaid file between rendered and
    /// text.
    pub(crate) fn toggle_markdown_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc() else { return };
        let preview = self.editors.update(cx, |e, cx| {
            let on = e.doc(id).is_some_and(|d| d.preview);
            e.set_preview(id, !on, cx)
        });
        // Back to the text: the caret is where typing goes.
        if !preview {
            self.editors.update(cx, |e, cx| e.show(id, window, cx));
        }
        cx.notify();
    }

    pub(crate) fn select_doc(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.editors
            .update(cx, |editors, cx| editors.show(id, window, cx));
        self.select_center(CenterTab::File(id), cx);
        self.scroll_to_tab(CenterTab::File(id), cx);
        // The Explorer opens the folders down to the file and scrolls to it,
        // as VS Code's `explorer.autoReveal` (`043`).
        if let Some(path) = self.editors.read(cx).doc(id).map(|d| d.path.clone()) {
            self.files.update(cx, |files, cx| files.reveal(&path, cx));
        }
        self.sync_doc_watches(cx);
        self.save_layout(cx);
    }

    /// Watches the folders of the open files, so a change on disk is seen.
    pub(crate) fn sync_doc_watches(&mut self, cx: &mut Context<Self>) {
        let Some(watcher) = self.watcher.clone() else {
            return;
        };
        let wanted: std::collections::BTreeSet<PathBuf> =
            (self.editors.read(cx).watched_dirs().into_iter())
                .chain(self.peek_dirs())
                .collect();
        let mut watcher = watcher.borrow_mut();
        for dir in self.doc_watched.difference(&wanted) {
            watcher.unwatch_dir(dir);
        }
        for dir in wanted.difference(&self.doc_watched) {
            let _ = watcher.watch_dir(dir);
        }
        self.doc_watched = wanted;
    }

    pub(crate) fn save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_doc() {
            self.editors
                .update(cx, |editors, cx| editors.save_reporting(id, cx));
        }
    }

    /// File › Save All, with one message for what was not saved at once.
    pub(crate) fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.editors.read(cx).modified_files();
        let at_once = self.format_first(files, true, window, cx);
        let result = self
            .editors
            .update(cx, |e, cx| e.save_all(at_once.clone(), window, cx));
        self.tell_not_saved(result, window, cx);
        self.ask_about_formatter(at_once, true, window, cx);
    }

    /// File › Revert File: the text on disk; Undo brings the edits back.
    pub(crate) fn revert_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_doc() {
            self.write_waiting(Some(&[id]), cx);
            self.editors.update(cx, |e, cx| e.reload(id, window, cx));
        }
    }

    /// File › Save As…: asks where, starting at the file.
    pub(crate) fn save_as_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(path)) = (self.active_doc(), self.active_path(cx)) else {
            return;
        };
        let folder = path.parent().unwrap_or(&path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let rx = cx.prompt_for_new_path(folder, name.as_deref());
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(to))) = rx.await {
                this.update_in(cx, |this, window, cx| this.save_as(id, &to, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// The tab `id` becomes the file `to` (`068` R11).
    fn save_as(&mut self, id: DocId, to: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.write_waiting(Some(&[id]), cx);
        let Some(from) = self.editors.read(cx).doc(id).map(|d| d.path.clone()) else {
            return;
        };
        let closed = match self.editors.update(cx, |e, cx| e.save_as(id, to, cx)) {
            Ok(closed) => closed,
            Err(message) => {
                crate::toast::show(crate::toast::Toast::note(message), window, cx);
                return;
            }
        };
        let shown = self.editors.read(cx).doc(id).map(|d| d.path.clone());
        if shown.as_ref() == Some(&from) {
            return;
        }
        self.move_last_edit(&from, to);
        self.blame.docs.remove(&id);
        let front = self.active_doc();
        if front.is_some_and(|front| front == id || closed.contains(&front)) {
            self.select_doc(id, window, cx);
        } else {
            self.sync_doc_watches(cx);
            self.save_layout(cx);
        }
    }

    /// File › Open File…: each file picked in a tab, whether or not a folder
    /// holds it.
    pub(crate) fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                // The welcome screen has no tabs: the file's folder opens.
                if this.workspace.projects.is_empty() {
                    crate::commanding::open_files(paths, cx);
                    return;
                }
                for path in paths {
                    this.open_file(path, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// File › New File: the Explorer's row for one, in the folder of the
    /// file in front, else in the first folder.
    pub(crate) fn new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folders: Vec<&PathBuf> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| &p.root)
            .collect();
        let beside = self
            .active_path(cx)
            .and_then(|path| Some(path.parent()?.to_path_buf()))
            .filter(|dir| folders.iter().any(|root| dir.starts_with(root)));
        let Some(dir) = beside.or_else(|| folders.first().map(|root| root.to_path_buf())) else {
            return;
        };
        // Settings hides the sidebars.
        if self.center == CenterTab::Settings {
            self.select_center(self.live_tab(self.previous, cx), cx);
        }
        self.show_right(crate::RightTab::Files, cx);
        self.files.update(cx, |files, cx| {
            files.start_new_entry(NewEntry::File, Some(&dir), window, cx)
        });
    }

    /// Closes a tab without asking.
    pub(crate) fn close_doc(&mut self, id: DocId, cx: &mut Context<Self>) {
        self.write_waiting(Some(&[id]), cx);
        let was_active = self.center == CenterTab::File(id);
        // The tab beside it takes its place when the last one is gone too.
        let neighbour = {
            let docs = self.editors.read(cx).docs();
            let at = docs.iter().position(|d| d.id == id);
            at.and_then(|at| {
                docs.get(at + 1)
                    .or(at.checked_sub(1).and_then(|i| docs.get(i)))
            })
            .map(|d| CenterTab::File(d.id))
        };
        self.editors.update(cx, |editors, cx| editors.close(id, cx));
        (self.editor_menu).take_if(|menu| menu.of == CenterTab::File(id));
        if was_active {
            let back = match self.previous {
                CenterTab::File(other)
                    if other != id && self.editors.read(cx).doc(other).is_some() =>
                {
                    self.previous
                }
                CenterTab::File(_) => neighbour.unwrap_or_else(|| self.live_tab(self.previous, cx)),
                other => self.live_tab(other, cx),
            };
            self.center = back;
        }
        self.groups_follow(cx);
        self.sync_doc_watches(cx);
        self.save_layout(cx);
        cx.notify();
    }

    /// Gives focus back to the tab in front after one closed, so the next
    /// shortcut (another ⌘W) still reaches the shell.
    pub(crate) fn focus_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_doc() {
            Some(id) => self.editors.update(cx, |e, cx| e.show(id, window, cx)),
            None => window.focus(&self.focus, cx),
        }
    }

    /// A file or merge tab that no group shows can keep the keyboard focus,
    /// which leaves the shell's actions (⌘W) off the focus path and their
    /// menu items disabled: the shell takes the focus back.
    pub(crate) fn reclaim_hidden_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown: Vec<CenterTab> = (0..self.groups.groups().len().max(1))
            .map(|ix| self.group_active(ix))
            .collect();
        self.focus_beside_closed(window, cx);
        let hidden = |tab| !shown.contains(&tab);
        let held = self.editors.read(cx).docs().iter().any(|doc| {
            hidden(CenterTab::File(doc.id))
                && doc.state.read(cx).focus_handle(cx).is_focused(window)
        }) || self.merges.iter().any(|(id, merge)| {
            hidden(CenterTab::Merge(*id)) && merge.read(cx).has_focus(window, cx)
        });
        if held {
            window.focus(&self.focus, cx);
        }
        self.reclaim_lost_focus(window, cx);
    }

    /// A focused view that is no longer drawn (the composer of a session the
    /// chat left, a closed pane) leaves the keys with no shell context, so
    /// ⌘W and the other shell shortcuts do nothing until a click. When the
    /// focus is still on nothing drawn one render later, the shell takes it
    /// back; a view focused in this very render is drawn by then.
    fn reclaim_lost_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = window.focused(cx);
        if focused.as_ref().is_some_and(|h| h.is_rendered(window)) {
            self.lost_focus.take();
            return;
        }
        match (self.lost_focus.take(), focused) {
            (Some(seen), Some(now)) if seen == now => window.focus(&self.focus, cx),
            (_, None) => window.focus(&self.focus, cx),
            (_, now) => {
                self.lost_focus.set(now);
                cx.notify();
            }
        }
    }

    /// Closes a tab, asking first when it has unsaved changes and the
    /// setting says to ask.
    pub(crate) fn request_close(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.resolve_unsaved(
            vec![id],
            Rc::new(move |this, window, cx| {
                this.close_doc(id, cx);
                this.focus_center(window, cx);
            }),
            window,
            cx,
        );
    }

    /// Asks about each changed buffer among `ids` in turn, then runs `done`.
    /// Cancel at any step stops everything. With the confirmation setting
    /// off, the edits are dropped and `done` runs at once.
    pub(crate) fn resolve_unsaved(
        &mut self,
        ids: Vec<DocId>,
        done: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Saved already, but for the format (`075` R11).
        self.write_waiting(Some(&ids), cx);
        // A file still open in a tab that stays is not asked about; its
        // tabs that close are asked about once.
        let (next, twins) = {
            let editors = self.editors.read(cx);
            let next = ids.iter().copied().find(|id| {
                editors.is_modified(*id) && editors.twins(*id).iter().all(|t| ids.contains(t))
            });
            (next, next.map(|id| editors.twins(id)).unwrap_or_default())
        };
        let Some(id) = next.filter(|_| self.editor_settings().confirm_close_unsaved) else {
            done(self, window, cx);
            return;
        };
        let rest: Vec<DocId> = ids
            .into_iter()
            .filter(|other| *other != id && !twins.contains(other))
            .collect();
        let name = self.editors.read(cx).doc(id).map_or_else(String::new, |d| {
            d.path.file_name().map_or_else(
                || d.path.display().to_string(),
                |n| n.to_string_lossy().into(),
            )
        });
        let this = cx.entity().downgrade();
        let (save_rest, save_done) = (rest.clone(), done.clone());
        let save_this = this.clone();
        let on_save: dialog::Action = Rc::new(move |window, cx| {
            let (rest, done) = (save_rest.clone(), save_done.clone());
            save_this
                .update(cx, |shell, cx| {
                    let saved = shell
                        .editors
                        .update(cx, |editors, cx| editors.save_reporting(id, cx));
                    if saved {
                        shell.resolve_unsaved(rest, done, window, cx);
                    }
                })
                .ok();
        });
        let on_discard: dialog::Action = Rc::new(move |window, cx| {
            let (rest, done) = (rest.clone(), done.clone());
            this.update(cx, |shell, cx| {
                shell.resolve_unsaved(rest, done, window, cx);
            })
            .ok();
        });
        dialog::save_changes(
            SaveChanges {
                title: format!("Save changes to {name}?").into(),
                body: "You have unsaved edits in this tab. They are lost if you close it without \
                       saving."
                    .into(),
                save: "Save".into(),
                on_save,
                on_discard,
            },
            window,
            cx,
        );
    }

    /// The unsaved files of this window, one question each, in front of
    /// the other windows (Quit asks window by window, `036` FR-007).
    pub(crate) fn resolve_unsaved_in_front(
        &mut self,
        done: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_waiting(None, cx);
        let ids = self.editors.read(cx).modified_ids();
        if !ids.is_empty() && self.editor_settings().confirm_close_unsaved {
            window.activate_window();
        }
        self.resolve_unsaved(ids, done, window, cx);
    }

    /// What stops when this window goes.
    pub(crate) fn running(&self, cx: &App) -> dialog::Running {
        let agents = self.agents.read(cx);
        dialog::Running {
            agents: agents.live_count(),
            working: agents.running_titles().len(),
            tasks: agents.task_count(),
            terminals: self.busy_terminals(cx),
        }
    }

    /// Asks about this window's unsaved files, then its running sessions and
    /// busy terminals (one question for both), then an Untitled workspace,
    /// and runs `then` once all are confirmed (`036` US4.1). Cancel at any
    /// question stops.
    pub(crate) fn confirm_close(
        &mut self,
        then: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_waiting(None, cx);
        let ids = self.editors.read(cx).modified_ids();
        self.resolve_unsaved(
            ids,
            Rc::new(move |this, window, cx| {
                let running = this.running(cx);
                if running.is_empty() {
                    this.resolve_untitled(then.clone(), window, cx);
                    return;
                }
                let shell = cx.entity().downgrade();
                let then = then.clone();
                dialog::close_window(
                    running,
                    Rc::new(move |window, cx| {
                        let then = then.clone();
                        shell
                            .update(cx, |this, cx| this.resolve_untitled(then, window, cx))
                            .ok();
                    }),
                    window,
                    cx,
                );
            }),
            window,
            cx,
        );
    }

    /// Asks whether to save a workspace of several folders the user has not
    /// saved, and runs `then`, which closes or replaces it. Cancel, there or
    /// in the file picker, stops (`060` R6).
    pub(crate) fn resolve_untitled(
        &mut self,
        then: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workspace.is_unsaved() {
            then(self, window, cx);
            return;
        }
        let save_this = cx.entity().downgrade();
        let this = save_this.clone();
        let save_then = then.clone();
        dialog::save_changes(
            SaveChanges {
                title: "Save workspace configuration as a file?".into(),
                body: "Its layout and new agent activity are lost if you don\u{2019}t save. \
                       The folders themselves are not touched."
                    .into(),
                save: "Save".into(),
                on_save: Rc::new(move |window, cx| {
                    let then = save_then.clone();
                    save_this
                        .update(cx, |shell, cx| shell.save_as_dialog_then(then, window, cx))
                        .ok();
                }),
                on_discard: Rc::new(move |window, cx| {
                    let then = then.clone();
                    this.update(cx, |shell, cx| {
                        let old = shell.workspace.clone();
                        // It saves the layout and the sessions one last time.
                        then(shell, window, cx);
                        if shell.workspace.key() == old.key() {
                            // Closing: a late save finds no workspace.
                            shell.workspace = Default::default();
                        }
                        shell.forget_untitled(&old);
                    })
                    .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// Close Window: asks as above, then closes this window and no other.
    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close(
            Rc::new(|this, window, cx| {
                this.finish_close(cx);
                window.remove_window();
            }),
            window,
            cx,
        );
    }

    /// The window's close button: true when nothing is left to ask, so the
    /// window may close now; otherwise the questions are asked and the
    /// window closes by itself once they are answered.
    pub(crate) fn close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.write_waiting(None, cx);
        let unsaved = !self.editors.read(cx).modified_ids().is_empty()
            && self.editor_settings().confirm_close_unsaved;
        if !unsaved && self.running(cx).is_empty() && !self.workspace.is_unsaved() {
            self.finish_close(cx);
            return true;
        }
        self.close_window(window, cx);
        false
    }

    /// What closing this window leaves behind: its sessions saved and
    /// stopped, its layout saved, and, when it is the last window, the
    /// workspace to reopen at the next start (research R6 step 2).
    fn finish_close(&mut self, cx: &mut Context<Self>) {
        self.stop_agents(cx);
        self.save_layout(cx);
        self.save_last_window();
        if crate::windows::Windows::count(cx) == 1 {
            let open = crate::windows::Windows::open_windows(cx);
            let _ = self.state.save_open_windows(&open);
        }
    }

    /// The open files that live under `root`.
    pub(crate) fn docs_under(&self, root: &Path, cx: &Context<Self>) -> Vec<DocId> {
        self.editors
            .read(cx)
            .docs()
            .iter()
            .filter(|d| d.path.starts_with(root))
            .map(|d| d.id)
            .collect()
    }

    /// Records the open files in `layout`.
    pub(crate) fn save_open_tabs(&self, layout: &mut Layout, cx: &Context<Self>) {
        let editors: &Editors = self.editors.read(cx);
        layout.open_tabs.clear();
        layout.active_tab = None;
        for doc in editors.docs() {
            let Some(project) = self
                .workspace
                .projects
                .iter()
                .find(|p| doc.path.starts_with(&p.root))
            else {
                continue;
            };
            let Ok(rel) = doc.path.strip_prefix(&project.root) else {
                continue;
            };
            let tab = CenterTab::File(doc.id);
            if self.center == tab {
                layout.active_tab = Some(layout.open_tabs.len());
            }
            let group = self.groups.owner(&tab);
            layout.open_tabs.push(OpenTab {
                root: project.root.to_string_lossy().into_owned(),
                path: rel.to_path_buf(),
                line: editors.cursor_line(doc.id, cx),
                group,
                shown: self.group_active(group) == tab,
                pinned: doc.pinned,
                preview: doc.preview_tab,
            });
        }
        layout.groups = (self.groups.len() > 1).then(|| self.groups.layout());
    }

    /// Opens the files of a saved layout; what cannot be opened is skipped.
    pub(crate) fn restore_open_tabs(
        &mut self,
        layout: &Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ids = Vec::new();
        for tab in &layout.open_tabs {
            let path = Path::new(&tab.root).join(&tab.path);
            let shown = self.opens_drawn(&path);
            let id = self.editors.update(cx, |editors, cx| {
                let mut id = editors.open(&path, window, cx).ok()?;
                // Shown in two groups: the second tab is a twin.
                if ids.contains(&Some(id)) {
                    id = editors.open_twin(id, window, cx)?;
                }
                editors.set_pending_line(id, tab.line);
                editors.set_preview(id, shown, cx);
                if tab.pinned {
                    editors.set_pinned(id, true, cx);
                }
                if tab.preview {
                    editors.set_preview_tab(id);
                }
                Some(id)
            });
            ids.push(id);
        }
        self.groups = match &layout.groups {
            Some(saved) => Groups::restore(
                saved,
                ids.iter().zip(&layout.open_tabs).filter_map(|(id, tab)| {
                    id.map(|id| (CenterTab::File(id), tab.group, tab.shown))
                }),
            ),
            None => Groups::default(),
        };
        if let Some(Some(id)) = layout.active_tab.and_then(|i| ids.get(i).copied()) {
            self.select_doc(id, window, cx);
        } else {
            self.sync_doc_watches(cx);
        }
        self.groups_follow(cx);
    }
}

#[cfg(test)]
mod tests {
    use coris_settings::AutoSave;
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::edit_commands::tests::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{present, with};
    use crate::menus;

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |window, cx| crate::toast::texts(window, cx))
    }

    fn disk(o: &Opened, name: &str) -> String {
        std::fs::read_to_string(o.proj().join(name)).unwrap()
    }

    fn modified(cx: &mut TestAppContext, o: &Opened) -> usize {
        act(cx, o, |s, _, cx| s.editors.read(cx).modified_ids().len())
    }

    fn set_locked(path: &Path, locked: bool) {
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(locked);
        std::fs::set_permissions(path, perms).unwrap();
    }

    /// What the watcher does when the folder changed.
    fn look_at_disk(cx: &mut TestAppContext, o: &Opened) {
        let event = coris_project::FsEvent::DirChanged(o.proj());
        crate::tests::deliver(cx, o.window, &o.shell, event);
        with(cx, o.window, |_, _| {});
    }

    /// Runs Save As… and answers the dialog, which must open at `name`.
    fn save_as(cx: &mut TestAppContext, o: &Opened, to: Option<PathBuf>) {
        run(cx, o, menus::SaveAs);
        let folder = o.proj();
        cx.simulate_new_path_selection(move |dir| {
            assert_eq!(dir, folder);
            to
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// US3.1 to 3.3 and SC-006.
    #[gpui_kit::test]
    fn save_all_writes_all_but_what_changed_on_disk(cx: &mut TestAppContext) {
        let names = ["a.rs", "b.rs", "c.rs", "changed.rs", "gone.rs", "locked.rs"];
        let o = open_proj(cx, |p| names.iter().for_each(|n| write(p, n, "old\n")));
        assert!(!can(cx, &o, &menus::SaveAll));
        for name in names {
            open(cx, &o, name);
            type_in(cx, &o, "x");
        }
        // The second tab of a file is no second save.
        let a = open(cx, &o, "a.rs");
        act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| e.open_twin(a, w, cx));
        });
        // No notice shows yet for either.
        write(&o.proj(), "changed.rs", "agent wrote this\n");
        std::fs::remove_file(o.proj().join("gone.rs")).unwrap();
        set_locked(&o.proj().join("locked.rs"), true);
        run(cx, &o, menus::SaveAll);
        set_locked(&o.proj().join("locked.rs"), false);
        for name in ["a.rs", "b.rs", "c.rs"] {
            assert_eq!(disk(&o, name), "xold\n");
        }
        assert_eq!(disk(&o, "changed.rs"), "agent wrote this\n");
        assert!(!o.proj().join("gone.rs").exists());
        assert_eq!(disk(&o, "locked.rs"), "old\n");
        assert_eq!(modified(cx, &o), 3);
        let said = toasts(cx, &o);
        assert_eq!(said.len(), 1, "{said:?}");
        for name in ["changed.rs", "gone.rs", "locked.rs"] {
            assert!(said[0].contains(name), "{said:?}");
        }
        assert!(!said[0].contains("a.rs"));

        // "Keep mine" accepts the disk's version: it is saved now.
        let changed = open(cx, &o, "changed.rs");
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.keep_mine(changed, cx))
        });
        run(cx, &o, menus::SaveAll);
        assert_eq!(disk(&o, "changed.rs"), "xold\n");
        assert_eq!(disk(&o, "locked.rs"), "xold\n");
        assert_eq!(modified(cx, &o), 1);
    }

    /// US3.4.
    #[gpui_kit::test]
    fn save_as_makes_the_tab_the_new_file(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "\u{feff}a\r\nb\r\n"));
        let id = open(cx, &o, "a.rs");
        type_in(cx, &o, "x");
        let to = o.proj().join("b.py");
        save_as(cx, &o, Some(to.clone()));
        assert_eq!(disk(&o, "a.rs"), "\u{feff}a\r\nb\r\n");
        assert_eq!(disk(&o, "b.py"), "\u{feff}xa\r\nb\r\n");
        assert_eq!(
            act(cx, &o, |s, _, cx| (s.active_doc(), s.active_path(cx))),
            (Some(id), Some(to))
        );
        assert_eq!(modified(cx, &o), 0);
        // Its language is the new name's: Python has no block comment.
        assert!(!can(cx, &o, &menus::ToggleBlockComment));
        run(cx, &o, menus::ToggleLineComment);
        assert!(text(cx, &o).starts_with("# xa\n"));
        // Undo still knows the edits made before.
        run(cx, &o, gpui_kit::component::input::Undo);
        run(cx, &o, gpui_kit::component::input::Undo);
        assert_eq!(text(cx, &o), "a\nb\n");
        // The old file opens in a tab of its own.
        assert_ne!(open(cx, &o, "a.rs"), id);
    }

    /// US3.5 and 3.6.
    #[gpui_kit::test]
    fn save_as_over_an_open_file_or_failing_changes_nothing(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.rs", "a\n");
            write(p, "b.rs", "b\n");
        });
        let b = open(cx, &o, "b.rs");
        type_in(cx, &o, "y");
        let a = open(cx, &o, "a.rs");
        type_in(cx, &o, "x");
        let to = o.proj().join("b.rs");
        let missing = o.dir.path().join("missing/c.rs");
        let path = o.proj().join("a.rs");
        for (answer, said) in [
            (None, None),
            (Some(to.clone()), Some("b.rs is open with unsaved changes")),
            (Some(missing), Some("c.rs")),
        ] {
            let before = toasts(cx, &o).len();
            save_as(cx, &o, answer);
            let toasts = toasts(cx, &o);
            assert_eq!(toasts.len() - before, usize::from(said.is_some()));
            if let Some(said) = said {
                assert!(toasts.last().unwrap().contains(said), "{toasts:?}");
            }
            assert_eq!(text(cx, &o), "xa\n");
            assert_eq!(modified(cx, &o), 2);
            assert_eq!(
                act(cx, &o, |s, _, cx| s.active_path(cx)).as_ref(),
                Some(&path)
            );
        }
        assert_eq!(
            (disk(&o, "a.rs"), disk(&o, "b.rs")),
            ("a\n".into(), "b\n".into())
        );

        // Without edits the other tab closes and this one takes its place.
        act(cx, &o, |s, _, cx| {
            s.editors.update(cx, |e, cx| e.save(b, cx)).unwrap();
        });
        save_as(cx, &o, Some(to));
        assert_eq!(disk(&o, "b.rs"), "xa\n");
        act(cx, &o, |s, _, cx| {
            let editors = s.editors.read(cx);
            assert!(editors.doc(b).is_none());
            assert_eq!(editors.docs().len(), 1);
            assert_eq!(s.active_doc(), Some(a));
        });
    }

    #[gpui_kit::test]
    fn save_as_makes_a_read_only_file_editable(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\n"));
        open_read_only(cx, &o, "a.rs");
        assert!(!can(cx, &o, &menus::MoveLineDown));
        let to = o.proj().join("copy.rs");
        save_as(cx, &o, Some(to));
        assert!(can(cx, &o, &menus::MoveLineDown));
    }

    /// US3.7.
    #[gpui_kit::test]
    fn revert_shows_the_disk_and_undo_brings_the_edits_back(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\n"));
        let id = open(cx, &o, "a.rs");
        assert!(!can(cx, &o, &menus::RevertFile));
        type_in(cx, &o, "x");
        write(&o.proj(), "a.rs", "disk\n");
        look_at_disk(cx, &o);
        run(cx, &o, menus::RevertFile);
        assert_eq!(text(cx, &o), "disk\n");
        act(cx, &o, |s, _, cx| {
            let editors = s.editors.read(cx);
            assert!(!editors.is_modified(id));
            assert_eq!(editors.doc(id).unwrap().notice, None);
        });
        assert!(!can(cx, &o, &menus::RevertFile));
        run(cx, &o, gpui_kit::component::input::Undo);
        assert_eq!(text(cx, &o), "xa\n");

        std::fs::remove_file(o.proj().join("a.rs")).unwrap();
        look_at_disk(cx, &o);
        assert!(!can(cx, &o, &menus::RevertFile));
    }

    /// US3.8.
    #[gpui_kit::test]
    fn auto_save_turns_on_after_a_delay_and_off_from_either_mode(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let state = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                (
                    s.editor_settings().auto_save,
                    s.menu_state(cx).checks.contains(&"menu::ToggleAutoSave"),
                )
            })
        };
        assert_eq!(state(cx), (AutoSave::Off, false));
        run(cx, &o, menus::ToggleAutoSave);
        assert_eq!(state(cx), (AutoSave::AfterDelay, true));
        run(cx, &o, menus::ToggleAutoSave);
        assert_eq!(state(cx), (AutoSave::Off, false));
        act(cx, &o, |s, w, cx| {
            let mode = "on_focus_change".into();
            assert!(s.write_editor_setting("auto_save", "Auto Save", mode, w, cx));
        });
        assert_eq!(state(cx), (AutoSave::OnFocusChange, true));
        run(cx, &o, menus::ToggleAutoSave);
        assert_eq!(state(cx), (AutoSave::Off, false));
    }

    /// US3.9.
    #[gpui_kit::test]
    fn new_file_opens_the_explorers_row_beside_the_file(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "src/a.rs", "a\n"));
        for (front, made) in [(None, "new.rs"), (Some("src/a.rs"), "src/new.rs")] {
            if let Some(name) = front {
                open(cx, &o, name);
            }
            act(cx, &o, |s, _, cx| s.show_right(crate::RightTab::Search, cx));
            run(cx, &o, menus::NewFile);
            assert!(present(cx, o.window, "files-new-entry"));
            type_in(cx, &o, "new.rs");
            press(cx, &o, "enter");
            cx.run_until_parked();
            assert!(o.proj().join(made).is_file(), "{made}");
        }
    }

    /// US3.10.
    #[gpui_kit::test]
    fn open_file_opens_each_pick_and_no_folder(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\n"));
        let outside = o.dir.path().join("elsewhere/b.rs");
        write(o.dir.path(), "elsewhere/b.rs", "b\n");
        std::fs::write(o.proj().join("c.bin"), [0u8, 159, 146, 150, 0]).unwrap();
        let roots = |cx: &mut TestAppContext| act(cx, &o, |s, _, _| s.workspace.projects.len());
        let before = roots(cx);
        let picks = vec![
            o.proj().join("a.rs"),
            o.proj().join("c.bin"),
            outside.clone(),
        ];
        run(cx, &o, menus::OpenFile);
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.files && options.multiple && !options.directories);
            Some(picks)
        });
        cx.run_until_parked();
        assert_eq!(act(cx, &o, |s, _, cx| s.active_path(cx)), Some(outside));
        let docs = act(cx, &o, |s, _, cx| s.editors.read(cx).docs().len());
        assert_eq!(docs, 2, "the binary is refused");
        assert_eq!(toasts(cx, &o).len(), 1);
        assert_eq!(roots(cx), before);
        // Cancelled: nothing.
        run(cx, &o, menus::OpenFile);
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert_eq!(toasts(cx, &o).len(), 1);
    }
}
