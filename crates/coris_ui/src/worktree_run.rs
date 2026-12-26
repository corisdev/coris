//! Worktree setup, Run and Archive (`065`): the flows between the session,
//! the folder's `.coris/worktree.toml`, the terminals and git. What the file
//! says and how setup steps go is `coris_project`'s; this module runs them
//! on the background executor and draws them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use coris_agent::{OutgoingMessage, SessionId, SessionWorkdir};
use coris_project::worktree_config::{
    CONFIG_PATH, ConfigError, WorktreeConfig, port_answers, port_free,
};
use coris_project::worktree_setup::{CommandRun, Setup, StepKind, StepState, Stopper, copy_step};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, WeakEntity, Window,
    canvas, deferred, div,
};

use crate::Shell;
use crate::chat::{act, eid};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// A worktree being set up (`065` US1).
pub struct SetupView {
    pub setup: Setup,
    pub config: WorktreeConfig,
    pub started: Instant,
    /// The folder's main checkout, where copied files come from.
    pub main: PathBuf,
    pub worktree: PathBuf,
    /// The command running now, to stop it.
    pub stopper: Option<Stopper>,
    /// Messages waiting for setup: the task first.
    pub held: Vec<OutgoingMessage>,
    /// A terminal session's CLI, with its task, waiting for setup too.
    pub cli: Option<Option<String>>,
    /// The step whose output is shown.
    pub open_log: Option<usize>,
    /// Commands were left out because the folder is not trusted (US1.5).
    pub untrusted: bool,
    /// The commands wait for the user's approval (US1.6).
    pub asking: bool,
}

/// A folder's config as read, and the file's time then.
type CachedConfig = (
    Option<SystemTime>,
    Result<Option<WorktreeConfig>, ConfigError>,
);

/// Each folder's config, read again when the file's time changes.
#[derive(Default)]
pub struct ConfigCache(RefCell<HashMap<PathBuf, CachedConfig>>);

impl ConfigCache {
    pub fn get(&self, folder: &Path) -> Result<Option<WorktreeConfig>, ConfigError> {
        let time = std::fs::metadata(folder.join(CONFIG_PATH))
            .and_then(|m| m.modified())
            .ok();
        let mut cache = self.0.borrow_mut();
        if let Some((at, config)) = cache.get(folder)
            && *at == time
        {
            return config.clone();
        }
        let config = WorktreeConfig::read(folder);
        cache.insert(folder.to_path_buf(), (time, config.clone()));
        config
    }
}

/// A `[run]` command started from a session header (`065` US2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningCommand {
    pub session: SessionId,
    pub workdir: PathBuf,
    /// The working copy's branch, for the menu's rows.
    pub place: String,
    pub name: String,
    pub port: u16,
    pub terminal: u64,
    /// Its port took a connection when last asked (`088` R8).
    pub listening: bool,
}

/// How long until a command's port is asked again: until it listens, and
/// after.
const ASK_STARTING: Duration = Duration::from_millis(500);
const ASK_LISTENING: Duration = Duration::from_secs(3);

impl RunningCommand {
    /// "api :8081".
    pub fn label(&self) -> String {
        format!("{} :{}", self.name, self.port)
    }

    pub(crate) fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

impl Shell {
    /// What a new worktree in `folder` sets up, if anything (research R2,
    /// R8): copies always, commands only in a trusted folder, asked first
    /// when they were not approved.
    pub(crate) fn plan_setup(&self, folder: &Path, workdir: &SessionWorkdir) -> Option<SetupView> {
        let SessionWorkdir::Worktree { worktree, .. } = workdir else {
            return None;
        };
        let config = WorktreeConfig::read(folder).ok().flatten()?;
        if !config.has_setup() {
            return None;
        }
        let trusted = self.state.is_trusted(folder).unwrap_or(false);
        let approved = config.setup.is_empty()
            || self
                .state
                .commands_approved(folder, &config.commands_key())
                .unwrap_or(false);
        Some(SetupView {
            setup: Setup::new(&config, trusted),
            started: Instant::now(),
            main: folder.to_path_buf(),
            worktree: worktree.clone(),
            stopper: None,
            held: Vec::new(),
            cli: None,
            open_log: None,
            untrusted: !trusted && !config.setup.is_empty(),
            asking: trusted && !approved,
            config,
        })
    }

    /// Starts the setup of these sessions' worktrees: asks for the commands
    /// first when needed, once for all of them (`090`).
    pub(crate) fn begin_setup(
        &mut self,
        ids: &[SessionId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let setup = |id: &SessionId| agents.session(id).and_then(|s| s.setup.as_ref());
        let (asking, ready): (Vec<_>, Vec<_>) = (ids.iter().filter(|id| setup(id).is_some()))
            .cloned()
            .partition(|id| setup(id).is_some_and(|s| s.asking));
        let commands = asking.first().and_then(setup).map(|s| {
            let run = s.config.run.iter().map(|(n, c)| format!("{n}: {c}"));
            let all = s.config.setup.iter().cloned().chain(run);
            all.map(SharedString::from).collect::<Vec<_>>()
        });
        for id in &ready {
            self.setup_next(id, window, cx);
        }
        let Some(commands) = commands else {
            return;
        };
        let shell = cx.entity().downgrade();
        let answer = move |run: bool| -> crate::dialog::Action {
            let (shell, ids) = (shell.clone(), asking.clone());
            Rc::new(move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        for id in &ids {
                            this.setup_answered(id, run, window, cx);
                        }
                    })
                    .ok();
            })
        };
        crate::dialog::approve_commands(commands, answer(true), answer(false), window, cx);
    }

    fn setup_answered(
        &mut self,
        id: &SessionId,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((folder, key)) = self.agents.read(cx).session(id).and_then(|s| {
            let s = s.setup.as_ref()?;
            Some((s.main.clone(), s.config.commands_key()))
        }) else {
            return;
        };
        if run && let Err(e) = self.state.approve_commands(&folder, &key) {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save the approval: {e}")),
                window,
                cx,
            );
        }
        self.agents.update(cx, |a, _| {
            if let Some(s) = a.session_mut(id).and_then(|s| s.setup.as_mut()) {
                s.asking = false;
                if !run {
                    s.setup = Setup::new(&s.config, false);
                }
            }
        });
        self.setup_next(id, window, cx);
    }

    /// Runs the next step, or, when all are through, sends what waited.
    pub(crate) fn setup_next(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let env = self.agents.read(cx).login_env().to_vec();
        let next = self.agents.update(cx, |a, cx| {
            cx.notify();
            let s = a.session_mut(id)?.setup.as_mut()?;
            if s.asking {
                return None;
            }
            let (ix, kind) = s.setup.start_next()?;
            Some((ix, kind, s.main.clone(), s.worktree.clone()))
        });
        let Some((ix, kind, main, worktree)) = next else {
            self.release_held(id, window, cx);
            return;
        };
        let task = match kind {
            StepKind::Copy(paths) => cx
                .background_executor()
                .spawn(async move { copy_step(&main, &worktree, &paths) }),
            StepKind::Run(command) => match CommandRun::start(&command, &worktree, &env) {
                Ok(run) => {
                    let stopper = run.stopper();
                    self.agents.update(cx, |a, _| {
                        if let Some(s) = a.session_mut(id).and_then(|s| s.setup.as_mut()) {
                            s.stopper = Some(stopper);
                        }
                    });
                    cx.background_executor().spawn(async move { run.wait() })
                }
                Err(e) => {
                    let error = format!("{command}: {e}");
                    cx.background_executor().spawn(async move { Err(error) })
                }
            },
        };
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id).and_then(|s| s.setup.as_mut()) {
                        s.stopper = None;
                        if result.is_err() {
                            s.open_log = Some(ix);
                        }
                        s.setup.finish(ix, result);
                    }
                });
                this.setup_next(&id, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Setup is through: the card goes (unless it has something to say)
    /// and the waiting messages are sent.
    fn release_held(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.agents.update(cx, |a, _| {
            let view = a.session_mut(id)?;
            let setup = view.setup.as_mut().filter(|s| s.setup.is_done())?;
            let held = std::mem::take(&mut setup.held);
            let cli = setup.cli.take();
            view.not_set_up = !setup.setup.is_complete();
            if !setup.setup.commands_skipped {
                view.setup = None;
            }
            Some((held, cli))
        });
        let Some((held, cli)) = held else {
            return;
        };
        if let Some(task) = cli {
            self.open_cli_terminal(id, task, window, cx);
        }
        for message in held {
            let sent = self
                .agents
                .update(cx, |a, cx| a.send_message(id, message, false, cx));
            if let Err(error) = sent {
                self.error_toast(error, cx);
            }
        }
    }

    pub(crate) fn retry_setup(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, _| {
            if let Some(s) = a.session_mut(id).and_then(|s| s.setup.as_mut())
                && let Some(ix) = s.setup.failed()
            {
                s.setup.retry(ix);
            }
        });
        self.setup_next(id, window, cx);
    }

    pub(crate) fn skip_setup(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, _| {
            if let Some(s) = a.session_mut(id).and_then(|s| s.setup.as_mut())
                && let Some(ix) = s.setup.failed()
            {
                s.setup.skip(ix);
            }
        });
        self.setup_next(id, window, cx);
    }

    /// Stop on the running command: its step fails.
    pub(crate) fn stop_setup(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        if let Some(stop) = self
            .agents
            .read(cx)
            .session(id)
            .and_then(|s| s.setup.as_ref()?.stopper.clone())
        {
            stop.stop();
        }
    }

    pub(crate) fn toggle_setup_log(&mut self, id: &SessionId, ix: usize, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(id).and_then(|s| s.setup.as_mut()) {
                s.open_log = if s.open_log == Some(ix) {
                    None
                } else {
                    Some(ix)
                };
            }
            cx.notify();
        });
    }

    /// The card's close: a note that has been read.
    pub(crate) fn dismiss_setup(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            if let Some(view) = a.session_mut(id)
                && view.setup.as_ref().is_some_and(|s| s.setup.is_done())
            {
                view.setup = None;
            }
            cx.notify();
        });
    }

    /// Trust folder on a setup whose commands were skipped (US1.5): the
    /// folder is trusted, then the commands are asked for and run.
    pub(crate) fn trust_for_setup(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self
            .agents
            .read(cx)
            .session(id)
            .and_then(|s| s.setup.as_ref().map(|s| s.main.clone()))
        else {
            return;
        };
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = id.clone();
        let words = crate::dialog::trust_task(&name);
        let then = Rc::new(
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                let approved = this.agents.read(cx).session(&id).and_then(|s| {
                    let s = s.setup.as_ref()?;
                    Some(
                        this.state
                            .commands_approved(&s.main, &s.config.commands_key())
                            .unwrap_or(false),
                    )
                });
                let Some(approved) = approved else {
                    return;
                };
                this.agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id).and_then(|s| s.setup.as_mut()) {
                        let commands = WorktreeConfig {
                            setup: s.config.setup.clone(),
                            ..WorktreeConfig::default()
                        };
                        s.setup = Setup::new(&commands, true);
                        s.untrusted = false;
                        s.asking = !approved;
                    }
                });
                this.begin_setup(std::slice::from_ref(&id), window, cx);
            },
        );
        self.ask_trust(vec![folder], words, then, window, cx);
    }

    /// Run in the session header (`065` US2.2): one command starts at once,
    /// several open the menu.
    pub(crate) fn press_run(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = self.run_names(id, cx);
        match names.as_slice() {
            [only] => {
                let only = only.clone();
                self.run_command(id, &only, window, cx);
            }
            _ => self.toggle_run_menu(id, window, cx),
        }
    }

    fn run_names(&self, id: &SessionId, cx: &Context<Self>) -> Vec<String> {
        let agents = self.agents.read(cx);
        let Some(folder) = agents.session(id).map(|s| s.info.folder.clone()) else {
            return Vec::new();
        };
        agents
            .worktree_configs
            .get(&folder)
            .ok()
            .flatten()
            .map(|c| c.run.into_iter().map(|(n, _)| n).collect())
            .unwrap_or_default()
    }

    /// Opens the menu, which takes the keys, or closes it.
    pub(crate) fn toggle_run_menu(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_run_menu(id, window, cx) {
            return;
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.agents.update(cx, |a, cx| {
            a.run_menu = Some((id.clone(), focus));
            cx.notify();
        });
    }

    /// Closes the menu of this session, if it is open; its keys go back to
    /// the message box.
    pub(crate) fn close_run_menu(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agents = self.agents.read(cx);
        let Some((_, focus)) = agents.run_menu.as_ref().filter(|(of, _)| of == id) else {
            return false;
        };
        let composer = agents.session(id).map(|s| s.composer.clone());
        if focus.contains_focused(window, cx)
            && let Some(composer) = composer
        {
            window.focus(&composer.read(cx).focus_handle(cx), cx);
        }
        self.agents.update(cx, |a, cx| {
            a.run_menu = None;
            cx.notify();
        });
        true
    }

    fn set_run_narrow(&mut self, id: &SessionId, room: gpui_kit::Pixels, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            let Some(s) = a.session_mut(id) else {
                return;
            };
            // The words need more than they leave behind, so the chip does not
            // jump between its forms.
            let narrow = match s.run_narrow {
                true => room < size(theme::RUN_TITLE_ROOM + theme::RUN_WORDS),
                false => room < size(theme::RUN_TITLE_ROOM),
            };
            if s.run_narrow != narrow {
                s.run_narrow = narrow;
                cx.notify();
            }
        });
    }

    /// Edit run commands…: the file in the editor.
    pub(crate) fn edit_run_commands(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.folder.clone())
        else {
            return;
        };
        self.agents.update(cx, |a, _| a.run_menu = None);
        self.open_file(folder.join(CONFIG_PATH), window, cx);
    }

    /// Starts `name` of the folder's `[run]` in the session's working copy:
    /// in a trusted folder, once its commands are approved (FR-002, FR-004).
    pub(crate) fn run_command(
        &mut self,
        id: &SessionId,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, _| a.run_menu = None);
        let Some(info) = self.agents.read(cx).session(id).map(|s| s.info.clone()) else {
            return;
        };
        let config = match self.agents.read(cx).worktree_configs.get(&info.folder) {
            Ok(Some(config)) => config,
            Ok(None) => return,
            Err(e) => {
                self.error_toast(e.to_string(), cx);
                return;
            }
        };
        let Some(command) = config
            .run
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| c.clone())
        else {
            return;
        };
        let shell = cx.entity().downgrade();
        let (again, name) = (id.clone(), name.to_owned());
        if !self.state.is_trusted(&info.folder).unwrap_or(false) {
            let folder_name = info
                .folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let words = crate::dialog::trust_task(&folder_name);
            let then = Rc::new(
                move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    this.run_command(&again, &name, window, cx)
                },
            );
            return self.ask_trust(vec![info.folder], words, then, window, cx);
        }
        let key = config.commands_key();
        if !self
            .state
            .commands_approved(&info.folder, &key)
            .unwrap_or(false)
        {
            let folder = info.folder.clone();
            let commands = config
                .setup
                .iter()
                .cloned()
                .chain(config.run.iter().map(|(n, c)| format!("{n}: {c}")))
                .map(SharedString::from)
                .collect();
            crate::dialog::approve_commands(
                commands,
                Rc::new(move |window, cx| {
                    shell
                        .update(cx, |this, cx| {
                            if this.state.approve_commands(&folder, &key).is_ok() {
                                this.run_command(&again, &name, window, cx);
                            }
                        })
                        .ok();
                }),
                Rc::new(|_, _| {}),
                window,
                cx,
            );
            return;
        }
        let workdir = info.workdir.dir().to_path_buf();
        let port = self
            .agents
            .update(cx, |a, _| a.ports.pick(&workdir, &name, port_free));
        let place = info
            .workdir
            .branch()
            .map(str::to_owned)
            .or_else(|| coris_git::checkpoint::current_branch(&workdir))
            .unwrap_or_else(|| "main".into());
        let env = [("PORT".to_owned(), port.to_string())];
        let Some(pane) =
            self.open_run_terminal(&command, &info.folder, workdir.clone(), &env, window, cx)
        else {
            return;
        };
        let terminal = pane.read(cx).terminal.id().0;
        self.agents.update(cx, |a, cx| {
            a.runs.push(RunningCommand {
                session: id.clone(),
                workdir,
                place,
                name,
                port,
                terminal,
                listening: false,
            });
            cx.notify();
        });
        self.watch_port(terminal, port, cx);
        // A command that ends by itself gives the chip back to Run; its
        // tab keeps the output and exit code (US2.8).
        cx.observe(&pane, move |this, pane, cx| {
            if let Some(exit) = pane.read(cx).terminal.exit() {
                this.agents.update(cx, |a, cx| {
                    if let Some(at) = a.runs.iter().position(|r| r.terminal == terminal) {
                        let run = a.runs.remove(at);
                        a.app_ended(&run, &exit);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks a command's port, while it runs, whether something listens there
    /// (`088` FR-003).
    fn watch_port(&self, terminal: u64, port: u16, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let listening = (cx.background_executor())
                    .spawn(async move { port_answers(port) })
                    .await;
                let runs = this.update(cx, |this, cx| {
                    this.agents.update(cx, |a, cx| {
                        let run = a.runs.iter_mut().find(|r| r.terminal == terminal)?;
                        if run.listening != listening {
                            run.listening = listening;
                            cx.notify();
                        }
                        Some(())
                    })
                });
                if !matches!(runs, Ok(Some(()))) {
                    return;
                }
                let wait = if listening {
                    ASK_LISTENING
                } else {
                    ASK_STARTING
                };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }

    /// Stop on the running chip.
    pub(crate) fn stop_run_command(&mut self, terminal: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.terminals.tabs.iter().find(|t| t.id.0 == terminal) {
            tab.pane.read(cx).terminal.kill();
        }
        self.agents.update(cx, |a, cx| {
            a.runs.retain(|r| r.terminal != terminal);
            cx.notify();
        });
    }

    /// A session closes, ends or is archived: what it runs stops and its
    /// ports are given back (FR-006).
    pub(crate) fn stop_session_runs(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let runs: Vec<RunningCommand> = self
            .agents
            .read(cx)
            .runs
            .iter()
            .filter(|r| r.session == *id)
            .cloned()
            .collect();
        for run in &runs {
            self.stop_run_command(run.terminal, cx);
        }
        let workdir = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.workdir.dir().to_path_buf());
        if let Some(workdir) = workdir {
            self.agents.update(cx, |a, _| a.ports.release(&workdir));
        }
    }

    /// Quitting: every running command stops.
    pub(crate) fn stop_all_runs(&mut self, cx: &mut Context<Self>) {
        let terminals: Vec<u64> = self
            .agents
            .read(cx)
            .runs
            .iter()
            .map(|r| r.terminal)
            .collect();
        for terminal in terminals {
            self.stop_run_command(terminal, cx);
        }
    }

    /// Archive of a worktree session (`065` US3): the dialog, then the
    /// ticked steps, then the session is done.
    pub(crate) fn archive_session(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lead = id.clone();
        self.ask_about_parts(
            id,
            Rc::new(move |this, window, cx| this.ask_to_archive(&lead, window, cx)),
            window,
            cx,
        );
    }

    fn ask_to_archive(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.agents.read(cx).session(id).map(|s| s.info.clone()) else {
            return;
        };
        let SessionWorkdir::Worktree {
            project,
            worktree,
            branch,
            base,
        } = info.workdir.clone()
        else {
            return;
        };
        let runs: Vec<RunningCommand> = self
            .agents
            .read(cx)
            .runs
            .iter()
            .filter(|r| r.session == *id)
            .cloned()
            .collect();
        let (b, bs, p, w) = (
            branch.clone(),
            base.clone(),
            project.clone(),
            worktree.clone(),
        );
        let pull = crate::github::shown(&worktree, cx).and_then(|s| s.pr);
        // It is GitHub's: it goes on without the session (`074`).
        let awaited = pull.as_ref().filter(|pr| pr.merge.on.is_some());
        let awaited = awaited.map(|pr| pr.number);
        let pull = pull.filter(|pr| pr.state == coris_git::github::PrState::Merged);
        let (number, ended) = pull
            .as_ref()
            .map_or((None, None), |pr| (Some(pr.number), pr.ended_at));
        let taken = pull.map(|pr| coris_git::CommitId(pr.head.commit.clone()));
        let of = taken.clone();
        let task = cx
            .background_executor()
            .spawn(async move { standing(&p, &w, &b, &bs, of) });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Standing {
                when,
                left,
                size,
                changed,
            } = task.await;
            this.update_in(cx, |this, window, cx| {
                let shell = cx.entity().downgrade();
                let tasks = this.agents.read(cx).ending_tasks(std::slice::from_ref(&id));
                let by_pull = left == Some(0);
                let when = when.or(ended.filter(|_| by_pull).map(|at| (at / 1000) as i64));
                let merged_text = match by_pull {
                    true => Some(when.map(ago).unwrap_or_default().into()),
                    false => when.map(|t| SharedString::from(ago(t))),
                };
                let labels = runs.iter().map(|r| SharedString::from(r.label())).collect();
                let (b, p, w) = (branch.clone(), project.clone(), worktree.clone());
                crate::dialog::archive_session(
                    crate::dialog::ArchiveSession {
                        title: info.title.clone().into(),
                        branch: branch.clone().into(),
                        base: base.clone().into(),
                        merged: merged_text,
                        pull: number.filter(|_| by_pull),
                        awaited,
                        left: left.unwrap_or(0),
                        worktree: size.map(|s| {
                            (
                                SharedString::from(worktree.display().to_string()),
                                SharedString::from(size_text(s)),
                            )
                        }),
                        changed,
                        runs: labels,
                        tasks,
                        on_archive: Rc::new(move |choice, window, cx| {
                            let (id, runs, b, p, w) =
                                (id.clone(), runs.clone(), b.clone(), p.clone(), w.clone());
                            let taken = taken.clone();
                            shell
                                .update(cx, |this, cx| {
                                    this.run_archive(
                                        &id,
                                        choice,
                                        &runs,
                                        (p, w, b),
                                        changed,
                                        taken,
                                        window,
                                        cx,
                                    )
                                    .detach()
                                })
                                .ok();
                        }),
                    },
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// "2 parts still work": archiving the session that proposed them leaves
    /// them alone (`090`). `then` runs at once when none does.
    pub(crate) fn ask_about_parts(
        &mut self,
        id: &SessionId,
        then: crate::editing::Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let states = self.agents.read(cx).parts_of(id);
        let title = match states.iter().filter(|s| !s.is_over()).count() {
            0 => return then(self, window, cx),
            1 => "1 part still works.".to_owned(),
            n => format!("{n} parts still work."),
        };
        let shell = cx.entity().downgrade();
        crate::dialog::destructive_with(
            crate::dialog::Destructive {
                typed: None,
                title: title.into(),
                names: Vec::new(),
                consequence:
                    "They go on as sessions of their own. Their results have nowhere to go.".into(),
                confirm: "Archive".into(),
                on_confirm: Rc::new(move |window, cx| {
                    shell.update(cx, |this, cx| then(this, window, cx)).ok();
                }),
            },
            None,
            window,
            cx,
        );
    }

    /// "Archive Parts…" (`090` US3.6): one dialog with what each part would
    /// lose, by the rules of archiving one session.
    pub(crate) fn archive_parts(
        &mut self,
        lead: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let parts: Vec<PartToArchive> = agents
            .parts_there(lead)
            .into_iter()
            .filter_map(|id| {
                let info = &agents.session(&id)?.info;
                let SessionWorkdir::Worktree {
                    project,
                    worktree,
                    branch,
                    base,
                } = info.workdir.clone()
                else {
                    return None;
                };
                let pull = crate::github::shown(&worktree, cx).and_then(|s| s.pr);
                let pull = pull.filter(|pr| pr.state == coris_git::github::PrState::Merged);
                Some(PartToArchive {
                    title: info.title.clone(),
                    works: info.state.is_live_turn(),
                    runs: (agents.runs.iter().filter(|r| r.session == id).cloned()).collect(),
                    taken: pull.map(|pr| coris_git::CommitId(pr.head.commit.clone())),
                    id,
                    project,
                    worktree,
                    branch,
                    base,
                })
            })
            .collect();
        if parts.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let look = |p: PartToArchive| {
                let of = p.taken.clone();
                let found = standing(&p.project, &p.worktree, &p.branch, &p.base, of);
                (p, found)
            };
            parts.into_iter().map(look).collect::<Vec<_>>()
        });
        let lead = lead.clone();
        cx.spawn_in(window, async move |this, cx| {
            let parts = task.await;
            this.update_in(cx, |_, window, cx| {
                let shell = cx.entity().downgrade();
                let rows = parts.iter().map(|(part, found)| part.row(found)).collect();
                let parts = Rc::new(parts);
                crate::dialog::archive_parts(
                    rows,
                    Rc::new(move |ticked, window, cx| {
                        let (parts, lead) = (parts.clone(), lead.clone());
                        shell
                            .update(cx, |this, cx| {
                                this.run_archive_parts(&lead, parts, ticked, window, cx)
                            })
                            .ok();
                    }),
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn run_archive_parts(
        &mut self,
        lead: &SessionId,
        parts: Rc<Vec<(PartToArchive, Standing)>>,
        ticked: Vec<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Nothing goes back to the session any more, and nothing writes into
        // a worktree that goes.
        self.agents.update(cx, |a, cx| {
            a.forget_split(lead, cx);
            for (part, _) in parts.iter() {
                let works = |s: &crate::agent_sessions::SessionView| s.info.state.is_live_turn();
                if a.session(&part.id).is_some_and(works) {
                    a.end(&part.id, cx);
                }
            }
        });
        // One after another: git locks the repository.
        cx.spawn_in(window, async move |this, cx| {
            for ((part, found), ticked) in parts.iter().zip(ticked) {
                let choice = crate::dialog::ArchiveChoice {
                    remove_worktree: ticked && found.size.is_some(),
                    delete_branch: ticked && found.merged(),
                    stop: (0..part.runs.len()).collect(),
                };
                let place = (
                    part.project.clone(),
                    part.worktree.clone(),
                    part.branch.clone(),
                );
                let taken = part.taken.clone();
                let archived = this.update_in(cx, |this, window, cx| {
                    let changed = found.changed;
                    this.run_archive(
                        &part.id, choice, &part.runs, place, changed, taken, window, cx,
                    )
                });
                match archived {
                    Ok(task) => task.await,
                    Err(_) => return,
                }
            }
        })
        .detach();
    }

    /// The task archives; dropped, it stops half way.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_archive(
        &mut self,
        id: &SessionId,
        choice: crate::dialog::ArchiveChoice,
        runs: &[RunningCommand],
        (project, worktree, branch): (PathBuf, PathBuf, String),
        changed: usize,
        taken: Option<coris_git::CommitId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        use coris_git::Repository as _;
        for i in &choice.stop {
            if let Some(run) = runs.get(*i) {
                self.stop_run_command(run.terminal, cx);
            }
        }
        let task = cx.background_executor().spawn(async move {
            let mut failures = Vec::new();
            let repo = match coris_git::GitRepository::open(&project) {
                Ok(repo) => repo,
                Err(e) => return vec![e.to_string()],
            };
            if choice.remove_worktree {
                let removed = if changed > 0 {
                    repo.discard_worktree(&worktree)
                } else {
                    repo.remove_worktree(&worktree)
                };
                if let Err(e) = removed {
                    failures.push(format!("The worktree was not removed: {e}"));
                }
            }
            if choice.delete_branch {
                // Git does not see a squashed branch as merged. It goes all
                // the same when, still, nothing of it is only here.
                let taken = taken.is_some_and(|t| repo.left_over(&branch, &t) == Ok(Some(0)));
                if let Err(e) = repo.delete_branch(&branch, taken) {
                    failures.push(format!("{branch} was not deleted: {e}"));
                }
            }
            failures
        });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let failures = task.await;
            this.update_in(cx, |this, window, cx| {
                // Each step that failed is told; the others stay done (US3.5).
                for failure in failures {
                    crate::toast::show(crate::toast::Toast::error(failure), window, cx);
                }
                this.stop_session_runs(&id, cx);
                this.agents.update(cx, |a, cx| {
                    a.merged.remove(&id);
                    a.mark_done(&id, cx);
                });
                this.compare_session_changed(&id, window, cx);
                this.sync_git(window, cx);
            })
            .ok();
        })
    }

    /// Reopen of a session whose worktree is gone (`065` US3.6): the
    /// worktree again from its branch, set up as a new one.
    pub(crate) fn reopen_worktree(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use coris_git::Repository as _;
        let Some(info) = self.agents.read(cx).session(id).map(|s| s.info.clone()) else {
            return;
        };
        let SessionWorkdir::Worktree {
            project,
            worktree,
            branch,
            ..
        } = info.workdir.clone()
        else {
            return;
        };
        if !self.state.is_trusted(&project).unwrap_or(false) {
            let name = project
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let id = id.clone();
            let words = crate::dialog::trust_git(&name);
            let then = Rc::new(
                move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    this.reopen_worktree(&id, window, cx)
                },
            );
            return self.ask_trust(vec![project], words, then, window, cx);
        }
        let (p, w, b) = (project.clone(), worktree.clone(), branch.clone());
        let task = cx.background_executor().spawn(async move {
            if let Some(parent) = w.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            coris_git::GitRepository::open(&p)
                .and_then(|repo| repo.attach_worktree(&w, &b))
                .map_err(|e| e.to_string())
        });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    // The user wants it back: never swept away again.
                    this.agents.update(cx, |a, _| {
                        a.reopened.insert(id.clone());
                    });
                    this.sync_git(window, cx);
                    let setup = this.plan_setup(&info.folder, &info.workdir);
                    this.agents.update(cx, |a, cx| {
                        if let Some(view) = a.session_mut(&id) {
                            view.setup = setup;
                        }
                        cx.notify();
                    });
                    this.begin_setup(std::slice::from_ref(&id), window, cx);
                }
                Err(reason) => crate::toast::show(
                    crate::toast::Toast::error(format!(
                        "The worktree could not be made again from {branch}: {reason}"
                    )),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

/// What archiving finds of a worktree and its branch.
struct Standing {
    /// When the base took the branch in.
    when: Option<i64>,
    /// The commits its merged pull request did not take.
    left: Option<usize>,
    /// Of the worktree, when it is still there.
    size: Option<u64>,
    /// Files with changes in it.
    changed: usize,
}

impl Standing {
    fn merged(&self) -> bool {
        self.when.is_some() || self.left == Some(0)
    }
}

fn standing(
    project: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
    taken: Option<coris_git::CommitId>,
) -> Standing {
    use coris_git::Repository as _;
    let repo = coris_git::GitRepository::open(project).ok();
    let there = worktree.is_dir();
    Standing {
        when: repo
            .as_ref()
            .and_then(|r| r.merged_at(branch, base).ok())
            .flatten(),
        // A pull request that was squashed leaves the branch outside the
        // base; what counts is that it took all of it (`074` US4.4).
        left: repo
            .as_ref()
            .zip(taken)
            .and_then(|(r, taken)| r.left_over(branch, &taken).ok().flatten()),
        size: there.then(|| dir_size(worktree)),
        changed: match there {
            true => coris_git::changed_files(worktree).unwrap_or(0),
            false => 0,
        },
    }
}

/// A part of a split that "Archive Parts…" archives (`090`).
struct PartToArchive {
    id: SessionId,
    title: String,
    works: bool,
    runs: Vec<RunningCommand>,
    project: PathBuf,
    worktree: PathBuf,
    branch: String,
    base: String,
    /// The head its merged pull request took.
    taken: Option<coris_git::CommitId>,
}

impl PartToArchive {
    fn row(&self, found: &Standing) -> crate::dialog::ArchivePart {
        let (title, branch, base) = (&self.title, &self.branch, &self.base);
        let label = match (found.size.is_some(), found.merged()) {
            (true, true) => format!("{title}: worktree and branch"),
            (true, false) => format!("{title}: worktree"),
            (false, true) => format!("{title}: branch"),
            (false, false) => title.clone(),
        };
        let mut note = match (found.changed, found.merged()) {
            (0, true) => format!("{branch} is merged into {base}"),
            (0, false) => format!("{branch} is not merged, the branch stays"),
            (1, _) => "1 uncommitted file would be lost".to_owned(),
            (n, _) => format!("{n} uncommitted files would be lost"),
        };
        if let Some(size) = found.size {
            note.push_str(&format!(" \u{b7} {}", size_text(size)));
        }
        if self.works {
            note.push_str(". It is working. The turn is stopped.");
        }
        crate::dialog::ArchivePart {
            label: label.into(),
            note: note.into(),
            can: found.size.is_some() || found.merged(),
            ticked: found.changed == 0,
        }
    }
}

/// The bytes of the files under `dir`; links are not followed.
pub(crate) fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// "412 MB".
pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < UNITS.len() {
        value /= 1000.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// "2 hours ago" for Unix seconds `at`.
pub(crate) fn ago(at: i64) -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let secs = (now - at).max(0);
    let (n, unit) = match secs {
        0..60 => return "just now".into(),
        60..3600 => (secs / 60, "minute"),
        3600..86_400 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The card above the composer while the worktree is set up (US1.2–1.5).
pub(crate) fn setup_card(
    setup: &SetupView,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    let (at, of) = setup.setup.position();
    let done = setup.setup.is_done();
    let secs = setup.started.elapsed().as_secs();
    let elapsed = coris_project::tasks::runs::duration_text(secs);
    let status = if setup.asking {
        "waiting for your answer".to_owned()
    } else if done {
        "done".to_owned()
    } else {
        format!("step {at} of {of} \u{b7} {elapsed}")
    };
    let failed = setup.setup.failed();
    let running = setup
        .setup
        .steps
        .iter()
        .any(|s| s.state == StepState::Running);
    let (retry, skip, stop, trust, close) = (
        sid.clone(),
        sid.clone(),
        sid.clone(),
        sid.clone(),
        sid.clone(),
    );
    div()
        .id("setup-card")
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_8))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .p(size(theme::SPACE_10))
                .rounded(size(theme::RADIUS_INPUT))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .text_size(theme::text(theme::TEXT_SM))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(if done {
                                    "Worktree set up"
                                } else {
                                    "Setting up the worktree"
                                }),
                        )
                        .child(
                            div()
                                .id("setup-status")
                                .flex_1()
                                .text_color(color(theme::SUBTLE))
                                .child(status)
                                .test_support(),
                        )
                        .when(done, |b| {
                            b.child(
                                div()
                                    .id("setup-close")
                                    .cursor_pointer()
                                    .child(codicon(
                                        Codicon::Close,
                                        theme::ICON_SIZE_SMALL,
                                        theme::MUTED,
                                    ))
                                    .on_click(act(shell, move |this, _, cx| {
                                        this.dismiss_setup(&close, cx)
                                    }))
                                    .test_support(),
                            )
                        }),
                )
                .children(setup.setup.steps.iter().enumerate().map(|(i, step)| {
                    let (mark, tint) = match step.state {
                        StepState::Done => ("\u{2713}", theme::SUCCESS),
                        StepState::Running => ("\u{203a}", theme::FOREGROUND_BRIGHT),
                        StepState::Failed => ("\u{2717}", theme::DANGER),
                        StepState::Skipped => ("\u{2013}", theme::SUBTLE),
                        StepState::Pending => ("\u{b7}", theme::SUBTLE),
                    };
                    let open = setup.open_log == Some(i);
                    let toggle = sid.clone();
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(eid("setup-step", i))
                                .flex()
                                .gap(size(theme::SPACE_6))
                                .cursor_pointer()
                                .text_color(color(tint))
                                .child(mark)
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(theme::code(theme::TEXT_SM))
                                        .child(step.line()),
                                )
                                .on_click(act(shell, move |this, _, cx| {
                                    this.toggle_setup_log(&toggle, i, cx)
                                }))
                                .test_support(),
                        )
                        .when(open && !step.log.is_empty(), |b| {
                            let tail: Vec<&str> = step.log.lines().rev().take(40).collect();
                            let text: Vec<&str> = tail.into_iter().rev().collect();
                            b.child(
                                div()
                                    .id(eid("setup-log", i))
                                    .mt(size(theme::SPACE_4))
                                    .p(size(theme::SPACE_6))
                                    .rounded(size(theme::RADIUS_BUTTON))
                                    .bg(color(theme::SUNKEN))
                                    .font_family(mono.clone())
                                    .text_size(theme::code(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child(text.join("\n"))
                                    .test_support(),
                            )
                        })
                }))
                .when(setup.setup.commands_skipped, |b| {
                    b.child(
                        div()
                            .id("setup-skipped")
                            .flex()
                            .gap(size(theme::SPACE_8))
                            .text_color(color(theme::WARNING))
                            .child(if setup.untrusted {
                                "Commands skipped: the folder is not trusted."
                            } else {
                                "Setup commands skipped."
                            })
                            .when(setup.untrusted, |b| {
                                b.child(
                                    div()
                                        .id("setup-trust")
                                        .cursor_pointer()
                                        .text_color(color(theme::PRIMARY))
                                        .child("Trust folder")
                                        .on_click(act(shell, move |this, window, cx| {
                                            this.trust_for_setup(&trust, window, cx)
                                        }))
                                        .test_support(),
                                )
                            })
                            .test_support(),
                    )
                })
                .when(failed.is_some() || running, |b| {
                    b.child(
                        div()
                            .flex()
                            .gap(size(theme::SPACE_12))
                            .when(failed.is_some(), |b| {
                                b.child(
                                    div()
                                        .id("setup-retry")
                                        .cursor_pointer()
                                        .text_color(color(theme::PRIMARY))
                                        .child("Retry")
                                        .on_click(act(shell, move |this, window, cx| {
                                            this.retry_setup(&retry, window, cx)
                                        }))
                                        .test_support(),
                                )
                                .child(
                                    div()
                                        .id("setup-skip")
                                        .cursor_pointer()
                                        .text_color(color(theme::PRIMARY))
                                        .child("Skip")
                                        .on_click(act(shell, move |this, window, cx| {
                                            this.skip_setup(&skip, window, cx)
                                        }))
                                        .test_support(),
                                )
                            })
                            .when(running && setup.stopper.is_some(), |b| {
                                b.child(
                                    div()
                                        .id("setup-stop")
                                        .cursor_pointer()
                                        .text_color(color(theme::PRIMARY))
                                        .child("Stop")
                                        .on_click(act(shell, move |this, _, cx| {
                                            this.stop_setup(&stop, cx)
                                        }))
                                        .test_support(),
                                )
                            }),
                    )
                }),
        )
        .test_support()
        .into_any_element()
}

/// Measures the room the header leaves the title, which decides the form of
/// the chip (`088` US1.2).
pub(crate) fn measure_header(
    id: &SessionId,
    shell: &WeakEntity<Shell>,
) -> impl gpui_kit::IntoElement + use<> {
    let (shell, id) = (shell.clone(), id.clone());
    canvas(
        move |bounds, _, cx| {
            let room = bounds.size.width;
            // A notify raised while painting is lost; apply it after the frame.
            cx.defer(move |cx| {
                shell
                    .update(cx, |this, cx| this.set_run_narrow(&id, room, cx))
                    .ok();
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// What the header's chip shows of a session.
pub(crate) struct RunView {
    pub config: WorktreeConfig,
    pub runs: Vec<RunningCommand>,
    /// The menu, while it is open.
    pub menu: Option<FocusHandle>,
    /// The words are in the menu, for want of room.
    pub narrow: bool,
}

/// Run in the session header, or what runs in the session's working copy
/// (`065` US2.1, 2.4; `088` US1), with its menu.
pub(crate) fn run_control(
    info: &coris_agent::SessionInfo,
    view: &RunView,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let shell = cx.entity().downgrade();
    let workdir = info.workdir.dir();
    let (own, others): (Vec<&RunningCommand>, Vec<_>) =
        view.runs.iter().partition(|r| r.workdir == workdir);
    let control = match own.iter().find(|r| r.listening).or(own.first()) {
        Some(run) => chip(info, run, own.len(), view, &shell),
        None => run_button(info, &view.config, &shell),
    };
    let menu = (view.menu.as_ref()).map(|focus| menu(info, view, &own, &others, focus, &shell));
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .child(control)
        .children(menu)
        .into_any_element()
}

fn frame() -> Div {
    div()
        .h(theme::room(22., theme::TEXT_SM))
        .flex()
        .items_center()
        .rounded(size(5.))
        .border_1()
        .whitespace_nowrap()
        .text_size(theme::text(theme::TEXT_SM))
}

fn run_button(
    info: &coris_agent::SessionInfo,
    config: &WorktreeConfig,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let (press, chevron) = (info.id.clone(), info.id.clone());
    frame()
        .id("run-button")
        .role(Role::Button)
        .aria_label("Run")
        .tab_index(0)
        .px(size(theme::SPACE_8))
        .gap(size(theme::SPACE_6))
        .border_color(color(theme::BORDER_STRONG))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::RunAll,
            theme::ICON_SIZE_SMALL,
            theme::SUCCESS,
        ))
        .child("Run")
        .when(config.run.len() == 1, |b| {
            b.child(
                div()
                    .id("run-chevron")
                    .child(codicon(
                        Codicon::ChevronDown,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .on_click(act(shell, move |this, window, cx| {
                        cx.stop_propagation();
                        this.toggle_run_menu(&chevron, window, cx)
                    }))
                    .test_support(),
            )
        })
        .on_click(act(shell, move |this, window, cx| {
            this.press_run(&press, window, cx)
        }))
        .test_support()
        .into_any_element()
}

/// What runs: "web :5173", "Check in Browser", "Stop"; without the room for
/// the words, or with more than one command, "\u{25be}" for the last two.
fn chip(
    info: &coris_agent::SessionInfo,
    run: &RunningCommand,
    count: usize,
    view: &RunView,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    // The first part has no line before it.
    let part = |id: &'static str, name: String, first: bool| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .h_full()
            .px(size(theme::SPACE_8))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_5))
            .border_color(color(theme::RUN_BORDER))
            .when(!first, |p| p.border_l_1())
            .cursor_pointer()
            .hover(|p| p.bg(color(theme::ELEVATED)))
            .focus_visible(|p| p.bg(color(theme::SELECTED)))
    };
    let name = div()
        .max_w(size(theme::RUN_NAME_WIDTH))
        .truncate()
        .child(run.name.clone());
    let port = match count {
        1 => format!(":{}", run.port),
        _ => format!(":{} +{}", run.port, count - 1),
    };
    let first = if run.listening {
        let url = run.url();
        part("run-open", format!("{} {port}", run.name), true)
            .text_color(color(theme::SUCCESS))
            .child(crate::widgets::dot(theme::SUCCESS, 7.))
            .child(name)
            .child(port)
            .child(codicon(
                Codicon::LinkExternal,
                theme::TEXT_XS,
                theme::SUCCESS,
            ))
            .on_click(move |_: &ClickEvent, _, cx| cx.open_url(&url))
            .test_support()
            .into_any_element()
    } else {
        div()
            .id("run-starting")
            .aria_label(format!("{} is starting", run.name))
            .px(size(theme::SPACE_8))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_5))
            .text_color(color(theme::MUTED))
            .child(crate::widgets::spinning(
                codicon(Codicon::Loading, theme::ICON_SIZE_SMALL, theme::MUTED),
                "run-starting-spinner",
            ))
            .child(name)
            .child("\u{b7} starting\u{2026}")
            .test_support()
            .into_any_element()
    };
    let words = count == 1 && !(view.narrow && run.listening);
    let idle = view.config.run.iter().any(|(name, _)| {
        let workdir = info.workdir.dir();
        !(view.runs.iter()).any(|r| r.workdir == workdir && r.name == *name)
    });
    let (check, stop, more) = (info.id.clone(), run.terminal, info.id.clone());
    let port = run.port;
    frame()
        .id("run-running")
        .border_color(color(theme::RUN_BORDER))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .overflow_hidden()
        .child(first)
        .when(words && run.listening, |c| {
            c.child(
                part("run-check", CHECK.into(), false)
                    .child(CHECK)
                    .on_click(act(shell, move |this, window, cx| {
                        this.check_in_browser(&check, port, window, cx)
                    }))
                    .test_support(),
            )
        })
        .when(words, |c| {
            c.child(
                part("run-stop", format!("Stop {}", run.name), false)
                    .child("Stop")
                    .on_click(act(shell, move |this, _, cx| {
                        this.stop_run_command(stop, cx)
                    }))
                    .test_support(),
            )
        })
        .when(!words || idle, |c| {
            c.child(
                part("run-more", "More for this app".into(), false)
                    .px(size(theme::SPACE_5))
                    .when(view.menu.is_some(), |p| p.bg(color(theme::SELECTED)))
                    .child(codicon(
                        Codicon::ChevronDown,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .on_click(act(shell, move |this, window, cx| {
                        this.toggle_run_menu(&more, window, cx)
                    }))
                    .test_support(),
            )
        })
        .test_support()
        .into_any_element()
}

/// The name of the check, in the chip, its menu and the Session menu.
pub(crate) const CHECK: &str = "Check in Browser";

/// The menu of the chip or of Run: what runs here and what can be done with
/// it, what can be started, and what runs in the folder's other working
/// copies (`065` US2.5).
fn menu(
    info: &coris_agent::SessionInfo,
    view: &RunView,
    own: &[&RunningCommand],
    others: &[&RunningCommand],
    focus: &FocusHandle,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let sid = &info.id;
    let item = |id: String, icon: Codicon, label: String, hint: String| {
        crate::graph_view::menu_item(id, String::new(), false)
            .role(Role::MenuItem)
            .aria_label(label.clone())
            .tab_index(0)
            .focus_visible(|i| i.bg(color(theme::SELECTED)))
            .gap(size(theme::SPACE_10))
            .whitespace_nowrap()
            .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
            .child(div().min_w_0().truncate().child(label))
            .child(div().flex_1())
            .child(div().text_color(color(theme::MUTED)).child(hint))
    };
    let title = |text: String| {
        div()
            .px(size(theme::SPACE_10))
            .pt(size(theme::SPACE_6))
            .truncate()
            .text_color(color(theme::SUBTLE))
            .child(text)
    };
    let mut list = div()
        .id("run-menu")
        .role(Role::Menu)
        .aria_label("Run")
        .track_focus(focus)
        .absolute()
        .right_0()
        .top(size(26.))
        .w(size(theme::MENU_WIDTH * 1.4))
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_POPOVER))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND));
    for run in own {
        let port = run.port;
        if own.len() > 1 {
            list = list.child(title(run.name.clone()));
        }
        if run.listening {
            let (url, check, close) = (run.url(), sid.clone(), sid.clone());
            list = list
                .child(
                    item(
                        format!("run-menu-open-{port}"),
                        Codicon::LinkExternal,
                        "Open in Your Browser".into(),
                        format!(":{port}"),
                    )
                    .on_click(act(shell, move |this, window, cx| {
                        this.close_run_menu(&close, window, cx);
                        cx.open_url(&url);
                    }))
                    .test_support(),
                )
                .child(
                    item(
                        format!("run-menu-check-{port}"),
                        Codicon::Globe,
                        CHECK.into(),
                        "by the agent".into(),
                    )
                    .on_click(act(shell, move |this, window, cx| {
                        this.close_run_menu(&check, window, cx);
                        this.check_in_browser(&check, port, window, cx);
                    }))
                    .test_support(),
                );
        }
        let (stop, close) = (run.terminal, sid.clone());
        list = list.child(
            item(
                format!("run-menu-stop-{port}"),
                Codicon::DebugStop,
                "Stop".into(),
                String::new(),
            )
            .on_click(act(shell, move |this, window, cx| {
                this.close_run_menu(&close, window, cx);
                this.stop_run_command(stop, cx);
            }))
            .test_support(),
        );
    }
    let idle = (view.config.run.iter()).filter(|(name, _)| !own.iter().any(|r| r.name == *name));
    for (name, command) in idle {
        let (sid, name2) = (sid.clone(), name.clone());
        list = list.child(
            item(
                format!("run-menu-{name}"),
                Codicon::RunAll,
                format!("{name} \u{b7} {command}"),
                String::new(),
            )
            .on_click(act(shell, move |this, window, cx| {
                this.run_command(&sid, &name2, window, cx)
            }))
            .test_support(),
        );
    }
    if !others.is_empty() {
        list = list.child(title("Running".into()));
        for (i, run) in others.iter().enumerate() {
            list = list.child(
                div()
                    .id(eid("run-menu-running", i))
                    .px(size(theme::SPACE_10))
                    .py(size(theme::SPACE_2))
                    .flex()
                    .gap(size(theme::SPACE_6))
                    .child(
                        div()
                            .text_color(color(theme::MUTED))
                            .child(run.place.clone()),
                    )
                    .child(format!("{} :{}", run.name, run.port))
                    .test_support(),
            );
        }
    }
    let edit = sid.clone();
    list = list.child(
        item(
            "run-menu-edit".into(),
            Codicon::Edit,
            "Edit run commands\u{2026}".into(),
            String::new(),
        )
        .on_click(act(shell, move |this, window, cx| {
            this.edit_run_commands(&edit, window, cx)
        }))
        .test_support(),
    );
    deferred(list.test_support()).into_any_element()
}

/// Archive in the header of a merged worktree session (US3.1).
pub(crate) fn archive_button(id: &SessionId, cx: &mut Context<Shell>) -> AnyElement {
    let shell = cx.entity().downgrade();
    let id = id.clone();
    div()
        .id("archive-button")
        .h(theme::room(22., theme::TEXT_SM))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .rounded(size(5.))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child("Archive")
        .on_click(act(&shell, move |this, window, cx| {
            this.archive_session(&id, window, cx)
        }))
        .test_support()
        .into_any_element()
}

/// Over the composer of a session whose worktree is gone (US3.6).
pub(crate) fn reopen_banner(id: &SessionId, branch: &str, cx: &mut Context<Shell>) -> AnyElement {
    let shell = cx.entity().downgrade();
    let id = id.clone();
    div()
        .id("worktree-gone")
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_8))
        .flex()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(format!("The worktree of {branch} was removed."))
        .child(
            div()
                .id("reopen-worktree")
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .child("Reopen")
                .on_click(act(&shell, move |this, window, cx| {
                    this.reopen_worktree(&id, window, cx)
                }))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use coris_agent::testing::{Script, Step};
    use coris_agent::{SessionId, SessionWorkdir};
    use gpui_kit::TestAppContext;

    use crate::agent_sessions::window_tests::{
        agents, git, open_with, pick, repo, selected, start, type_task, wait_idle, wait_until,
    };
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};

    pub(crate) fn settings(trees: &Path) -> String {
        format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees.display().to_string())
        )
    }

    /// A repository whose `.env` is ignored and whose config is `config`.
    pub(crate) fn project(proj: &Path, config: &str) {
        repo(proj);
        write(proj, ".gitignore", ".env\n");
        write(proj, ".env", "SECRET=1\n");
        write(proj, ".coris/worktree.toml", config);
        git(proj, &["add", "-A"]);
        git(
            proj,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-q",
                "-m",
                "config",
            ],
        );
    }

    fn prompts(log: &Script) -> Vec<String> {
        log.calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt:"))
            .collect()
    }

    /// A worktree session started with `task` from New session.
    pub(crate) fn start_on_worktree(cx: &mut TestAppContext, o: &Opened, task: &str) -> SessionId {
        click(cx, o.window, "new-session");
        pick(cx, o, "draft-agent", "draft-agent-fake");
        type_task(cx, o.window, task);
        click(cx, o.window, "draft-send");
        wait_until(cx, "the draft to become a session", |cx| {
            !present(cx, o.window, "new-session-draft")
        });
        selected(cx, o)
    }

    pub(crate) fn worktree_of(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> PathBuf {
        let agents = agents(cx, o);
        let workdir = cx.update(|cx| agents.read(cx).session(id).unwrap().info.workdir.clone());
        match workdir {
            SessionWorkdir::Worktree { worktree, .. } => worktree,
            other => panic!("a worktree session: {other:?}"),
        }
    }

    #[gpui_kit::test]
    fn a_new_worktree_is_set_up_before_the_first_message(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, &settings(&trees_path), |proj| {
            project(
                proj,
                "[setup]\ncopy = [\".env\"]\nrun = [\"read x < .env; echo \\\"$x\\\" > marker\"]\n",
            )
        });
        let id = start_on_worktree(cx, &o, "hello");
        // The commands are new: asked once, nothing sent meanwhile.
        wait_until(cx, "the question", |cx| {
            present(cx, o.window, "dialog-commands")
        });
        assert!(present(cx, o.window, "setup-card"));
        assert!(prompts(&log).is_empty());
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the first message", |_| !prompts(&log).is_empty());
        let tree = worktree_of(cx, &o, &id);
        assert_eq!(
            std::fs::read_to_string(tree.join(".env")).unwrap(),
            "SECRET=1\n"
        );
        assert_eq!(
            std::fs::read_to_string(tree.join("marker")).unwrap(),
            "SECRET=1\n"
        );
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "setup-card"));

        // Approved: the next worktree asks nothing.
        let second = start_on_worktree(cx, &o, "again");
        wait_until(cx, "the second message", |_| prompts(&log).len() == 2);
        assert!(worktree_of(cx, &o, &second).join("marker").exists());
    }

    #[gpui_kit::test]
    fn a_terminal_session_opens_its_cli_once_setup_is_done(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let o = open_with(cx, Script::new(), &settings(&trees_path), |proj| {
            project(proj, "[setup]\nrun = [\"echo ok > marker\"]\n")
        });
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-run", "draft-run-terminal");
        pick(cx, &o, "draft-where", "draft-where-worktree");
        type_task(cx, o.window, "hello");
        click(cx, o.window, "draft-send");
        wait_until(cx, "the question", |cx| {
            present(cx, o.window, "dialog-commands")
        });
        // Nothing opens while the commands wait for approval.
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 0);
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the CLI", |cx| {
            cx.update(|cx| o.shell.read(cx).terminals.tabs.len()) == 1
        });
        let id = selected(cx, &o);
        assert!(worktree_of(cx, &o, &id).join("marker").exists());
    }

    #[gpui_kit::test]
    fn a_failed_step_waits_for_retry_or_skip(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, &settings(&trees_path), |proj| {
            project(proj, "[setup]\ncopy = [\"missing.txt\"]\n")
        });
        let id = start_on_worktree(cx, &o, "hello");
        wait_until(cx, "the failure", |cx| present(cx, o.window, "setup-retry"));
        assert!(present(cx, o.window, "setup-log-0"));
        assert!(present(cx, o.window, "setup-skip"));
        assert!(prompts(&log).is_empty());
        click(cx, o.window, "setup-retry");
        wait_until(cx, "the failure again", |cx| {
            present(cx, o.window, "setup-retry")
        });
        click(cx, o.window, "setup-skip");
        wait_until(cx, "the message", |_| prompts(&log).len() == 1);
        wait_idle(cx, &o, &id);
    }

    #[gpui_kit::test]
    fn run_gives_each_working_copy_its_port_and_stop_ends_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| {
            project(proj, "[run]\napi = \"serve --port $PORT\"\n")
        });
        // The command's environment, as the terminal received it.
        let seen: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
        let record = seen.clone();
        let shell = o.shell.clone();
        cx.update(|cx| {
            shell.update(cx, |s, _| {
                let cat = crate::terminal_view::cat_factory();
                s.terminals.factory = Rc::new(move |command, size, palette, notify| {
                    record.borrow_mut().push(command.env.get("PORT").cloned());
                    cat(command, size, palette, notify)
                });
            })
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(present(cx, o.window, "run-button"));
        click(cx, o.window, "run-button");
        // One command starts at once, once approved.
        wait_until(cx, "the question", |cx| {
            present(cx, o.window, "dialog-commands")
        });
        click(cx, o.window, "dialog-confirm");
        let agents_entity = agents(cx, &o);
        wait_until(cx, "the run", |cx| {
            cx.update(|cx| !agents_entity.read(cx).runs.is_empty())
        });
        // The run's tab took the center: back to the chat.
        cx.update(|cx| shell.update(cx, |s, cx| s.select_center(crate::CenterTab::Chat, cx)));
        cx.run_until_parked();
        assert!(present(cx, o.window, "run-running"));
        let port = seen
            .borrow()
            .last()
            .cloned()
            .flatten()
            .expect("PORT is set");
        let runs = cx.update(|cx| agents_entity.read(cx).runs.clone());
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].port.to_string(), port);
        assert_eq!(label(cx, o.window, "run-starting"), "api is starting");
        let tab = cx.update(|cx| {
            shell
                .read(cx)
                .terminals
                .tabs
                .iter()
                .find(|t| t.id.0 == runs[0].terminal)
                .map(|t| t.label.to_string())
        });
        assert_eq!(tab.as_deref(), Some("Run"));
        click(cx, o.window, "run-stop");
        assert!(present(cx, o.window, "run-button"));
        assert!(cx.update(|cx| agents_entity.read(cx).runs.is_empty()));
    }

    fn restrict(cx: &mut TestAppContext, o: &Opened) {
        cx.update(|cx| {
            let state = &o.shell.read(cx).state;
            state.set_trusted(&o.proj(), false).unwrap()
        });
    }

    /// The question lists what the folder brings (`091` US1.1), and Cancel
    /// leaves it restricted.
    fn refuse(cx: &mut TestAppContext, o: &Opened) {
        assert!(present(cx, o.window, "brings-list"));
        click(cx, o.window, "dialog-cancel");
        assert!(!cx.update(|cx| o.shell.read(cx).is_trusted_folder(&o.proj())));
    }

    #[gpui_kit::test]
    fn a_restricted_folder_asks_before_its_worktree_and_its_commands(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let o = open_with(cx, Script::new(), &settings(&trees_path), |proj| {
            project(proj, "[setup]\nrun = [\"true\"]\n[run]\napi = \"serve\"\n")
        });
        restrict(cx, &o);
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        type_task(cx, o.window, "hello");
        click(cx, o.window, "draft-send");
        refuse(cx, &o);
        assert_eq!(std::fs::read_dir(&trees_path).unwrap().count(), 0);
        click(cx, o.window, "draft-send");
        click(cx, o.window, "dialog-confirm");
        // The commands are the next question.
        wait_until(cx, "the question", |cx| {
            present(cx, o.window, "dialog-commands")
        });
        click(cx, o.window, "dialog-skip");
        let id = selected(cx, &o);

        restrict(cx, &o);
        let ask = |cx: &mut TestAppContext, setup: bool| {
            crate::edit_commands::tests::act(cx, &o, |s, w, cx| match setup {
                true => s.trust_for_setup(&id, w, cx),
                false => s.run_command(&id, "api", w, cx),
            })
        };
        ask(cx, false);
        refuse(cx, &o);
        ask(cx, true);
        refuse(cx, &o);
        ask(cx, false);
        click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "dialog-commands"), "asked as before");
    }

    #[gpui_kit::test]
    fn without_run_commands_there_is_no_run_button(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |proj| {
            project(proj, "[setup]\ncopy = [\".env\"]\n")
        });
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        assert!(!present(cx, o.window, "run-button"));
    }

    #[gpui_kit::test]
    fn archive_removes_the_worktree_and_branch_and_reopen_brings_it_back(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, &settings(&trees_path), |proj| project(proj, ""));
        let id = start_on_worktree(cx, &o, "work");
        wait_idle(cx, &o, &id);
        let tree = worktree_of(cx, &o, &id);
        let agents_entity = agents(cx, &o);
        let branch = cx.update(|cx| {
            agents_entity
                .read(cx)
                .session(&id)
                .unwrap()
                .info
                .workdir
                .branch()
                .unwrap()
                .to_owned()
        });
        // The branch gets a commit and is merged into main.
        write(&tree, "done.txt", "x\n");
        git(&tree, &["add", "-A"]);
        git(
            &tree,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "commit",
                "-q",
                "-m",
                "work",
            ],
        );
        let proj = o.proj();
        git(
            &proj,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "merge",
                &branch,
            ],
        );
        cx.update(|cx| agents_entity.update(cx, |a, _| a.merged.insert(id.clone())));
        cx.run_until_parked();
        assert!(present(cx, o.window, "archive-button"));
        click(cx, o.window, "archive-button");
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-archive-merged")
        });
        assert!(present(cx, o.window, "dialog-archive-worktree"));
        assert!(present(cx, o.window, "dialog-archive-branch"));
        // Keep the branch, for Reopen.
        click(cx, o.window, "dialog-archive-branch");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the worktree gone", |_| !tree.exists());
        wait_until(cx, "done", |cx| {
            cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.done)
        });
        // The transcript stays; Reopen makes the worktree again.
        assert!(present(cx, o.window, "reopen-worktree"));
        restrict(cx, &o);
        click(cx, o.window, "reopen-worktree");
        refuse(cx, &o);
        click(cx, o.window, "reopen-worktree");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the worktree back", |_| tree.join("done.txt").exists());
    }

    #[gpui_kit::test]
    fn archive_of_an_unmerged_branch_keeps_it_and_dirty_files_unless_ticked(
        cx: &mut TestAppContext,
    ) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = open_with(cx, script, &settings(&trees_path), |proj| project(proj, ""));
        let id = start_on_worktree(cx, &o, "work");
        wait_idle(cx, &o, &id);
        let tree = worktree_of(cx, &o, &id);
        write(&tree, "draft.txt", "x\n");
        // Named in the same question (`073` FR-007).
        crate::background_tasks::tests::give_task(cx, &o, &id);
        let shell = o.shell.clone();
        let target = id.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| s.archive_session(&target, w, cx))
        });
        wait_until(cx, "the dialog", |cx| {
            present(cx, o.window, "dialog-archive-not-merged")
        });
        assert_eq!(
            label(cx, o.window, "dialog-tasks"),
            "1 background task will stop: pnpm dev."
        );
        assert!(!present(cx, o.window, "dialog-archive-branch"));
        let note = label(cx, o.window, "dialog-archive-worktree");
        assert_eq!(note, "Remove the worktree");
        click(cx, o.window, "dialog-confirm");
        let agents_entity = agents(cx, &o);
        wait_until(cx, "done", |cx| {
            cx.update(|cx| agents_entity.read(cx).session(&id).unwrap().info.done)
        });
        // Unticked by default: the changes stay.
        assert!(tree.join("draft.txt").exists());
    }
}
