//! What the shell does with open files (`specs/018-editor`): open, switch,
//! save, close with the Save changes dialog, and keep the layout.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_project::media::MediaKind;
use coris_settings::EditorSettings;
use coris_workspace::command::FileTarget;
use coris_workspace::groups::Groups;
use coris_workspace::{Layout, OpenTab};
use gpui_kit::{App, Context, Focusable as _, KeyBinding, Window, actions};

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
        let settings = all.editor;
        self.editors.update(cx, |e, _| {
            e.set_auto_save(settings.auto_save);
            e.set_word_wrap(settings.word_wrap);
            e.set_font_size(f32::from(settings.font_size.px()));
        });
        let terminal = f32::from(all.terminal.font_size.px());
        for tab in &self.terminals.tabs {
            tab.pane
                .update(cx, |pane, cx| pane.set_font_size(terminal, cx));
        }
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
        let written = self.settings.write(
            coris_settings::Scope::User,
            "editor.word_wrap",
            serde_json::Value::Bool(wrap),
        );
        if let Err(error) = written {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save Word Wrap: {error}")),
                window,
                cx,
            );
            return;
        }
        self.apply_settings_change(cx);
        self.editors
            .update(cx, |e, cx| e.apply_word_wrap(window, cx));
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

    /// Opens `path`; a Markdown file shows rendered when
    /// `editor.markdown_preview` is on, an SVG always (from the Explorer,
    /// Open file in Changes and links in a preview).
    pub(crate) fn open_file_preview(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let svg = MediaKind::of(&path) == Some(MediaKind::Svg);
        self.open_file(path, window, cx);
        let preview = svg || self.editor_settings().markdown_preview;
        if let Some(id) = self.active_doc().filter(|_| preview) {
            self.editors.update(cx, |e, cx| e.set_preview(id, true, cx));
        }
    }

    /// Ctrl Shift V: the active Markdown or SVG file between rendered and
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
            self.editors.read(cx).watched_dirs().into_iter().collect();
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

    /// Closes a tab without asking.
    pub(crate) fn close_doc(&mut self, id: DocId, cx: &mut Context<Self>) {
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
    pub(crate) fn reclaim_hidden_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let shown: Vec<CenterTab> = (0..self.groups.groups().len().max(1))
            .map(|ix| self.group_active(ix))
            .collect();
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
        let ids = self.editors.read(cx).modified_ids();
        if !ids.is_empty() && self.editor_settings().confirm_close_unsaved {
            window.activate_window();
        }
        self.resolve_unsaved(ids, done, window, cx);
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
        let ids = self.editors.read(cx).modified_ids();
        self.resolve_unsaved(
            ids,
            Rc::new(move |this, window, cx| {
                let agents = this.agents.read(cx).live_count();
                let terminals = this.busy_terminals(cx);
                if agents == 0 && terminals == 0 {
                    this.resolve_untitled(then.clone(), window, cx);
                    return;
                }
                let shell = cx.entity().downgrade();
                let then = then.clone();
                dialog::close_window(
                    agents,
                    terminals,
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
        let unsaved = !self.editors.read(cx).modified_ids().is_empty()
            && self.editor_settings().confirm_close_unsaved;
        if !unsaved
            && self.agents.read(cx).live_count() == 0
            && self.busy_terminals(cx) == 0
            && !self.workspace.is_unsaved()
        {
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
        let preview = self.editor_settings().markdown_preview;
        for tab in &layout.open_tabs {
            let path = Path::new(&tab.root).join(&tab.path);
            let id = self.editors.update(cx, |editors, cx| {
                let mut id = editors.open(&path, window, cx).ok()?;
                // Shown in two groups: the second tab is a twin.
                if ids.contains(&Some(id)) {
                    id = editors.open_twin(id, window, cx)?;
                }
                editors.set_pending_line(id, tab.line);
                let svg = MediaKind::of(&path) == Some(MediaKind::Svg);
                editors.set_preview(id, preview || svg, cx);
                if tab.pinned {
                    editors.set_pinned(id, true, cx);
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
