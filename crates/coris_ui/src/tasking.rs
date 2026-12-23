//! The shell's side of the Tasks view (`specs/033-tasks`): listing the
//! folders off the UI thread, the trust question, starting a task's
//! terminal, how a run ends, Stop, and handing a failure to a session.
//!
//! The rules are in core crates: `coris_project::tasks` (sources, runs),
//! `coris_agent` (the failure message, the target session).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_agent::{Entry, SessionId, SessionWorkdir, TASK_OUTPUT_LINES};
use coris_project::tasks::{
    CachedSource, FolderTasks, NewRun, RunId, RunState, SourceKind, SourceState, TaskDef, TaskKey,
    ToolError, compose_running, dir_in_worktree, file_mtime, find_task, folder_key, list_folder,
    list_with_tool,
};
use coris_terminal::{ExitState, TerminalId};
use coris_workspace::{CachedTask, CachedTasks, Layout, PinnedTask};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, ClipboardItem, Context, Entity, SharedString, Window};

use crate::agent_sessions::SessionView;
use crate::tasks_panel::{MenuItem, folder_name};
use crate::terminal_view::TerminalPane;
use crate::{CenterTab, Shell, dialog};

/// How long a changed source file waits before its folder is listed again.
const RELIST_DELAY: Duration = Duration::from_millis(300);
/// How long an interrupted task has to end before it is killed (FR-009).
const KILL_AFTER: Duration = Duration::from_secs(5);

/// The ids of the quick pick's task commands, and what separates an id's
/// parts (a character no path or task name holds).
const RUN_COMMAND: &str = "task.run";
const SHOW_COMMAND: &str = "task.show";
const STOP_COMMAND: &str = "task.stop";
const COMMAND_SEP: &str = "\u{1f}";

/// What waits for a folder to be trusted.
type WhenTrusted = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// Where a task runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunIn {
    /// A new terminal, in the folder.
    NewTerminal,
    /// A new terminal, in the target session's directory; a failure is sent
    /// to that session.
    SendFailures,
    /// Typed into the terminal that is shown. Such a run cannot report its
    /// end, so it is not listed.
    ActiveTerminal,
}

/// When the session last did something: its last message, else its start.
fn last_activity(session: &SessionView) -> u64 {
    session
        .conversation
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::User { at, .. } | Entry::Agent { at, .. } => Some(*at),
            _ => None,
        })
        .unwrap_or(session.info.created_at)
}

/// The sources only their tool can list.
const TOOL_LISTED: [SourceKind; 4] = [
    SourceKind::Gradle,
    SourceKind::Maven,
    SourceKind::Rake,
    SourceKind::Mix,
];

/// What a tool or Docker answered for one source on Refresh.
enum Refreshed {
    Tool(
        PathBuf,
        PathBuf,
        SourceKind,
        Result<Vec<TaskDef>, ToolError>,
    ),
    ComposeUp(PathBuf, Option<usize>),
}

impl Shell {
    /// What Refresh saved for a folder's tool-listed sources.
    fn task_cache(&self, root: &Path) -> Vec<CachedSource> {
        let saved = self.state.task_cache(root).unwrap_or_default();
        saved
            .into_iter()
            .filter_map(|cache| {
                let kind = TOOL_LISTED.into_iter().find(|k| k.label() == cache.kind)?;
                let tasks = cache.tasks.into_iter().map(|task| TaskDef {
                    name: task.name,
                    shown: task.shown,
                    command: task.command,
                    line: 1,
                    dimmed: false,
                    asks_first: false,
                });
                Some(CachedSource {
                    kind,
                    mtime: cache.mtime,
                    tasks: tasks.collect(),
                })
            })
            .collect()
    }

    /// Refresh: every source file is read again, and the sources only their
    /// tool can list are listed by it, in trusted folders. Folders that are
    /// not trusted are asked about first; Cancel leaves them with their
    /// parsed sources (User Story 4, scenarios 6 and 7).
    pub(crate) fn refresh_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_tasks(cx);
        let with_tools =
            |folder: &&FolderTasks| folder.sources.iter().any(|s| s.kind.tool_listed());
        let mut untrusted: Vec<PathBuf> = Vec::new();
        for folder in self.tasks.folders.iter().filter(with_tools) {
            let owner = self.task_owner(&folder.root);
            if !self.state.is_trusted(&owner).unwrap_or(false) && !untrusted.contains(&owner) {
                untrusted.push(owner);
            }
        }
        self.list_with_tools(cx);
        if untrusted.is_empty() {
            return;
        }
        let names: Vec<String> = untrusted
            .iter()
            .map(|root| folder_name(self, root))
            .collect();
        let shell = cx.entity().downgrade();
        dialog::trust_task_listing(
            names.join(", ").into(),
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        for root in &untrusted {
                            // Saved in the user's data, never in the folder.
                            if let Err(e) = this.state.set_trusted(root, true) {
                                crate::toast::show(
                                    crate::toast::Toast::error(format!(
                                        "Could not save the trusted folder: {e}"
                                    )),
                                    window,
                                    cx,
                                );
                            }
                        }
                        this.sync_git(window, cx);
                        this.list_with_tools(cx);
                    })
                    .ok();
            }),
            window,
            cx,
        );
    }

    /// Runs the build tool of every tool-listed source of the trusted
    /// folders, and asks Docker which Compose services are up, off the UI
    /// thread; what the tools list is saved and the folders listed again.
    fn list_with_tools(&mut self, cx: &mut Context<Self>) {
        let mut jobs = Vec::new();
        for folder in &self.tasks.folders {
            let owner = self.task_owner(&folder.root);
            let trusted = self.state.is_trusted(&owner).unwrap_or(false);
            for source in &folder.sources {
                if source.kind.tool_listed() && trusted || source.kind == SourceKind::Compose {
                    jobs.push((
                        folder.root.clone(),
                        source.file.clone(),
                        source.dir.clone(),
                        source.kind,
                    ));
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        let limit = self.tasks.tool_limit;
        let environment = self.tasks.tool_environment.clone();
        self.tasks.refreshing = Some(cx.spawn(async move |this, cx| {
            let answers: Vec<Refreshed> = cx
                .background_executor()
                .spawn(async move {
                    let env = environment();
                    jobs.into_iter()
                        .map(|(root, file, dir, kind)| match kind {
                            SourceKind::Compose => {
                                Refreshed::ComposeUp(file, compose_running(&dir, &env, limit))
                            }
                            _ => {
                                let listed = list_with_tool(kind, &dir, &env, limit);
                                Refreshed::Tool(root, file, kind, listed)
                            }
                        })
                        .collect()
                })
                .await;
            this.update(cx, |this, cx| {
                for answer in answers {
                    this.task_tool_answered(answer, cx);
                }
                this.sync_tasks(cx);
            })
            .ok();
        }));
    }

    fn task_tool_answered(&mut self, answer: Refreshed, cx: &mut Context<Self>) {
        match answer {
            Refreshed::ComposeUp(file, Some(up)) => {
                self.tasks.compose_up.insert(file, up);
            }
            Refreshed::ComposeUp(file, None) => {
                self.tasks.compose_up.remove(&file);
            }
            Refreshed::Tool(root, file, kind, Ok(tasks)) => {
                self.tasks.tool_states.remove(&file);
                let cache = CachedTasks {
                    kind: kind.label().to_string(),
                    mtime: file_mtime(&file),
                    tasks: tasks
                        .into_iter()
                        .map(|task| CachedTask {
                            name: task.name,
                            shown: task.shown,
                            command: task.command,
                        })
                        .collect(),
                };
                if let Err(e) = self.state.save_task_cache(&root, &cache) {
                    self.error_toast(format!("Could not save the tasks: {e}"), cx);
                }
            }
            // What was listed before stays, under what went wrong.
            Refreshed::Tool(_, file, _, Err(error)) => {
                let state = match error {
                    ToolError::Missing => SourceState::ToolMissing,
                    ToolError::TimedOut => SourceState::TimedOut,
                    ToolError::Failed(reason) => SourceState::Unreadable { reason },
                };
                self.tasks.tool_states.insert(file, state);
            }
        }
    }

    /// Where tasks are listed: each available folder, followed by the linked
    /// worktrees the git panel lists after it (User Story 1, scenario 11).
    /// A worktree comes with the folder it belongs to, and is listed at the
    /// folder's place inside its repository.
    fn task_places(&self, cx: &App) -> Vec<(PathBuf, Option<PathBuf>)> {
        let repos = &self.git.read(cx).repos;
        let mut places = Vec::new();
        for project in self.workspace.projects.iter().filter(|p| p.available) {
            places.push((project.root.clone(), None));
            let main = repos
                .iter()
                .find(|b| !b.worktree && b.folder == project.root);
            let inside = main
                .and_then(|main| {
                    let folder = std::fs::canonicalize(&project.root).ok()?;
                    Some(folder.strip_prefix(&main.root).ok()?.to_path_buf())
                })
                .unwrap_or_default();
            for tree in repos
                .iter()
                .filter(|b| b.worktree && b.folder == project.root)
            {
                places.push((tree.root.join(&inside), Some(project.root.clone())));
            }
        }
        places
    }

    /// The workspace folder whose trust and settings a listed root goes by:
    /// itself, or the folder a worktree belongs to (spec, Assumptions).
    pub(crate) fn task_owner(&self, root: &Path) -> PathBuf {
        let owner = self.tasks.worktrees.get(root);
        owner.cloned().unwrap_or_else(|| root.to_path_buf())
    }

    /// Reads every folder's task sources again, off the UI thread. Only
    /// files are read; nothing from a folder runs (FR-001).
    pub(crate) fn sync_tasks(&mut self, cx: &mut Context<Self>) {
        let places = self.task_places(cx);
        self.tasks.worktrees = places
            .iter()
            .filter_map(|(root, owner)| Some((root.clone(), owner.clone()?)))
            .collect();
        let roots: Vec<(PathBuf, Vec<CachedSource>)> = places
            .into_iter()
            .map(|(root, _)| {
                let cache = self.task_cache(&root);
                (root, cache)
            })
            .collect();
        self.tasks
            .folders
            .retain(|f| roots.iter().any(|(root, _)| root == &f.root));
        self.tasks.relist.clear();
        if let Some(watcher) = &self.watcher {
            for (root, _) in &roots {
                // A worktree is outside the folders the Explorer watches.
                if self.tasks.worktrees.contains_key(root) {
                    let _ = watcher.borrow_mut().watch_dir(root);
                }
                let cargo = root.join(".cargo");
                if cargo.is_dir() {
                    let _ = watcher.borrow_mut().watch_dir(&cargo);
                }
            }
        }
        self.tasks.listing = Some(cx.spawn(async move |this, cx| {
            let listed: Vec<FolderTasks> = cx
                .background_executor()
                .spawn(async move {
                    roots
                        .iter()
                        .map(|(root, cache)| list_folder(root, cache))
                        .collect()
                })
                .await;
            this.update(cx, |this, cx| {
                this.tasks.folders = listed;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// A directory changed on disk: a folder whose source files live there is
    /// listed again, once the changes have settled (FR-005).
    pub(crate) fn tasks_dir_changed(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let Some(root) = self
            .tasks
            .folders
            .iter()
            .map(|folder| folder.root.clone())
            .find(|root| dir == root || dir == root.join(".cargo"))
        else {
            return;
        };
        let job_root = root.clone();
        let cache = self.task_cache(&root);
        let job = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RELIST_DELAY).await;
            let root = job_root.clone();
            let listed = cx
                .background_executor()
                .spawn(async move { list_folder(&root, &cache) })
                .await;
            this.update(cx, |this, cx| {
                this.tasks.relist.remove(&job_root);
                if let Some(folder) = this
                    .tasks
                    .folders
                    .iter_mut()
                    .find(|f| f.root == listed.root)
                {
                    *folder = listed;
                    cx.notify();
                }
            })
            .ok();
        });
        self.tasks.relist.insert(root, job);
    }

    /// The session a task of `folder` sends its failure to (FR-011), and
    /// where that session works.
    pub(crate) fn task_target(
        &self,
        folder: &Path,
        cx: &App,
    ) -> Option<(SessionId, SessionWorkdir)> {
        let agents = self.agents.read(cx);
        let sessions = agents
            .sessions()
            .iter()
            .map(|session| (&session.info, last_activity(session)));
        coris_agent::task_target(sessions, agents.selected_id(), folder)
            .map(|info| (info.id.clone(), info.workdir.clone()))
    }

    /// Run on a task. A folder that is not trusted asks first (FR-007).
    pub(crate) fn run_task(
        &mut self,
        key: &TaskKey,
        run_in: RunIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if find_task(&self.tasks.folders, key).is_none() {
            return;
        }
        let key = key.clone();
        self.when_trusted(
            &key.folder.clone(),
            dialog::trust_task,
            Rc::new(move |this, window, cx| this.confirm_task(&key, run_in, window, cx)),
            window,
            cx,
        );
    }

    /// Does `then` at once when `folder` is trusted, else after the user
    /// trusted it in the dialog `ask` (FR-007).
    pub(crate) fn when_trusted(
        &mut self,
        folder: &Path,
        ask: impl FnOnce(SharedString, dialog::Action, &mut Window, &mut App),
        then: WhenTrusted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A worktree goes by the trust of the folder it belongs to.
        let owner = self.task_owner(folder);
        if self.state.is_trusted(&owner).unwrap_or(false) {
            then(self, window, cx);
            return;
        }
        let name = folder_name(self, &owner);
        let shell = cx.entity().downgrade();
        ask(
            name.into(),
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        // Saved in the user's data, never in the folder.
                        if let Err(e) = this.state.set_trusted(&owner, true) {
                            crate::toast::show(
                                crate::toast::Toast::error(format!(
                                    "Could not save the trusted folder: {e}"
                                )),
                                window,
                                cx,
                            );
                        }
                        this.sync_git(window, cx);
                        then(this, window, cx);
                    })
                    .ok();
            }),
            window,
            cx,
        );
    }

    /// A task that "asks first" runs only once the user confirmed its
    /// command and directory (FR-003); any other starts at once.
    fn confirm_task(
        &mut self,
        key: &TaskKey,
        run_in: RunIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source, def)) = find_task(&self.tasks.folders, key) else {
            return;
        };
        if !def.asks_first {
            self.start_task(key, run_in, window, cx);
            return;
        }
        let (command, dir) = (def.command.clone(), source.dir.display().to_string());
        let shell = cx.entity().downgrade();
        let key = key.clone();
        dialog::run_task(
            command,
            dir,
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| this.start_task(&key, run_in, window, cx))
                    .ok();
            }),
            window,
            cx,
        );
    }

    fn start_task(
        &mut self,
        key: &TaskKey,
        run_in: RunIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source, def)) = find_task(&self.tasks.folders, key) else {
            return;
        };
        let (name, command) = (def.name.clone(), def.command.clone());
        let mut dir = source.dir.clone();
        let mut place = folder_name(self, &key.folder);
        let mut send_to = None;
        match run_in {
            RunIn::ActiveTerminal => {
                if let Some(tab) = self.terminals.active_tab() {
                    let terminal = &tab.pane.read(cx).terminal;
                    terminal.paste(&command);
                    terminal.write(b"\r");
                    self.select_center(CenterTab::Terminal, cx);
                }
                return;
            }
            RunIn::SendFailures => {
                let Some((session, workdir)) = self.task_target(&key.folder, cx) else {
                    return;
                };
                if let SessionWorkdir::Worktree {
                    worktree, branch, ..
                } = &workdir
                {
                    let Some(there) = dir_in_worktree(&key.folder, &dir, worktree) else {
                        let relative = dir.strip_prefix(&key.folder).unwrap_or(&dir);
                        let shown = if relative.as_os_str().is_empty() {
                            place
                        } else {
                            relative.display().to_string()
                        };
                        crate::toast::show(
                            crate::toast::Toast::note(format!(
                                "{shown} is not in the session\u{2019}s worktree"
                            )),
                            window,
                            cx,
                        );
                        return;
                    };
                    dir = there;
                    place = branch.clone();
                }
                send_to = Some(session.0);
            }
            RunIn::NewTerminal => {}
        }
        let owner = self.task_owner(&key.folder);
        let Some(pane) = self.open_task_terminal(&command, &owner, dir.clone(), window, cx) else {
            return;
        };
        let run = self.tasks.runs.start(NewRun {
            task: key.clone(),
            name,
            command,
            place,
            dir,
            terminal: pane.read(cx).terminal.id().0,
            send_to,
        });
        cx.observe(&pane, move |this, pane, cx| {
            this.task_pane_changed(run, &pane, cx)
        })
        .detach();
        self.start_task_tick(cx);
        cx.notify();
    }

    /// The task's terminal drew something: when its program has ended, the
    /// run ends, the terminal says how, and a failure goes to the session
    /// the user chose before the run.
    fn task_pane_changed(
        &mut self,
        run: RunId,
        pane: &Entity<TerminalPane>,
        cx: &mut Context<Self>,
    ) {
        let Some(exit) = pane.read(cx).terminal.exit() else {
            return;
        };
        let code = match exit {
            ExitState::Code(code) => Some(code),
            ExitState::Signal(_) => None,
        };
        let lines = pane.read(cx).terminal.last_lines(TASK_OUTPUT_LINES);
        let Some(state) = self.tasks.runs.finish(run, code, Some(lines.join("\n"))) else {
            return;
        };
        pane.update(cx, |pane, cx| {
            pane.task_end = state.end_line();
            cx.notify();
        });
        cx.notify();
        let (RunState::Failed { code, .. }, Some(run)) = (state, self.tasks.runs.get(run)) else {
            return;
        };
        let Some(session) = run.send_to.clone().map(SessionId) else {
            return;
        };
        // Ended or marked as done while the task ran: nothing is sent.
        let open = self
            .agents
            .read(cx)
            .session(&session)
            .is_some_and(|s| !s.info.done && !s.info.closed);
        if !open {
            return;
        }
        let message = coris_agent::task_failure_message(&run.command, code, &run.place, &lines);
        // During a turn this joins the session's queue (`028`).
        let sent = self
            .agents
            .update(cx, |agents, cx| agents.send(&session, message, cx));
        if let Err(error) = sent {
            self.error_toast(error, cx);
        }
    }

    fn task_pane(&self, terminal: u64) -> Option<Entity<TerminalPane>> {
        self.terminals
            .tabs
            .iter()
            .find(|tab| tab.id.0 == terminal)
            .map(|tab| tab.pane.clone())
    }

    /// Stop: interrupts the task, and kills it when it has not ended five
    /// seconds later (FR-009).
    pub(crate) fn stop_run(&mut self, id: RunId, cx: &mut Context<Self>) {
        let Some(pane) = self
            .tasks
            .runs
            .get(id)
            .filter(|run| run.state.is_running())
            .and_then(|run| run.terminal)
            .and_then(|terminal| self.task_pane(terminal))
        else {
            return;
        };
        self.tasks.runs.stop_requested(id);
        pane.read(cx).terminal.interrupt();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KILL_AFTER).await;
            this.update(cx, |this, cx| {
                let running = this
                    .tasks
                    .runs
                    .get(id)
                    .is_some_and(|run| run.state.is_running());
                if running {
                    pane.read(cx).terminal.kill();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A click on a run: its terminal is shown, when it is still open.
    pub(crate) fn show_run(&mut self, id: RunId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = self.tasks.runs.get(id).and_then(|run| run.terminal) else {
            return;
        };
        self.select_center(CenterTab::Terminal, cx);
        self.select_terminal(TerminalId(terminal), window, cx);
    }

    /// "Send to agent" on a failed run: the message is put in the target
    /// session's composer, after what is there, and nothing is sent.
    pub(crate) fn send_run_to_agent(
        &mut self,
        id: RunId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.tasks.runs.get(id) else {
            return;
        };
        let RunState::Failed { code, .. } = run.state else {
            return;
        };
        let Some((session, _)) = self.task_target(&run.task.folder, cx) else {
            return;
        };
        let lines: Vec<String> = match run.terminal.and_then(|t| self.task_pane(t)) {
            Some(pane) => pane.read(cx).terminal.last_lines(TASK_OUTPUT_LINES),
            None => run
                .output
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect(),
        };
        let message = coris_agent::task_failure_message(&run.command, code, &run.place, &lines);
        self.select_session(&session, window, cx);
        let Some(composer) = self
            .agents
            .read(cx)
            .session(&session)
            .map(|s| s.composer.clone())
        else {
            return;
        };
        composer.update(cx, |composer, cx| {
            let draft = composer.value().to_string();
            let text = if draft.trim().is_empty() {
                message
            } else {
                format!("{}\n\n{message}", draft.trim_end())
            };
            composer.set_value(text, window, cx);
            composer.focus(window, cx);
        });
    }

    /// Repaints the view once a second while a task runs, for its time.
    fn start_task_tick(&mut self, cx: &mut Context<Self>) {
        if self.tasks.tick.is_some() {
            return;
        }
        self.tasks.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let running = this.update(cx, |this, cx| {
                    let running = this.tasks.runs.running().next().is_some();
                    if !running {
                        this.tasks.tick = None;
                    }
                    cx.notify();
                    running
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// A click on a folder or source row.
    pub(crate) fn toggle_task_row(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.tasks.collapsed.remove(&key) {
            self.tasks.collapsed.insert(key);
        }
        self.save_layout(cx);
        cx.notify();
    }

    pub(crate) fn collapse_all_tasks(&mut self, cx: &mut Context<Self>) {
        let keys = self.tasks.folders.iter().map(|f| folder_key(&f.root));
        self.tasks.collapsed.extend(keys);
        self.save_layout(cx);
        cx.notify();
    }

    /// Shows the filter field, or clears and hides it.
    pub(crate) fn toggle_task_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tasks.filter.take().is_some() {
            self.tasks.focus.focus(window, cx);
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter tasks"));
            let changed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            input.update(cx, |input, cx| input.focus(window, cx));
            self.tasks.filter = Some((input, changed));
        }
        cx.notify();
    }

    /// Up and Down move between the tasks of the tree; Enter runs the
    /// selected one in a terminal.
    pub(crate) fn task_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.tasks.visible_tasks(cx);
        let at = self
            .tasks
            .selected
            .as_ref()
            .and_then(|selected| visible.iter().position(|key| key == selected));
        let next = match (key, at) {
            ("enter", Some(at)) => {
                let key = visible[at].clone();
                self.run_task(&key, RunIn::NewTerminal, window, cx);
                return;
            }
            ("down", Some(at)) => (at + 1).min(visible.len() - 1),
            ("up", Some(at)) => at.saturating_sub(1),
            ("down" | "up", None) if !visible.is_empty() => 0,
            _ => return,
        };
        self.tasks.selected = Some(visible[next].clone());
        cx.notify();
    }

    pub(crate) fn run_task_menu_item(
        &mut self,
        key: &TaskKey,
        item: MenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match item {
            MenuItem::NewTerminal => self.run_task(key, RunIn::NewTerminal, window, cx),
            MenuItem::ActiveTerminal => self.run_task(key, RunIn::ActiveTerminal, window, cx),
            MenuItem::Copy => {
                if let Some((_, def)) = find_task(&self.tasks.folders, key) {
                    cx.write_to_clipboard(ClipboardItem::new_string(def.command.clone()));
                }
            }
            MenuItem::Definition => {
                let Some((source, def)) = find_task(&self.tasks.folders, key) else {
                    return;
                };
                let (path, line) = (source.file.clone(), def.line);
                let opened = self
                    .editors
                    .update(cx, |editors, cx| editors.open(&path, window, cx));
                match opened {
                    Ok(id) => {
                        self.editors.update(cx, |editors, _| {
                            editors.set_pending_line(id, line.saturating_sub(1))
                        });
                        self.select_doc(id, window, cx);
                        self.record_place(cx);
                    }
                    Err(e) => {
                        crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx)
                    }
                }
            }
            MenuItem::Pin => {
                match self.tasks.pins.iter().position(|pin| pin == key) {
                    Some(at) => {
                        self.tasks.pins.remove(at);
                    }
                    None => self.tasks.pins.push(key.clone()),
                }
                self.save_layout(cx);
            }
        }
    }

    /// The quick pick's task commands (User Story 5): a "Run Task" row for
    /// every task, and "Show Running Task" and "Stop Task" rows for every
    /// running one. Each is the command's id and its title.
    pub(crate) fn task_commands(&self) -> Vec<(String, String)> {
        let mut commands = Vec::new();
        for folder in &self.tasks.folders {
            let name = folder_name(self, &folder.root);
            for source in &folder.sources {
                for task in &source.tasks {
                    let key = TaskKey::of(&folder.root, source, task);
                    commands.push((
                        [
                            RUN_COMMAND,
                            &key.folder.to_string_lossy(),
                            &key.file.to_string_lossy(),
                            &key.name,
                        ]
                        .join(COMMAND_SEP),
                        format!(
                            "Run Task: {name} \u{203a} {} \u{203a} {}",
                            source.label, task.name
                        ),
                    ));
                }
            }
        }
        for run in self.tasks.runs.running() {
            let title = format!("{} \u{203a} {}", run.place, run.name);
            for (command, verb) in [
                (SHOW_COMMAND, "Show Running Task"),
                (STOP_COMMAND, "Stop Task"),
            ] {
                commands.push((
                    format!("{command}{COMMAND_SEP}{}", run.id.0),
                    format!("{verb}: {title}"),
                ));
            }
        }
        commands
    }

    /// Runs a command of [`Self::task_commands`]; false when `id` is not one.
    pub(crate) fn run_task_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut parts = id.split(COMMAND_SEP);
        let command = parts.next().unwrap_or_default();
        match command {
            RUN_COMMAND => {
                if let (Some(folder), Some(file), Some(name)) =
                    (parts.next(), parts.next(), parts.next())
                {
                    let key = TaskKey {
                        folder: folder.into(),
                        file: file.into(),
                        name: name.into(),
                    };
                    self.run_task(&key, RunIn::NewTerminal, window, cx);
                }
            }
            SHOW_COMMAND | STOP_COMMAND => {
                if let Some(run) = parts.next().and_then(|n| n.parse().ok()).map(RunId) {
                    if command == SHOW_COMMAND {
                        self.show_run(run, window, cx);
                    } else {
                        self.stop_run(run, cx);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// Terminal \u{203a} Run Last Task.
    pub(crate) fn run_last_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.tasks.runs.last().cloned() {
            self.run_task(&key, RunIn::NewTerminal, window, cx);
        }
    }

    /// The Tasks view's part of the saved layout.
    pub(crate) fn save_tasks(&self, layout: &mut Layout) {
        layout.collapsed_tasks = self.tasks.collapsed.iter().cloned().collect();
        layout.pinned_tasks = self
            .tasks
            .pins
            .iter()
            .map(|pin| PinnedTask {
                folder: pin.folder.clone(),
                file: pin.file.clone(),
                name: pin.name.clone(),
            })
            .collect();
    }

    pub(crate) fn restore_tasks(&mut self, layout: &Layout) {
        self.tasks.collapsed = layout.collapsed_tasks.iter().cloned().collect();
        self.tasks.pins = layout
            .pinned_tasks
            .iter()
            .map(|pin| TaskKey {
                folder: pin.folder.clone(),
                file: pin.file.clone(),
                name: pin.name.clone(),
            })
            .collect();
    }
}
