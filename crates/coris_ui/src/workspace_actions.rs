//! What the shell does with the workspace: open, add and remove folders,
//! save, and remember the layout (`specs/001-app-shell`).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_git::GitError;
use coris_project::FsEvent;
use coris_workspace::{
    Layout, LayoutTab, ProjectId, WORKSPACE_FILE_EXTENSION, Workspace, WorkspaceError, WorkspaceKey,
};
use gpui_kit::{Context, PathPromptOptions, SharedString, Window};

use crate::dialog;
use crate::editing::Done;
use crate::git_panel::unique_names;
use crate::startup::{self, open_path};
use crate::{CenterTab, RightTab, Shell};

fn tab_to_layout(tab: RightTab) -> LayoutTab {
    match tab {
        RightTab::Files => LayoutTab::Files,
        RightTab::Changes => LayoutTab::Changes,
        // The list of references is not saved.
        RightTab::Search | RightTab::References => LayoutTab::Search,
        RightTab::Tasks => LayoutTab::Tasks,
        RightTab::Tests => LayoutTab::Tests,
        RightTab::Timeline => LayoutTab::Timeline,
    }
}

fn tab_from_layout(tab: LayoutTab) -> RightTab {
    match tab {
        LayoutTab::Files => RightTab::Files,
        LayoutTab::Changes => RightTab::Changes,
        LayoutTab::Search => RightTab::Search,
        LayoutTab::Tasks => RightTab::Tasks,
        LayoutTab::Tests => RightTab::Tests,
        LayoutTab::Timeline => RightTab::Timeline,
    }
}

impl Shell {
    /// Adds `folder` to the workspace, or says why it cannot be.
    pub(crate) fn add_folder(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.try_add_folder(folder, window, cx) {
            Ok(()) => {}
            Err(WorkspaceError::DuplicateFolder(path)) => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into(),
                );
                crate::toast::show(
                    crate::toast::Toast::note(format!("{name} is already in this workspace")),
                    window,
                    cx,
                );
            }
            Err(e) => crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx),
        }
    }

    /// Adds `folder` to the workspace.
    pub(crate) fn try_add_folder(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), WorkspaceError> {
        // What a folder opened alone has now goes with the window too, should
        // this make it an Untitled workspace.
        let old = self.workspace.key();
        if self.workspace.file.is_none() {
            self.save_layout(cx);
            self.flush_sessions(cx);
        }
        let id = self.workspace.add_folder(folder)?;
        if let Some(project) = self.workspace.projects.iter().find(|p| p.id == id)
            && project.available
        {
            self.settings.add_project(&project.root);
        }
        self.keep_folders(old, window, cx);
        self.sync_files(window, cx);
        Ok(())
    }

    /// Writes a change of the folders to the workspace's file; several
    /// folders without one become an Untitled workspace, which starts with
    /// what is kept for `old`, the workspace until now (`060`).
    fn keep_folders(
        &mut self,
        old: Option<WorkspaceKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = if self.workspace.file.is_some() {
            self.workspace
                .write_folders()
                .map_err(|e| e.to_string())
                // The recent list says how many folders there are.
                .and_then(|()| startup::touch_recent(&self.state, &self.workspace))
        } else if self.workspace.is_unsaved() {
            self.become_untitled(old, cx)
        } else {
            Ok(())
        };
        if let Err(e) = kept {
            let text = format!("Could not save the workspace: {e}");
            crate::toast::show(crate::toast::Toast::error(text), window, cx);
        }
    }

    fn become_untitled(
        &mut self,
        old: Option<WorkspaceKey>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.workspace
            .make_untitled(&self.untitled_dir)
            .map_err(|e| e.to_string())?;
        self.settings
            .set_workspace(self.workspace.file.clone(), self.workspace.settings.clone());
        match (old, self.workspace.key()) {
            (Some(old), Some(new)) => self.state.copy_workspace(&old, &new).map_err(|e| {
                self.agents.update(cx, |a, cx| a.save_anew(cx));
                e.to_string()
            }),
            _ => Ok(()),
        }
    }

    /// Removes a folder after asking about its changed files.
    pub(crate) fn request_remove_folder(
        &mut self,
        id: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let docs = self
            .workspace
            .projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| self.docs_under(&p.root, cx))
            .unwrap_or_default();
        self.resolve_unsaved(
            docs.clone(),
            Rc::new(move |this, window, cx| {
                for doc in &docs {
                    this.close_doc(*doc, cx);
                }
                this.remove_folder(id, window, cx);
            }),
            window,
            cx,
        );
    }

    pub(crate) fn remove_folder(
        &mut self,
        id: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = self.workspace.remove_folder(id) {
            self.settings.remove_project(&project.root);
            self.general.forget_missing(&self.workspace);
            self.keep_folders(None, window, cx);
            self.sync_files(window, cx);
        }
    }

    /// Saves the workspace to `path` (`.coris-workspace` is added when the
    /// name has no extension); false when it could not be written. What is
    /// kept for an Untitled workspace moves to the new file (`060`).
    pub(crate) fn save_workspace_as(
        &mut self,
        mut path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if path.extension().is_none() {
            path.set_extension(WORKSPACE_FILE_EXTENSION);
        }
        let untitled = self.workspace.untitled.then(|| self.workspace.clone());
        self.flush_sessions(cx);
        let old_key = self.workspace.key();
        match self.workspace.save_as(&path) {
            Ok(()) => {
                if let Some(old) = untitled.filter(|_| !self.workspace.untitled) {
                    self.leave_untitled(&old, window, cx);
                } else if self.workspace.key() != old_key {
                    self.agents.update(cx, |a, cx| a.save_anew(cx));
                }
                self.settings
                    .set_workspace(self.workspace.file.clone(), self.workspace.settings.clone());
                let _ = startup::touch_recent(&self.state, &self.workspace);
                crate::windows::Windows::announce(cx.entity_id(), &self.workspace, cx);
                self.save_layout(cx);
                // The Explorer names the workspace.
                self.sync_files(window, cx);
                true
            }
            Err(e) => {
                crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
                false
            }
        }
    }

    /// Moves what is kept for the Untitled workspace `old` to the file it
    /// was saved as, and deletes its own.
    fn leave_untitled(&mut self, old: &Workspace, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(old_key), Some(new_key)) = (old.key(), self.workspace.key()) else {
            return;
        };
        match self.state.copy_workspace(&old_key, &new_key) {
            Ok(()) => self.forget_untitled(old),
            Err(e) => {
                self.agents.update(cx, |a, cx| a.save_anew(cx));
                crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx)
            }
        }
    }

    /// Deletes the file of an Untitled workspace and what is kept for it.
    pub(crate) fn forget_untitled(&mut self, workspace: &Workspace) {
        if !workspace.untitled {
            return;
        }
        if let Some(key) = workspace.key() {
            let _ = self.state.forget_workspace(&key);
        }
        if let Some(file) = &workspace.file {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Replaces the open workspace by `workspace`, after saving the layout.
    pub(crate) fn open_workspace(
        &mut self,
        workspace: Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_layout(cx);
        self.write_waiting(None, cx);
        self.editors.update(cx, |editors, cx| editors.close_all(cx));
        self.center = CenterTab::Chat;
        self.previous = CenterTab::Chat;
        self.groups = Default::default();
        self.task_outputs = Default::default();
        self.results_tabs.clear();
        self.nav.clear();
        self.replacing = Default::default();
        self.waiting = None;
        self.rename = None;
        self.reset_references(cx);
        // The sessions are saved under the old workspace's key, before it goes.
        self.stop_agents(cx);
        self.agents.update(cx, |agents, _| agents.forget_sessions());
        let old = std::mem::replace(&mut self.workspace, workspace);
        startup::adopt(&mut self.settings, &self.state, &old, &self.workspace);
        self.lsp_forget_switches(cx);
        self.lsp_read_expanded();
        self.general.forget_missing(&self.workspace);
        self.files.update(cx, |files, _| files.clear());
        self.sync_files(window, cx);
        // Sessions first: the saved split names them.
        self.restore_sessions(window, cx);
        self.apply_saved_layout(window, cx);
        self.sync_settings_watches();
        self.sync_editor_settings(cx);
    }

    fn sync_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::windows::Windows::announce(cx.entity_id(), &self.workspace, cx);
        let (workspace, settings) = (&self.workspace, &self.settings);
        self.files
            .update(cx, |files, cx| files.sync(workspace, settings, cx));
        self.sync_settings_watches();
        self.sync_search(cx);
        self.sync_tasks(cx);
        self.sync_git(window, cx);
        cx.notify();
    }

    /// Writes the layout of the open workspace to the state database.
    pub(crate) fn save_layout(&self, cx: &Context<Self>) {
        let Some(key) = self.workspace.key() else {
            return;
        };
        let mut layout: Layout = self
            .state
            .load_layout(&key)
            .ok()
            .flatten()
            .unwrap_or_default();
        layout.right_tab = tab_to_layout(self.right);
        self.files.read(cx).save_into(&mut layout);
        self.save_open_tabs(&mut layout, cx);
        self.save_split(&mut layout, cx);
        layout.collapsed_sessions = self.collapsed_sessions.iter().cloned().collect();
        self.save_tasks(&mut layout);
        layout.timeline_filter = self.timeline.model.filter();
        layout.blame = self.blame.gutter;
        layout.sessions_width = Some(self.sessions_width);
        layout.right_width = Some(self.right_width);
        layout.problems_height = Some(self.problems_height);
        layout.window = self.placement.clone();
        let _ = self.state.save_layout(&key, &layout);
    }

    /// Remembers where this window is for a window with no placement of
    /// its own, such as the welcome screen's (`044`).
    pub(crate) fn save_last_window(&self) {
        if let Some(placement) = &self.placement {
            let _ = self.state.save_last_window(placement);
        }
    }

    /// Applies the layout saved for the open workspace, if there is one.
    pub(crate) fn apply_saved_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.split = None;
        self.sessions_width = coris_workspace::SESSIONS_PANEL.default;
        self.right_width = coris_workspace::RIGHT_PANEL.default;
        self.problems_height = coris_workspace::PROBLEMS_PANEL.default;
        self.blame.gutter = false;
        let Some(key) = self.workspace.key() else {
            return;
        };
        let Ok(Some(layout)) = self.state.load_layout(&key) else {
            return;
        };
        self.right = tab_from_layout(layout.right_tab);
        if self.right == RightTab::Tests {
            self.want_all_tests(cx);
        }
        self.files
            .update(cx, |files, cx| files.restore(&layout, cx));
        self.restore_open_tabs(&layout, window, cx);
        self.restore_split(&layout, cx);
        self.collapsed_sessions = layout.collapsed_sessions.iter().cloned().collect();
        self.restore_tasks(&layout);
        self.timeline.model.set_filter(layout.timeline_filter);
        self.blame.gutter = layout.blame;
        self.sessions_width = coris_workspace::SESSIONS_PANEL.restore(layout.sessions_width);
        self.right_width = coris_workspace::RIGHT_PANEL.restore(layout.right_width);
        self.problems_height = coris_workspace::PROBLEMS_PANEL.restore(layout.problems_height);
        cx.notify();
    }

    /// A settings file may have changed: reload what is in `dir`.
    pub(crate) fn reload_settings_in(&mut self, event: &FsEvent, cx: &mut Context<Self>) {
        let FsEvent::DirChanged(dir) = event else {
            return;
        };
        let files: Vec<PathBuf> = self
            .settings
            .watched_files()
            .into_iter()
            .filter(|file| file.parent() == Some(dir.as_path()))
            .collect();
        let mut changed = false;
        for file in files {
            changed |= self.settings.reload(&file);
        }
        if self.keymap_file().parent() == Some(dir.as_path()) {
            self.reload_keymap(cx);
        }
        // A `.coris` folder may have appeared.
        let appeared = self.sync_settings_watches();
        for dir in appeared {
            for file in self.settings.watched_files() {
                if file.parent() == Some(dir.as_path()) {
                    changed |= self.settings.reload(&file);
                }
            }
        }
        if changed {
            self.apply_settings_change(cx);
        }
        cx.notify();
    }

    /// Applies the settings again where they are read: Files, search and the
    /// editor; after a change on disk or on the General page.
    pub(crate) fn apply_settings_change(&mut self, cx: &mut Context<Self>) {
        let settings = &self.settings;
        self.files
            .update(cx, |files, cx| files.apply_settings(settings, cx));
        self.sync_search(cx);
        self.sync_editor_settings(cx);
        self.graph_apply_settings(cx);
        self.refresh_policies(cx);
        // A ready pre-release goes when Stable would not offer it (`045`).
        let channel = self
            .settings
            .resolve_at(coris_settings::Scope::User)
            .updates
            .channel;
        if let Some(updates) = crate::update_model::UpdateModel::global(cx) {
            updates.update(cx, |m, cx| m.channel_changed(channel, cx));
        }
        cx.notify();
    }

    // The pickers: each hands its result to a method above.

    /// Several folders can be picked at once; each is added (`037`).
    pub(crate) fn pick_folder_to_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_directory(true, window, cx, |this, path, window, cx| {
            this.add_folder(path, window, cx)
        });
    }

    pub(crate) fn open_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_directory(false, window, cx, |this, path, window, cx| {
            this.open_path_or_notify(&path, window, cx)
        });
    }

    pub(crate) fn open_workspace_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| {
                    this.open_path_or_notify(&path, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    pub(crate) fn save_as_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_dialog_then(Rc::new(|_, _, _| {}), window, cx);
    }

    /// Save Workspace As…, then `then` once the file is written.
    pub(crate) fn save_as_dialog_then(
        &mut self,
        then: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self
            .workspace
            .file
            .as_deref()
            // Not in Coris's own folder.
            .filter(|_| !self.workspace.untitled)
            .and_then(Path::parent)
            .or_else(|| {
                self.workspace
                    .projects
                    .first()
                    .and_then(|p| p.root.parent())
            })
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        let name = format!("{}.{WORKSPACE_FILE_EXTENSION}", self.workspace.name());
        let rx = cx.prompt_for_new_path(&start, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                this.update_in(cx, |this, window, cx| {
                    if this.save_workspace_as(path, window, cx) {
                        then(this, window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Runs `then` on each folder picked.
    pub(crate) fn pick_directory(
        &mut self,
        multiple: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: fn(&mut Shell, PathBuf, &mut Window, &mut Context<Shell>),
    ) {
        let picked = crate::folder_dialog::pick(multiple, self.state.clone(), Some(window), cx);
        cx.spawn_in(window, async move |this, cx| {
            let paths = picked.await;
            this.update_in(cx, |this, window, cx| {
                for path in paths {
                    then(this, path, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Clone repository, after the URL: asks where to clone it (`009` R6).
    pub(crate) fn clone_dialog(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = coris_git::repo_name_from_url(&url) else {
            return;
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Clone here".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(parent) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| {
                    this.clone_into(url, parent.join(&name), window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Clones `url` into `dest` off the foreground, then opens it; a
    /// failure is shown and the welcome screen stays. One clone at a time.
    pub(crate) fn clone_into(
        &mut self,
        url: String,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.welcome.cloning.is_some() {
            return;
        }
        let name: SharedString = dest
            .file_name()
            .map_or_else(|| url.clone(), |n| n.to_string_lossy().into_owned())
            .into();
        self.welcome.cloning = Some(name.clone());
        cx.notify();
        let task = cx.background_executor().spawn({
            let dest = dest.clone();
            async move { coris_git::clone_repository(Path::new("git"), &url, &dest) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.welcome.cloning = None;
                cx.notify();
                match result {
                    Ok(()) => this.open_path_or_notify(&dest, window, cx),
                    Err(e) => {
                        let message = match e {
                            GitError::GitMissing => {
                                "Install git and make sure it is on PATH, then try again."
                            }
                            GitError::DestinationExists(_) => {
                                "Choose another folder, or empty this one, then try again."
                            }
                            _ => {
                                "Git stopped with the output below. Fix the cause, then try again."
                            }
                        };
                        crate::dialog::failure(
                            crate::dialog::Failure {
                                title: format!("Could not clone {name}").into(),
                                message: message.into(),
                                details: e.to_string().into(),
                                next: None,
                            },
                            window,
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens a folder or a workspace file in place of the current workspace.
    pub(crate) fn open_path_or_notify(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opened = open_path(path, &self.untitled_dir);
        // A workspace is shown by one window only: it is brought forward
        // rather than opened again (`036` FR-004).
        if let Ok(workspace) = &opened
            && let Some(key) = workspace.key()
        {
            if self.workspace.key().as_ref() == Some(&key) {
                return;
            }
            if crate::windows::Windows::bring_forward(&key, Some(cx.entity_id()), cx) {
                return;
            }
        }
        self.replace_workspace(opened, Rc::new(|_, _, _| {}), window, cx);
    }

    /// Opens `opened` in place of the current workspace after the questions
    /// about unsaved files and running sessions, then runs `then`.
    pub(crate) fn replace_workspace(
        &mut self,
        opened: Result<Workspace, String>,
        then: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let docs = self.editors.read(cx).docs().iter().map(|d| d.id).collect();
        self.resolve_unsaved(
            docs,
            Rc::new(move |this, window, cx| match opened.clone() {
                Ok(workspace) => this.confirm_agents_then_open(workspace, then.clone(), window, cx),
                Err(message) => crate::toast::show(crate::toast::Toast::error(message), window, cx),
            }),
            window,
            cx,
        );
    }

    /// Running sessions stop with their workspace: asks once first, as
    /// quitting does (`027` US5.6); then about an Untitled workspace.
    fn confirm_agents_then_open(
        &mut self,
        workspace: Workspace,
        then: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The terminals stay open.
        let running = crate::dialog::Running {
            terminals: 0,
            ..self.running(cx)
        };
        let name = workspace.name();
        let open: Done = Rc::new(move |this, window, cx| {
            this.open_workspace(workspace.clone(), window, cx);
            then(this, window, cx);
        });
        if running.is_empty() {
            self.resolve_untitled(open, window, cx);
            return;
        }
        let shell = cx.entity().downgrade();
        crate::dialog::open_with_agents(
            &name,
            running,
            Rc::new(move |window, cx| {
                let open = open.clone();
                shell
                    .update(cx, |this, cx| this.resolve_untitled(open, window, cx))
                    .ok();
            }),
            window,
            cx,
        );
    }

    /// The Explorer's Open to the Side: the file in the next editor group,
    /// or in a new one on the right.
    pub(crate) fn open_to_side(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_preview(path, window, cx);
        if let Some(id) = self.active_doc() {
            self.move_tab_to_other_group(CenterTab::File(id), window, cx);
        }
    }

    /// Reveal in Finder / Open Containing Folder, off the UI thread; a
    /// failure is reported.
    pub(crate) fn reveal_in_os(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx
            .background_executor()
            .spawn(async move { coris_project::reveal(&path) });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(e) = task.await {
                cx.update(|window, cx| {
                    crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Find in Folder…: the Search tab, "files to include" naming the
    /// folder `rel` of the workspace folder `id` (`055` US1).
    pub(crate) fn find_in_folder(
        &mut self,
        id: ProjectId,
        rel: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let projects = &self.workspace.projects;
        let names = unique_names(projects.iter().map(|p| p.name.as_str()));
        let Some(name) = projects
            .iter()
            .zip(&names)
            .find(|(p, _)| p.id == id)
            .map(|(_, n)| n)
        else {
            return;
        };
        // The same names, and the same rule for more than one folder, as
        // the search's (`sync_search`).
        let many = projects.iter().filter(|p| p.available).count() > 1;
        let folder = many.then_some(name.as_str());
        let text = coris_project::search::folder_include(folder, rel);
        self.search
            .update(cx, |search, cx| search.set_include(&text, window, cx));
        self.select_right(RightTab::Search, cx);
        self.focus_search(window, cx);
    }

    /// Asks before the Explorer's Delete moves an entry to the Trash.
    pub(crate) fn request_delete_entry(
        &mut self,
        root: PathBuf,
        rel: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = rel
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let what = if root.join(&rel).is_dir() {
            "folder"
        } else {
            "file"
        };
        let handle = cx.entity().downgrade();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("Delete {what}?").into(),
                names: vec![name.into()],
                consequence: "will be moved to the Trash.".into(),
                confirm: "Move to Trash".into(),
                on_confirm: Rc::new(move |window, cx| {
                    handle
                        .update(cx, |this, cx| this.delete_entry(&root, &rel, window, cx))
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// Moves an entry to the Trash. Its tabs without unsaved changes close;
    /// a tab with changes stays open, so nothing typed is lost.
    pub(crate) fn delete_entry(
        &mut self,
        root: &Path,
        rel: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = coris_project::trash_entry(root, rel) {
            crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
            return;
        }
        let abs = root.join(rel);
        let closing: Vec<_> = {
            let editors = self.editors.read(cx);
            self.docs_under(&abs, cx)
                .into_iter()
                .filter(|id| !editors.is_modified(*id))
                .collect()
        };
        for id in closing {
            self.close_doc(id, cx);
        }
        let parent = abs
            .parent()
            .map_or_else(|| root.to_path_buf(), Path::to_path_buf);
        self.on_fs_event(FsEvent::DirChanged(parent), window, cx);
    }

    /// An entry was renamed in the Explorer: the tabs of what it held follow
    /// it to the new path.
    pub(crate) fn entry_renamed(
        &mut self,
        from: &Path,
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editors
            .update(cx, |editors, cx| editors.retarget(from, to, cx));
        self.move_last_edit(from, to);
        self.sync_doc_watches(cx);
        self.save_layout(cx);
        if let Some(parent) = to.parent() {
            self.editors
                .update(cx, |editors, cx| editors.on_dir_changed(parent, window, cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use coris_project::FsEvent;
    use coris_workspace::Workspace;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::*;
    use crate::files::tests::{open_proj, right_click, write};
    use crate::git_panel::tests::{click, present, with};
    use crate::startup::Boot;
    use crate::tests::open_boot;
    use crate::theme;

    fn folder(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::create_dir_all(path.join("src")).unwrap();
        path
    }

    fn with_shell<R>(
        cx: &mut TestAppContext,
        o: &crate::files::tests::Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let shell = o.shell.clone();
        let out = cx
            .update_window(o.window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        out
    }

    fn names(cx: &mut TestAppContext, o: &crate::files::tests::Opened) -> Vec<String> {
        let shell = o.shell.clone();
        cx.update(|cx| shell.read(cx).files.read(cx).root_names())
    }

    #[gpui_kit::test]
    fn adding_a_folder_shows_a_second_root_and_a_duplicate_is_refused(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "a.txt", ""));
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        assert_eq!(names(cx, &o), ["proj", "other"]);
        assert!(present(cx, o.window, "files-root-other"));
        // The same folder, spelled another way.
        let again = o.dir.path().join("other/../other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(again.clone(), w, cx));
        assert_eq!(names(cx, &o), ["proj", "other"]);
        cx.update(|cx| assert_eq!(o.shell.read(cx).workspace.projects.len(), 2));
    }

    /// The picker takes several folders and adds each (`037`).
    #[gpui_kit::test]
    fn several_folders_picked_at_once_are_all_added(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let (one, two) = (folder(o.dir.path(), "one"), folder(o.dir.path(), "two"));
        with_shell(cx, &o, |s, w, cx| s.pick_folder_to_add(w, cx));
        let picked = vec![one.clone(), two.clone()];
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.multiple && options.directories);
            Some(picked)
        });
        cx.run_until_parked();
        assert_eq!(names(cx, &o), ["proj", "one", "two"]);
        // The next dialog starts beside them (`067`).
        let start = cx.update(|cx| o.shell.read(cx).state.folder_dialog_start());
        assert_eq!(start.as_deref(), one.parent());
    }

    #[gpui_kit::test]
    fn removing_a_folder_hides_its_root_and_keeps_it_on_disk(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        let id = cx.update(|cx| o.shell.read(cx).workspace.projects[1].id);
        with_shell(cx, &o, |s, w, cx| s.remove_folder(id, w, cx));
        assert_eq!(names(cx, &o), ["proj"]);
        assert!(!present(cx, o.window, "files-root-other"));
        assert!(other.is_dir());
    }

    #[gpui_kit::test]
    fn a_workspace_file_with_a_missing_folder_shows_it_unavailable(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        folder(dir.path(), "here");
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "gone" }, { "path": "here" }] }"#,
        )
        .unwrap();
        let boot = Boot::for_test(
            Workspace::open_file(&file).unwrap(),
            &dir.path().join("user"),
        );
        let (window, _) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        assert!(present(cx, window, "files-root-gone"));
        // The language server is not shown on a folder's row (`037`).
        assert!(!present(cx, window, "lsp-here"));
    }

    #[gpui_kit::test]
    fn remove_folder_in_the_explorer_menu_removes_it_when_there_are_two(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        right_click(cx, o.window, "files-root-proj");
        click(cx, o.window, "files-menu-remove-folder");
        assert_eq!(names(cx, &o), ["proj"], "the last folder stays");
        assert!(
            present(cx, o.window, "files-context-menu"),
            "a disabled item does nothing"
        );
        click(cx, o.window, "files-context-menu-backdrop");
        assert!(!present(cx, o.window, "files-context-menu"));
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        right_click(cx, o.window, "files-root-other");
        click(cx, o.window, "files-menu-remove-folder");
        assert_eq!(names(cx, &o), ["proj"]);
        assert!(
            !present(cx, o.window, "files-context-menu"),
            "the menu closes"
        );
    }

    #[gpui_kit::test]
    fn opening_another_folder_replaces_the_workspace(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| {
            s.open_path_or_notify(&other.clone(), w, cx)
        });
        assert_eq!(names(cx, &o), ["other"]);
        assert!(!present(cx, o.window, "files-root-proj"));
        assert!(present(cx, o.window, "files-row-other-src"));
    }

    #[gpui_kit::test]
    fn saving_writes_a_workspace_file_that_opens_with_the_same_folders(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        let file = o.dir.path().join("two");
        with_shell(cx, &o, |s, w, cx| s.save_workspace_as(file.clone(), w, cx));
        let saved = o.dir.path().join("two.coris-workspace");
        let back = Workspace::open_file(&saved).unwrap();
        let roots: Vec<_> = back.projects.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(roots, ["proj", "other"]);
        // It is now the workspace's file, and the first in the recent list.
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            assert_eq!(shell.workspace.name(), "two");
            assert_eq!(shell.state.recent(5).unwrap()[0].name, "two");
        });
    }

    #[gpui_kit::test]
    fn the_layout_comes_back_when_the_workspace_is_opened_again(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "src/routes/orders.rs", "");
            write(proj, "src/main.rs", "");
            write(proj, "Cargo.toml", "");
        });
        click(cx, o.window, "files-row-proj-src");
        click(cx, o.window, "files-row-proj-src/routes");
        click(cx, o.window, "files-row-proj-src/routes/orders.rs");
        click(cx, o.window, "right-tab-Changes");

        let proj = o.proj();
        with_shell(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        cx.update(|cx| assert_eq!(o.shell.read(cx).right, crate::RightTab::Changes));
        click(cx, o.window, "right-tab-Files");
        assert!(present(cx, o.window, "files-row-proj-src/routes/orders.rs"));
        assert!(present(cx, o.window, "files-row-proj-src/main.rs"));
        cx.update(|cx| {
            let files = o.shell.read(cx).files.read(cx);
            assert_eq!(
                files.selected(),
                Some((proj.as_path(), Path::new("src/routes/orders.rs")))
            );
        });

        // A directory that is gone is dropped; the rest is restored.
        std::fs::remove_dir_all(o.proj().join("src/routes")).unwrap();
        let proj = o.proj();
        with_shell(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        assert!(present(cx, o.window, "files-row-proj-src/main.rs"));
        assert!(!present(cx, o.window, "files-row-proj-src/routes"));

        // A folder closed in the Explorer opens closed.
        click(cx, o.window, "files-root-proj");
        assert!(!present(cx, o.window, "files-row-proj-src"));
        with_shell(cx, &o, |s, w, cx| {
            s.open_workspace(Workspace::single(proj.clone()), w, cx)
        });
        assert!(present(cx, o.window, "files-root-proj"));
        assert!(!present(cx, o.window, "files-row-proj-src"));
    }

    /// A file opened from anywhere opens the Explorer's folders down to it
    /// and selects it (`043`).
    #[gpui_kit::test]
    fn opening_a_file_reveals_it_in_the_explorer(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "src/routes/orders.rs", "");
            write(proj, "docs/a.md", "");
        });
        assert!(!present(
            cx,
            o.window,
            "files-row-proj-src/routes/orders.rs"
        ));
        let path = o.proj().join("src/routes/orders.rs");
        with_shell(cx, &o, |s, w, cx| s.open_file(path.clone(), w, cx));
        assert!(present(cx, o.window, "files-row-proj-src/routes/orders.rs"));
        assert!(
            !present(cx, o.window, "files-row-proj-docs/a.md"),
            "untouched"
        );
        let proj = o.proj();
        cx.update(|cx| {
            assert_eq!(
                o.shell.read(cx).files.read(cx).selected(),
                Some((proj.as_path(), Path::new("src/routes/orders.rs")))
            )
        });
    }

    #[gpui_kit::test]
    fn a_folder_overrides_the_user_setting_for_itself_only(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (proj, other) = (folder(dir.path(), "proj"), folder(dir.path(), "other"));
        write(
            &dir.path().join("user"),
            "settings.json",
            r#"{ "files": { "hide_ignored": true } }"#,
        );
        write(
            &proj,
            ".coris/settings.json",
            r#"{ "files": { "hide_ignored": false } }"#,
        );
        let mut workspace = Workspace::single(proj.clone());
        workspace.add_folder(other).unwrap();
        let boot = Boot::for_test(workspace, &dir.path().join("user"));
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let roots = cx.update(|cx| {
            let shell = shell.read(cx);
            [0, 1].map(|ix| shell.workspace.projects[ix].root.clone())
        });
        let shows_ignored = |cx: &mut TestAppContext, ix: usize| {
            cx.update(|cx| {
                !shell
                    .read(cx)
                    .settings
                    .resolve(Some(&roots[ix]))
                    .files
                    .hide_ignored
            })
        };
        assert!(shows_ignored(cx, 0));
        assert!(!shows_ignored(cx, 1));

        // A syntax error keeps the last valid values and shows the banner.
        let coris_dir = std::fs::canonicalize(&proj).unwrap().join(".coris");
        write(
            &proj,
            ".coris/settings.json",
            "{ \"files\": { \"hide_ignored\": : true } }",
        );
        let event = FsEvent::DirChanged(coris_dir.clone());
        crate::tests::deliver(cx, window, &shell, event);
        assert!(present(cx, window, "banner-settings"));
        assert!(shows_ignored(cx, 0));

        // Fixing it applies the new value and removes the banner.
        write(
            &proj,
            ".coris/settings.json",
            r#"{ "files": { "hide_ignored": true } }"#,
        );
        let event = FsEvent::DirChanged(coris_dir);
        crate::tests::deliver(cx, window, &shell, event);
        assert!(!present(cx, window, "banner-settings"));
        assert!(!shows_ignored(cx, 0));
        with(cx, window, |_, _| {});
    }

    /// FR-008, SC-005: opening a repository reads it and runs nothing from it,
    /// not its hooks, nor the program its config names to watch the files.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn opening_a_repository_runs_nothing_from_it(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;

        let marker = tempfile::tempdir().unwrap();
        let ran = marker.path().join("ran");
        let o = open_proj(cx, |proj| {
            let git = std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(proj)
                .status();
            assert!(git.is_ok_and(|s| s.success()), "git init");
            let script = format!("#!/bin/sh\necho ran >> {}\n", ran.display());
            let mut programs = vec![proj.join(".git/fsmonitor-hook")];
            for hook in [
                "post-checkout",
                "post-merge",
                "pre-commit",
                "post-index-change",
            ] {
                programs.push(proj.join(".git/hooks").join(hook));
            }
            for program in programs {
                std::fs::create_dir_all(program.parent().unwrap()).unwrap();
                std::fs::write(&program, &script).unwrap();
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let config = proj.join(".git/config");
            let mut text = std::fs::read_to_string(&config).unwrap();
            text.push_str(&format!(
                "[core]\n\tfsmonitor = {}\n",
                proj.join(".git/fsmonitor-hook").display()
            ));
            std::fs::write(config, text).unwrap();
            write(
                proj,
                ".coris/settings.json",
                r#"{ "lsp": { "enabled": true } }"#,
            );
            write(proj, "new.rs", "");
        });
        // The status was read: the untracked file has its letter.
        cx.update(|cx| assert!(o.shell.read(cx).files.read(cx).letter_count("proj") >= 1));
        assert!(!ran.exists(), "something from the repository was run");
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .status();
        assert!(status.is_ok_and(|s| s.success()), "git {args:?}");
    }

    /// 004 Part B: the Changes tab lists the repositories of the workspace's
    /// folders, asks before git first writes in an untrusted folder (FR-019)
    /// and follows changes on disk (FR-010).
    #[gpui_kit::test]
    fn the_changes_tab_shows_real_repositories_and_asks_before_the_first_write(
        cx: &mut TestAppContext,
    ) {
        let o = open_proj(cx, |proj| {
            git(proj, &["init", "-q"]);
            write(proj, "new.rs", "fn main() {}\n");
        });
        let plain = folder(o.dir.path(), "plain");
        with_shell(cx, &o, |s, w, cx| s.add_folder(plain.clone(), w, cx));
        click(cx, o.window, "right-tab-Changes");
        assert!(present(cx, o.window, "repo-proj"));
        assert!(!present(cx, o.window, "repo-plain"), "not a repository");
        // A repository with changes starts open.
        assert!(present(cx, o.window, "file-proj-changes-new.rs"));

        click(cx, o.window, "stage-proj-new.rs");
        assert!(present(cx, o.window, "dialog"), "asks first");
        click(cx, o.window, "dialog-cancel");
        assert!(present(cx, o.window, "file-proj-changes-new.rs"));
        let proj = o.proj();
        let trusted = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj).unwrap())
        };
        assert!(!trusted(cx));

        click(cx, o.window, "stage-proj-new.rs");
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "file-proj-staged-new.rs"));
        assert!(trusted(cx), "saved in the user's data");

        // The folder is trusted now: no second question.
        click(cx, o.window, "unstage-proj-new.rs");
        assert!(!present(cx, o.window, "dialog"));
        assert!(present(cx, o.window, "file-proj-changes-new.rs"));

        write(&proj, "other.rs", "");
        with_shell(cx, &o, |s, w, cx| {
            s.on_fs_event(FsEvent::DirChanged(proj.clone()), w, cx)
        });
        assert!(present(cx, o.window, "file-proj-changes-other.rs"));

        // Removing the folder removes its block.
        let id = cx.update(|cx| o.shell.read(cx).workspace.projects[0].id);
        with_shell(cx, &o, |s, w, cx| s.remove_folder(id, w, cx));
        assert!(!present(cx, o.window, "repo-proj"));
    }

    fn json(file: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    /// A window over `ws.coris-workspace`, which lists `proj`.
    fn open_file(cx: &mut TestAppContext) -> (crate::files::tests::Opened, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        folder(dir.path(), "proj");
        let file = dir.path().join("ws.coris-workspace");
        std::fs::write(&file, r#"{ "folders": [{ "path": "proj" }], "x": 1 }"#).unwrap();
        let user = dir.path().join("user");
        let boot = Boot::for_test(Workspace::open_file(&file).unwrap(), &user);
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        (crate::files::tests::Opened { window, shell, dir }, file)
    }

    #[gpui_kit::test]
    fn a_saved_workspaces_file_follows_its_folders(cx: &mut TestAppContext) {
        let (o, file) = open_file(cx);
        let paths = |file: &Path| -> Vec<String> {
            json(file)["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["path"].as_str().unwrap().to_owned())
                .collect()
        };
        // Settings writes the same file.
        with_shell(cx, &o, |s, _, _| {
            let key = "files.hide_ignored";
            s.settings
                .write(coris_settings::Scope::Workspace, key, false.into())
                .unwrap()
        });
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        assert_eq!(paths(&file), ["proj", "other"]);
        // The recent list counts them too.
        let counted = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).state.recent(1).unwrap()[0].folder_count)
        };
        assert_eq!(counted(cx), 2);
        let id = cx.update(|cx| o.shell.read(cx).workspace.projects[0].id);
        with_shell(cx, &o, |s, w, cx| s.remove_folder(id, w, cx));
        assert_eq!(paths(&file), ["other"]);
        assert_eq!(counted(cx), 1);
        assert_eq!(json(&file)["settings"]["files"]["hide_ignored"], false);
        assert_eq!(json(&file)["x"], 1);

        // The same folder again writes nothing.
        let before = std::fs::read_to_string(&file).unwrap() + "\n";
        std::fs::write(&file, &before).unwrap();
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }

    #[gpui_kit::test]
    fn a_workspace_file_that_cannot_be_written_is_reported(cx: &mut TestAppContext) {
        let (o, file) = open_file(cx);
        std::fs::write(&file, "{ broken").unwrap();
        let other = folder(o.dir.path(), "other");
        with_shell(cx, &o, |s, w, cx| s.add_folder(other.clone(), w, cx));
        assert!(present(cx, o.window, "toast-0"));
        assert_eq!(names(cx, &o), ["proj", "other"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    }

    /// The files kept for the Untitled workspaces of `o`.
    fn untitled_files(o: &crate::files::tests::Opened) -> usize {
        std::fs::read_dir(o.dir.path().join("user/workspaces")).map_or(0, Iterator::count)
    }

    /// `proj` with a saved session, then `other` added.
    fn open_untitled(cx: &mut TestAppContext) -> crate::files::tests::Opened {
        let o = open_proj(cx, |proj| write(proj, "a.txt", ""));
        let other = folder(o.dir.path(), "other");
        let path = o.proj().join("a.txt");
        with_shell(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        with_shell(cx, &o, |s, w, cx| {
            let key = s.workspace.key().unwrap();
            // Not one of the window's own: it goes along all the same.
            let writer = s.state.session_writer();
            writer.push(coris_workspace::session_writer::Job::Save {
                key,
                id: "old".into(),
                position: 0,
                rows: Box::new(|| {
                    Ok(coris_workspace::session_writer::SessionRows {
                        whole: true,
                        head: "{}".into(),
                        ..Default::default()
                    })
                }),
            });
            writer.run();
            s.add_folder(other, w, cx)
        });
        o
    }

    fn sessions(
        cx: &mut TestAppContext,
        o: &crate::files::tests::Opened,
        key: &WorkspaceKey,
    ) -> usize {
        cx.update(|cx| o.shell.read(cx).state.load_sessions(key).unwrap().len())
    }

    fn workspace(cx: &mut TestAppContext, o: &crate::files::tests::Opened) -> Workspace {
        cx.update(|cx| o.shell.read(cx).workspace.clone())
    }

    #[gpui_kit::test]
    fn a_second_folder_makes_an_untitled_workspace(cx: &mut TestAppContext) {
        let o = open_untitled(cx);
        let ws = workspace(cx, &o);
        assert!(ws.untitled);
        assert_eq!(untitled_files(&o), 1);
        assert_eq!(
            crate::title_bar::command_center_name(&ws),
            "Untitled (Workspace)"
        );
        // It starts with what the folder had; the folder keeps its own.
        let alone = WorkspaceKey::folder(&o.proj());
        let key = ws.key().unwrap();
        assert_eq!(sessions(cx, &o, &key), 1);
        assert_eq!(sessions(cx, &o, &alone), 1);
        cx.update(|cx| {
            let state = &o.shell.read(cx).state;
            for key in [&key, &alone] {
                assert_eq!(state.load_layout(key).unwrap().unwrap().open_tabs.len(), 1);
            }
            assert!(state.recent(9).unwrap().iter().all(|r| r.key != key));
        });

        // Folders come and go; it stays one, down to none.
        for project in ws.projects {
            with_shell(cx, &o, |s, w, cx| s.remove_folder(project.id, w, cx));
            let ws = workspace(cx, &o);
            assert!(ws.untitled);
            assert_eq!(ws.key().unwrap(), key);
            let file = ws.file.clone().unwrap();
            assert_eq!(
                json(&file)["folders"].as_array().unwrap().len(),
                ws.projects.len()
            );
            assert_eq!(
                crate::title_bar::command_center_name(&ws),
                "Untitled (Workspace)"
            );
        }
        assert_eq!(untitled_files(&o), 1);
    }

    #[gpui_kit::test]
    fn an_untitled_file_that_cannot_be_written_is_tried_again(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let blocked = o.dir.path().join("user/workspaces");
        std::fs::create_dir_all(blocked.parent().unwrap()).unwrap();
        std::fs::write(&blocked, "").unwrap();
        let (one, two) = (folder(o.dir.path(), "one"), folder(o.dir.path(), "two"));
        with_shell(cx, &o, |s, w, cx| s.add_folder(one, w, cx));
        assert!(present(cx, o.window, "toast-0"));
        assert_eq!(names(cx, &o), ["proj", "one"]);
        let ws = workspace(cx, &o);
        assert!(!ws.untitled && ws.is_unsaved());
        std::fs::remove_file(&blocked).unwrap();
        with_shell(cx, &o, |s, w, cx| s.add_folder(two, w, cx));
        assert!(workspace(cx, &o).untitled);
        assert_eq!(untitled_files(&o), 1);
    }

    #[gpui_kit::test]
    fn saving_an_untitled_workspace_moves_it_to_the_file(cx: &mut TestAppContext) {
        let o = open_untitled(cx);
        let old = workspace(cx, &o).key().unwrap();
        with_shell(cx, &o, |s, _, _| {
            let key = "files.hide_ignored";
            s.settings
                .write(coris_settings::Scope::Workspace, key, false.into())
                .unwrap()
        });
        // A write that fails changes nothing.
        let nowhere = o.dir.path().join("missing/team");
        assert!(!with_shell(cx, &o, |s, w, cx| s.save_workspace_as(nowhere, w, cx)));
        assert_eq!(workspace(cx, &o).key().unwrap(), old);
        assert_eq!((untitled_files(&o), sessions(cx, &o, &old)), (1, 1));
        // Nor does its own file.
        let own = workspace(cx, &o).file.unwrap();
        assert!(with_shell(cx, &o, |s, w, cx| s.save_workspace_as(own, w, cx)));
        assert!(workspace(cx, &o).untitled);
        assert_eq!((untitled_files(&o), sessions(cx, &o, &old)), (1, 1));

        let path = o.dir.path().join("team");
        assert!(with_shell(cx, &o, |s, w, cx| s.save_workspace_as(path, w, cx)));
        let ws = workspace(cx, &o);
        let new = ws.key().unwrap();
        assert!(!ws.untitled);
        assert_eq!(
            crate::title_bar::command_center_name(&ws),
            "team (Workspace)"
        );
        let file = o.dir.path().join("team.coris-workspace");
        assert_eq!(json(&file)["settings"]["files"]["hide_ignored"], false);
        assert_eq!(untitled_files(&o), 0);
        assert_eq!(sessions(cx, &o, &new), 1);
        assert_eq!(sessions(cx, &o, &old), 0);
        cx.update(|cx| {
            let state = &o.shell.read(cx).state;
            assert_eq!(state.recent(9).unwrap()[0].key, new);
            assert_eq!(state.load_layout(&new).unwrap().unwrap().open_tabs.len(), 1);
            assert!(state.load_layout(&old).unwrap().is_none());
        });
    }

    /// `060` FR-014.
    #[gpui_kit::test]
    fn opening_another_folder_asks_about_an_untitled_workspace(cx: &mut TestAppContext) {
        let o = open_untitled(cx);
        let old = workspace(cx, &o).key().unwrap();
        let alone = WorkspaceKey::folder(&o.proj());
        let next = folder(o.dir.path(), "next");
        let open = |cx: &mut TestAppContext| {
            let next = next.clone();
            with_shell(cx, &o, |s, w, cx| s.open_path_or_notify(&next, w, cx));
            assert!(present(cx, o.window, "dialog"));
        };
        open(cx);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(names(cx, &o), ["proj", "other"]);
        assert_eq!(untitled_files(&o), 1);

        open(cx);
        click(cx, o.window, "dialog-discard");
        assert_eq!(names(cx, &o), ["next"]);
        assert_eq!(untitled_files(&o), 0);
        assert_eq!(sessions(cx, &o, &old), 0);
        // The folder first opened alone is as it was (FR-008).
        assert_eq!(sessions(cx, &o, &alone), 1);
        cx.update(|cx| {
            let state = &o.shell.read(cx).state;
            assert!(state.load_layout(&old).unwrap().is_none());
            assert!(state.load_layout(&alone).unwrap().is_some());
        });
    }

    #[gpui_kit::test]
    fn an_untitled_workspace_is_saved_before_another_folder_opens(cx: &mut TestAppContext) {
        let o = open_untitled(cx);
        let next = folder(o.dir.path(), "next");
        with_shell(cx, &o, |s, w, cx| s.open_path_or_notify(&next, w, cx));
        click(cx, o.window, "dialog-confirm");
        let file = o.dir.path().join("team.coris-workspace");
        let (picked, start) = (file.clone(), std::fs::canonicalize(o.dir.path()).unwrap());
        cx.simulate_new_path_selection(move |dir| {
            assert_eq!(dir, start, "not in Coris's own folder");
            Some(picked)
        });
        cx.run_until_parked();
        assert_eq!(names(cx, &o), ["next"]);
        assert_eq!(json(&file)["folders"].as_array().unwrap().len(), 2);
        assert_eq!(untitled_files(&o), 0);
    }
}
