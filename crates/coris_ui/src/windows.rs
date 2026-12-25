//! What is shared by every window of the app (`036-multi-window`): the one
//! state database connection, the list of open windows, the agents' quota
//! and the menus last sent. Each window's own state stays on its `Shell`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};

use coris_agent::{AccountState, Logins, QuotaPool};
use coris_workspace::local_history::{Limits, LocalHistory};
use coris_workspace::updates::{ApplyMode, UpdateState};
use coris_workspace::{OpenWindow, StateStore, Workspace, WorkspaceKey, user_data_dir};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, EntityId, Global, PathPromptOptions, SharedString,
    TaskExt as _, WeakEntity, Window,
};

use crate::Shell;
use crate::agent_sessions::AgentSessions;
use crate::dialog;
use crate::editing::Done;
use crate::menus::{
    InstallCommand, MenusSent, NewWindow, OpenFolder, OpenRecentEntry, OpenSettingsPage,
    OpenWorkspace, Quit, UninstallCommand,
};
use crate::settings_view::{OpenSettings, SettingsSection};
use crate::startup::Boot;
use crate::update_model::UpdateModel;

/// The state database every window uses, opened once (research R4).
pub(crate) struct AppState {
    pub state: Rc<StateStore>,
    /// The saves kept as local history (`034`), used off the UI thread.
    pub local_history: Arc<Mutex<LocalHistory>>,
    /// Where Coris installs agent adapters (`027` R12).
    pub agents_dir: PathBuf,
    /// Where the Untitled workspaces are kept (`060`).
    pub untitled_dir: PathBuf,
    /// Things that went wrong while starting, for the first window's banner.
    pub notices: RefCell<Vec<String>>,
}

impl Global for AppState {}

impl AppState {
    /// Opens `state.sqlite3` in the user data directory; when it cannot be
    /// opened, recent workspaces and layouts are kept for this run only.
    pub fn open() -> Self {
        let mut notices = Vec::new();
        let state = match StateStore::open(&user_data_dir()) {
            Ok(state) => state,
            Err(e) => {
                notices.push(format!("Recent workspaces and layout won't be saved: {e}"));
                StateStore::in_memory()
            }
        };
        let history = LocalHistory::open(&user_data_dir(), Limits::default()).unwrap_or_else(|e| {
            notices.push(format!("Local history won't be kept: {e}"));
            LocalHistory::in_memory(Limits::default())
        });
        Self {
            state: Rc::new(state),
            local_history: Arc::new(Mutex::new(history)),
            agents_dir: user_data_dir().join("agents"),
            untitled_dir: user_data_dir().join("workspaces"),
            notices: RefCell::new(notices),
        }
    }
}

/// The actions that work with any window, or none (contracts/ui.md).
pub(crate) fn init(cx: &mut App) {
    cx.on_action(|_: &NewWindow, cx| new_window(cx));
    // From a key the focused window is being updated: quit asks each window
    // through its handle, so it waits until that update ends.
    cx.on_action(|_: &Quit, cx| cx.defer(quit));
    // With no window, the menus that open something open it in a new one;
    // with a window, its own handlers run first.
    cx.on_action(|_: &OpenFolder, cx| pick_folder_and_open(cx));
    cx.on_action(|_: &OpenWorkspace, cx| pick_file_and_open(cx));
    cx.on_action(|entry: &OpenRecentEntry, cx| {
        let path = cx
            .try_global::<MenusSent>()
            .and_then(|sent| sent.recent().get(entry.index))
            .map(|(_, path)| path.clone());
        if let Some(path) = path {
            open_in_new_window(path, cx);
        }
    });
    cx.on_action(|_: &OpenSettings, cx| {
        new_window_then(cx, |shell, _, cx| shell.open_settings(cx))
    });
    cx.on_action(|_: &InstallCommand, cx| {
        new_window_then(cx, |_, window, cx| crate::command_link::install(window, cx))
    });
    cx.on_action(|_: &UninstallCommand, cx| {
        new_window_then(cx, |_, window, cx| {
            crate::command_link::uninstall(window, cx)
        })
    });
    cx.on_action(|page: &OpenSettingsPage, cx| {
        let Some(section) = SettingsSection::ALL.get(page.index).copied() else {
            return;
        };
        new_window_then(cx, move |shell, window, cx| {
            shell.open_settings(cx);
            shell.select_settings_section(section, window, cx);
        })
    });
}

/// The Dock icon was clicked: with no window open, a welcome window opens
/// (macOS; `036` FR-012).
pub(crate) fn reopen(cx: &mut App) {
    if Windows::count(cx) == 0 {
        new_window(cx);
    }
}

/// A window on the welcome screen, then `then` on its shell.
fn new_window_then(
    cx: &mut App,
    then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) {
    let boot = Boot::welcome(cx.global::<AppState>());
    let opening = crate::open_main_window(boot, cx);
    cx.spawn(async move |cx| {
        let (handle, shell) = opening.await?;
        handle.update(cx, |_, window, cx| {
            shell.update(cx, |s, cx| then(s, window, cx))
        })
    })
    .detach_and_log_err(cx);
}

/// Opens `path` in a new window, or brings forward the window that already
/// shows it (`036` FR-004).
pub(crate) fn open_in_new_window(path: PathBuf, cx: &mut App) {
    if let Ok(workspace) = crate::startup::open_path(&path, &cx.global::<AppState>().untitled_dir)
        && let Some(key) = workspace.key()
        && Windows::bring_forward(&key, None, cx)
    {
        return;
    }
    let boot = Boot::open(path, cx.global::<AppState>());
    crate::open_main_window(boot, cx).detach_and_log_err(cx);
}

/// Opens `workspace` in a new window.
pub(crate) fn open_workspace_window(workspace: Workspace, cx: &mut App) -> crate::OpeningWindow {
    let boot = Boot::over(workspace, cx.global::<AppState>());
    crate::open_main_window(boot, cx)
}

/// The system dialog for a folder, then a new window.
fn pick_folder_and_open(cx: &mut App) {
    let state = cx.global::<AppState>().state.clone();
    let picked = crate::folder_dialog::pick(false, state, None, cx);
    cx.spawn(async move |cx| {
        if let Some(path) = picked.await.into_iter().next() {
            cx.update(|cx| open_in_new_window(path, cx));
        }
    })
    .detach();
}

/// The system dialog for a workspace file, then a new window.
fn pick_file_and_open(cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = rx.await
            && let Some(path) = paths.into_iter().next()
        {
            cx.update(|cx| open_in_new_window(path, cx));
        }
    })
    .detach();
}

/// File › New Window: a window on the welcome screen, in front.
pub(crate) fn new_window(cx: &mut App) {
    let boot = Boot::welcome(cx.global::<AppState>());
    crate::open_main_window(boot, cx).detach_and_log_err(cx);
}

/// Quit (⌘Q, Coris › Quit Coris, File › Exit): asks about the unsaved files
/// of each window in turn, then once about the running sessions and busy
/// terminals of all of them; Cancel at any step keeps every window open
/// (`036` FR-007). With no window it quits at once.
pub(crate) fn quit(cx: &mut App) {
    quit_flow(None, cx);
}

/// "Restart to update" (`045` FR-007, research R12): the quit flow, which
/// skips its question when nothing runs, then the helper in mode
/// `restart`.
pub(crate) fn restart_for_update(cx: &mut App) {
    let version = UpdateModel::global(cx).and_then(|m| match &m.read(cx).state {
        UpdateState::Ready { offer } => Some(SharedString::from(offer.version.clone())),
        _ => None,
    });
    if version.is_some() {
        quit_flow(version, cx);
    }
}

/// A quit that is being asked about. Whatever ends the questions without
/// quitting (Cancel, a dialog in the way, a setting that cannot be saved, a
/// helper that does not start) drops it, and the commands that came
/// meanwhile are answered then (`058` research R5).
pub(crate) struct Asking(futures::channel::mpsc::UnboundedSender<crate::commanding::Event>);

impl Drop for Asking {
    fn drop(&mut self) {
        let _ = self.0.unbounded_send(crate::commanding::Event::Resume);
    }
}

/// The quit being asked about, if any.
#[derive(Default)]
struct AskedQuit(Weak<Asking>);

impl Global for AskedQuit {}

/// The user is being asked whether to quit.
pub(crate) fn quit_is_asked(cx: &App) -> bool {
    cx.try_global::<AskedQuit>()
        .is_some_and(|asked| asked.0.strong_count() > 0)
}

#[derive(Clone)]
struct Quitting {
    /// The version a Restart installs.
    restart: Option<SharedString>,
    /// Kept by the questions' continuations.
    _asking: Rc<Asking>,
}

/// `restart` is the version a Restart installs.
fn quit_flow(restart: Option<SharedString>, cx: &mut App) {
    let windows = Windows::shells(cx);
    if windows.is_empty() {
        if start_update(restart.is_some(), cx).is_ok() {
            cx.quit();
        }
        return;
    }
    // Asked again while its questions are up: still the same quit.
    let asked = cx.default_global::<AskedQuit>().0.upgrade();
    let asking = asked.unwrap_or_else(|| {
        let asking = Rc::new(Asking(crate::commanding::sender(cx)));
        cx.set_global(AskedQuit(Rc::downgrade(&asking)));
        asking
    });
    let quitting = Quitting {
        restart,
        _asking: asking,
    };
    // A window with a dialog open comes forward first; quitting waits for
    // it, so no dialog is hidden by another (spec Edge Cases).
    for (handle, _) in &windows {
        let open = handle
            .update(cx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap_or(false);
        if open {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .ok();
            return;
        }
    }
    quit_step(Rc::new(windows), 0, quitting, cx);
}

/// Starts the helper as Coris quits: mode `restart` for "Restart to
/// update", mode `quit` for a Quit with an update ready, which only the
/// user's Update downloads (`045` FR-007, `047`). Only a failed Restart is
/// an error: a Quit goes on, and the update stays ready for the next start.
fn start_update(restart: bool, cx: &mut App) -> Result<(), String> {
    let Some(model) = UpdateModel::global(cx) else {
        return Ok(());
    };
    if restart {
        return match model.read(cx).apply_at_exit(ApplyMode::Restart) {
            Ok(true) => Ok(()),
            Ok(false) => Err("no update is ready".into()),
            Err(error) => Err(error),
        };
    }
    let _ = model.read(cx).apply_at_exit(ApplyMode::Quit);
    Ok(())
}

/// Asks about the unsaved files of window `index`, then goes on.
fn quit_step(
    windows: Rc<Vec<(AnyWindowHandle, Entity<Shell>)>>,
    index: usize,
    quitting: Quitting,
    cx: &mut App,
) {
    let Some((handle, shell)) = windows.get(index).cloned() else {
        return quit_after_files(quitting, cx);
    };
    let next = windows.clone();
    let done: Done = Rc::new(move |_, _, cx| {
        let (next, quitting) = (next.clone(), quitting.clone());
        // Not inside the window that was just asked.
        cx.defer(move |cx| quit_step(next, index + 1, quitting, cx));
    });
    handle
        .update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.resolve_unsaved_in_front(done, window, cx)
            })
        })
        .ok();
}

/// Every window's files are settled: one question, which names what still
/// runs (`036` FR-007). With nothing running, "Don't ask again" may have
/// turned it off; a Restart does not ask then, whatever it says.
fn quit_after_files(quitting: Quitting, cx: &mut App) {
    let mut running = dialog::Running::default();
    let mut ask = quitting.restart.is_none();
    for (_, shell) in Windows::shells(cx) {
        let shell = shell.read(cx);
        running.add(shell.running(cx));
        ask &= shell.settings.resolve(None).startup.confirm_quit;
    }
    if !ask && running.is_empty() {
        return finish_quit(quitting, cx);
    }
    let Some((handle, shell)) = Windows::shells(cx)
        .into_iter()
        .find(|(handle, _)| Some(*handle) == cx.active_window())
        .or_else(|| Windows::shells(cx).into_iter().next())
    else {
        return finish_quit(quitting, cx);
    };
    handle
        .update(cx, |_, window, cx| {
            dialog::quit(
                running,
                quitting.restart.clone(),
                Rc::new(move |dont_ask, window, cx| {
                    if dont_ask {
                        let written = shell.update(cx, |shell, _| {
                            shell.settings.write(
                                coris_settings::Scope::User,
                                "startup.confirm_quit",
                                false.into(),
                            )
                        });
                        // Not saved: the window stays, so the user sees why
                        // and quits again.
                        if let Err(error) = written {
                            crate::toast::show(
                                crate::toast::Toast::error(format!(
                                    "Could not save Don't ask again: {error}"
                                )),
                                window,
                                cx,
                            );
                            return;
                        }
                    }
                    let quitting = quitting.clone();
                    cx.defer(move |cx| finish_quit(quitting, cx))
                }),
                window,
                cx,
            )
        })
        .ok();
}

/// Remembers the windows to reopen, saves and stops every window's
/// sessions, and quits (research R6 step 1, R9). A Restart whose helper
/// cannot start says why and keeps everything running.
fn finish_quit(quitting: Quitting, cx: &mut App) {
    if let Err(error) = start_update(quitting.restart.is_some(), cx) {
        if let Some((handle, _)) = Windows::shells(cx).into_iter().next() {
            handle
                .update(cx, |_, window, cx| {
                    crate::toast::show(
                        crate::toast::Toast::error(format!("Could not restart to update: {error}")),
                        window,
                        cx,
                    )
                })
                .ok();
        }
        return;
    }
    let open = Windows::open_windows(cx);
    if let Some(app) = cx.try_global::<AppState>() {
        let _ = app.state.save_open_windows(&open);
    }
    // Front to back: the front window is the one closed last (`044`).
    for (index, (_, shell)) in Windows::shells(cx).into_iter().enumerate() {
        shell.update(cx, |shell, cx| {
            shell.stop_agents(cx);
            shell.save_layout(cx);
            if index == 0 {
                shell.save_last_window();
            }
        });
    }
    // Their tabs close with Coris (`058` US6.5). The quit stays asked, so
    // that no other command is taken: those start Coris again.
    crate::commanding::release_waiting(cx);
    std::mem::forget(quitting);
    cx.quit();
}

/// The last quota snapshot of each agent and when it came, in Unix
/// milliseconds (`027` FR-022): the agent's, so the same in every window.
#[derive(Default)]
pub(crate) struct AgentQuota(pub BTreeMap<String, (Vec<QuotaPool>, u64)>);

impl Global for AgentQuota {}

impl AgentQuota {
    pub fn get(agent_id: &str, cx: &App) -> Option<(Vec<QuotaPool>, u64)> {
        cx.try_global::<Self>()?.0.get(agent_id).cloned()
    }
}

/// Who each agent says is logged in, and what it offers around it (`085`):
/// the agent's, so the same in every window. In memory only (FR-010), and
/// gone when the agent's last process ends.
#[derive(Default)]
pub(crate) struct AgentAccount(BTreeMap<String, AgentLogin>);

impl Global for AgentAccount {}

#[derive(Clone)]
pub(crate) struct AgentLogin {
    pub state: AccountState,
    pub offers: Logins,
    /// The user logged out: an account still reported is a key that logging
    /// out does not remove.
    pub logged_out: bool,
    /// The processes that run, by their window's sessions and generation.
    processes: BTreeSet<(EntityId, u64)>,
}

impl AgentAccount {
    pub fn get<'a>(agent: &str, cx: &'a App) -> Option<&'a AgentLogin> {
        cx.try_global::<Self>()?.0.get(agent)
    }

    /// A process of `agent` is ready.
    pub fn ready(agent: &str, process: (EntityId, u64), offers: Logins, cx: &mut App) {
        let accounts = &mut cx.default_global::<Self>().0;
        let login = accounts
            .entry(agent.to_owned())
            .or_insert_with(|| AgentLogin {
                state: AccountState::NotReported,
                offers: Logins::default(),
                logged_out: false,
                processes: BTreeSet::new(),
            });
        login.offers = offers;
        login.processes.insert(process);
    }

    /// What `agent` holds now, changed by `f`; nothing without a process.
    pub fn change(agent: &str, f: impl FnOnce(&mut AgentLogin), cx: &mut App) {
        if let Some(login) = cx.default_global::<Self>().0.get_mut(agent) {
            f(login);
        }
        cx.refresh_windows();
    }

    pub fn ended(agent: &str, process: (EntityId, u64), cx: &mut App) {
        let accounts = &mut cx.default_global::<Self>().0;
        let Some(login) = accounts.get_mut(agent) else {
            return;
        };
        login.processes.remove(&process);
        if login.processes.is_empty() {
            accounts.remove(agent);
            cx.refresh_windows();
        }
    }
}

/// The open windows in opening order, and which workspace each shows
/// (research R5). A window's `Shell` announces its workspace when it
/// changes, so nothing here reads a `Shell` that may be mid-update.
#[derive(Default)]
pub(crate) struct Windows {
    open: Vec<Entry>,
    /// Last active first: the platform does not always know
    /// (`058` research R6).
    recent: Vec<AnyWindowHandle>,
}

impl Global for Windows {}

struct Entry {
    handle: AnyWindowHandle,
    shell: WeakEntity<Shell>,
    agents: WeakEntity<AgentSessions>,
    /// `None` for the welcome screen and for an unsaved workspace of
    /// several folders, which has no identity to save under.
    workspace: Option<(WorkspaceKey, PathBuf)>,
}

fn identity(workspace: &Workspace) -> Option<(WorkspaceKey, PathBuf)> {
    let path = workspace
        .file
        .clone()
        .or_else(|| workspace.projects.first().map(|p| p.root.clone()))?;
    Some((workspace.key()?, path))
}

impl Windows {
    /// A new window, last in the order.
    pub fn register(
        handle: AnyWindowHandle,
        shell: WeakEntity<Shell>,
        agents: &Entity<AgentSessions>,
        workspace: &Workspace,
        cx: &mut App,
    ) {
        let windows = cx.default_global::<Self>();
        windows.recent.insert(0, handle);
        windows.open.push(Entry {
            handle,
            shell,
            agents: agents.downgrade(),
            workspace: identity(workspace),
        });
    }

    /// `handle` became the active window.
    pub fn activated(handle: AnyWindowHandle, cx: &mut App) {
        let recent = &mut cx.default_global::<Self>().recent;
        recent.retain(|h| *h != handle);
        recent.insert(0, handle);
    }

    /// The open windows with their shells, last active first.
    pub fn by_activity(cx: &App) -> Vec<(AnyWindowHandle, Entity<Shell>)> {
        let Some(windows) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        let live: Vec<&Entry> = windows.live(cx).collect();
        let shown = windows.recent.iter().filter_map(|handle| {
            let entry = live.iter().find(|e| e.handle == *handle)?;
            Some((*handle, entry.shell.upgrade()?))
        });
        shown.collect()
    }

    /// The window of `shell` is open.
    pub fn is_open(shell: EntityId, cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|w| w.live(cx).any(|e| e.shell.entity_id() == shell))
    }

    /// The window of `shell` shows `workspace` from now on.
    pub fn announce(shell: EntityId, workspace: &Workspace, cx: &mut App) {
        if let Some(entry) = cx
            .default_global::<Self>()
            .open
            .iter_mut()
            .find(|e| e.shell.entity_id() == shell)
        {
            entry.workspace = identity(workspace);
        }
    }

    fn live<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a Entry> {
        let open = cx.windows();
        self.open.iter().filter(move |e| open.contains(&e.handle))
    }

    /// The window showing `key`, other than the one of `except`.
    pub fn showing(
        key: &WorkspaceKey,
        except: Option<EntityId>,
        cx: &App,
    ) -> Option<AnyWindowHandle> {
        cx.try_global::<Self>()?
            .live(cx)
            .filter(|e| Some(e.shell.entity_id()) != except)
            .find(|e| e.workspace.as_ref().is_some_and(|(k, _)| k == key))
            .map(|e| e.handle)
    }

    /// Brings the window showing `key`, other than `except`, to the front;
    /// false when no window shows it (FR-004).
    pub fn bring_forward(key: &WorkspaceKey, except: Option<EntityId>, cx: &mut App) -> bool {
        let Some(handle) = Self::showing(key, except, cx) else {
            return false;
        };
        handle
            .update(cx, |_, window, _| window.activate_window())
            .ok();
        true
    }

    /// The sessions running in the window showing `key`, for the welcome
    /// screen's chip (FR-013).
    pub fn running(key: &WorkspaceKey, cx: &App) -> u32 {
        let Some(windows) = cx.try_global::<Self>() else {
            return 0;
        };
        windows
            .live(cx)
            .find(|e| e.workspace.as_ref().is_some_and(|(k, _)| k == key))
            .and_then(|e| e.agents.upgrade())
            .map_or(0, |agents| agents.read(cx).live_count() as u32)
    }

    /// The open windows front to back, with their shells.
    pub(crate) fn shells(cx: &App) -> Vec<(AnyWindowHandle, Entity<Shell>)> {
        let Some(windows) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        let order = cx.window_stack().unwrap_or_else(|| cx.windows());
        let live: Vec<&Entry> = windows.live(cx).collect();
        order
            .into_iter()
            .filter_map(|handle| {
                let entry = live.iter().find(|e| e.handle == handle)?;
                Some((handle, entry.shell.upgrade()?))
            })
            .collect()
    }

    /// The agents of every open window.
    pub(crate) fn agents(cx: &App) -> Vec<Entity<AgentSessions>> {
        cx.try_global::<Self>()
            .into_iter()
            .flat_map(|windows| windows.live(cx))
            .filter_map(|e| e.agents.upgrade())
            .collect()
    }

    /// Brings the `index`th window in opening order to the front.
    pub fn activate_nth(index: usize, cx: &mut App) {
        let handle = cx
            .try_global::<Self>()
            .and_then(|w| w.live(cx).nth(index).map(|e| e.handle));
        if let Some(handle) = handle {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .ok();
        }
    }

    /// How many windows are open.
    pub fn count(cx: &App) -> usize {
        cx.try_global::<Self>().map_or(0, |w| w.live(cx).count())
    }

    /// The windows to reopen at the next start, in opening order, welcome
    /// windows left out; the active window is the focused one.
    pub fn open_windows(cx: &App) -> Vec<OpenWindow> {
        let Some(windows) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        let active = cx.active_window();
        windows
            .live(cx)
            .filter_map(|e| {
                let (key, path) = e.workspace.clone()?;
                Some(OpenWindow {
                    key,
                    path,
                    focused: Some(e.handle) == active,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use coris_agent::testing::{Script, Step};
    use coris_workspace::Workspace;
    use gpui_kit::component::Root;
    use gpui_kit::{Action as _, TestAppContext, WindowHandle};

    use super::*;
    use crate::agent_sessions::window_tests::{
        agents, open_second_with, open_with, start, state, wait_idle, wait_until,
    };
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{present, with};

    fn count(cx: &mut TestAppContext) -> usize {
        cx.update(|cx| Windows::count(cx))
    }

    /// The windows other than `known`, as `Root` handles.
    fn others(cx: &mut TestAppContext, known: &[WindowHandle<Root>]) -> Vec<WindowHandle<Root>> {
        cx.update(|cx| {
            cx.windows()
                .into_iter()
                .filter_map(|h| h.downcast::<Root>())
                .filter(|h| !known.contains(h))
                .collect()
        })
    }

    fn key_of(cx: &mut TestAppContext, o: &Opened) -> WorkspaceKey {
        cx.update(|cx| o.shell.read(cx).workspace.key().unwrap())
    }

    fn saved_ids(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let key = key_of(cx, o);
        cx.update(|cx| {
            o.shell
                .read(cx)
                .state
                .load_sessions(&key)
                .unwrap()
                .into_iter()
                .map(|s| s.id().to_owned())
                .collect()
        })
    }

    fn flush(cx: &mut TestAppContext, o: &Opened) {
        let shell = o.shell.clone();
        cx.update(|cx| shell.update(cx, |s, cx| s.flush_sessions(cx)));
    }

    #[gpui_kit::test]
    fn new_window_opens_the_welcome_screen_and_leaves_the_first_window_alone(
        cx: &mut TestAppContext,
    ) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let first_root = o.proj();
        assert_eq!(count(cx), 1);
        with(cx, o.window, |w, cx| {
            w.dispatch_action(crate::menus::NewWindow.boxed_clone(), cx)
        });
        cx.run_until_parked();
        assert_eq!(count(cx), 2);
        let new = others(cx, &[o.window]);
        assert_eq!(new.len(), 1);
        assert!(present(cx, new[0], "welcome"));
        // The first window keeps its folder.
        assert!(!present(cx, o.window, "welcome"));
        cx.update(|cx| assert_eq!(o.shell.read(cx).workspace.projects[0].root, first_root));
    }

    #[gpui_kit::test]
    fn windows_keep_their_own_sessions_terminals_and_saves(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        assert_eq!(count(cx), 2);
        let one = start(cx, &o1, "");
        wait_idle(cx, &o1, &one);
        let two = start(cx, &o2, "");
        wait_idle(cx, &o2, &two);
        // Each window lists its own session only.
        for (o, mine, other) in [(&o1, &one, &two), (&o2, &two, &one)] {
            let list = agents(cx, o);
            cx.update(|cx| {
                let sessions = list.read(cx).sessions();
                assert_eq!(sessions.len(), 1);
                assert_eq!(&sessions[0].info.id, mine);
                assert!(list.read(cx).session(other).is_none());
            });
        }
        // And saves it under its own workspace only (SC-002).
        flush(cx, &o1);
        flush(cx, &o2);
        assert_eq!(saved_ids(cx, &o1), std::slice::from_ref(&one.0));
        assert_eq!(saved_ids(cx, &o2), std::slice::from_ref(&two.0));
        // A terminal in each belongs to its window.
        for o in [&o1, &o2] {
            let shell = o.shell.clone();
            with(cx, o.window, |w, cx| {
                shell.update(cx, |s, cx| {
                    s.terminals.factory =
                        crate::terminal_view::program_factory("/bin/sh", &["-c", "exec cat"]);
                    s.new_terminal(w, cx)
                })
            });
        }
        cx.run_until_parked();
        for o in [&o1, &o2] {
            assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 1);
        }
    }

    #[gpui_kit::test]
    fn opening_a_folder_in_one_window_leaves_the_other_unchanged(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        let (root1, root2) = (o1.proj(), o2.proj());
        let other = o2.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let shell = o2.shell.clone();
        let target = other.clone();
        with(cx, o2.window, |w, cx| {
            shell.update(cx, |s, cx| {
                s.open_workspace(Workspace::single(target), w, cx)
            })
        });
        cx.run_until_parked();
        let shown = |cx: &mut TestAppContext, o: &Opened| {
            cx.update(|cx| o.shell.read(cx).workspace.projects[0].root.clone())
        };
        assert_eq!(shown(cx, &o1), root1);
        assert_ne!(shown(cx, &o2), root2);
    }

    #[gpui_kit::test]
    fn a_quota_reported_in_one_window_shows_in_the_other(cx: &mut TestAppContext) {
        let mut script = Script::new();
        script.quota = Some(vec![(
            "Plan usage".into(),
            vec![("5-hour limit".into(), 38, Some(8_040))],
        )]);
        let o1 = open_with(cx, script, "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        assert!(!present(cx, o2.window, "agent-usage-percent-fake"));
        let id = start(cx, &o1, "");
        wait_idle(cx, &o1, &id);
        wait_until(cx, "the quota", |cx| {
            present(cx, o1.window, "agent-usage-percent-fake")
        });
        wait_until(cx, "the quota in the other window", |cx| {
            present(cx, o2.window, "agent-usage-percent-fake")
        });
    }

    #[gpui_kit::test]
    fn trust_given_in_one_window_reaches_the_other_when_it_is_used(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        // The second window shows the same folder, as if opened by an older
        // build: what matters here is the shared state database.
        let user = o1.dir.path().join("user");
        let (window, shell) =
            crate::tests::open_second(cx, &o1.shell, Workspace::single(o1.proj()), &user);
        let o2 = Opened {
            window,
            shell,
            dir: tempfile::tempdir().unwrap(),
        };
        // `open_with` trusted the folder before the second window read it.
        assert_eq!(
            cx.update(|cx| o2.shell.read(cx).trusted_seen.clone()),
            [true]
        );
        let root = o1.proj();
        cx.update(|cx| o1.shell.read(cx).state.set_trusted(&root, false).unwrap());
        with(cx, o2.window, |w, _| w.activate_window());
        cx.run_until_parked();
        assert_eq!(
            cx.update(|cx| o2.shell.read(cx).trusted_seen.clone()),
            [false]
        );
    }

    #[gpui_kit::test]
    fn a_permission_request_belongs_to_its_windows_session(cx: &mut TestAppContext) {
        let script =
            Script::new().on_prompt("ask", vec![Step::ask_command("t", "ls"), Step::WaitCancel]);
        let o1 = open_with(cx, script, "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        let id = start(cx, &o1, "");
        wait_idle(cx, &o1, &id);
        crate::agent_sessions::window_tests::send(cx, &o1, &id, "ask");
        let list1 = agents(cx, &o1);
        wait_until(cx, "the request", |cx| {
            cx.update(|cx| list1.read(cx).waiting().len() == 1)
        });
        let list2 = agents(cx, &o2);
        cx.update(|cx| assert!(list2.read(cx).waiting().is_empty()));
        assert!(state(cx, &o1, &id).is_live_turn());
        // Opening the session from its notice brings its own window forward.
        let shell = o1.shell.clone();
        let target = id.clone();
        with(cx, o1.window, |w, cx| {
            shell.update(cx, |s, cx| {
                s.notice_action(crate::general_view::NoticeAction::Open(target), w, cx)
            })
        });
        cx.run_until_parked();
        assert!(with(cx, o1.window, |w, _| w.is_window_active()));
        assert!(!with(cx, o2.window, |w, _| w.is_window_active()));
    }
    /// Window 2 of `o1`'s state, on the welcome screen.
    fn open_welcome(cx: &mut TestAppContext, o1: &Opened) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let (window, shell) = crate::tests::open_second(
            cx,
            &o1.shell,
            Workspace::default(),
            &dir.path().join("user"),
        );
        Opened { window, shell, dir }
    }

    fn active(cx: &mut TestAppContext, o: &Opened) -> bool {
        with(cx, o.window, |w, _| w.is_window_active())
    }

    /// Window 1 is behind, window 2 asked: after `ask`, window 1 is in
    /// front, window 2 still shows the welcome screen, no window was added.
    fn assert_brought_forward(
        cx: &mut TestAppContext,
        o1: &Opened,
        o2: &Opened,
        ask: impl FnOnce(&mut TestAppContext, &Opened),
    ) {
        with(cx, o2.window, |w, _| w.activate_window());
        cx.run_until_parked();
        assert!(!active(cx, o1));
        ask(cx, o2);
        cx.run_until_parked();
        assert!(active(cx, o1), "the window showing it comes to the front");
        assert!(
            present(cx, o2.window, "welcome"),
            "the asking window is unchanged"
        );
        assert_eq!(count(cx), 2);
    }

    #[gpui_kit::test]
    fn opening_a_workspace_shown_elsewhere_brings_that_window_forward(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let a = o1.proj();
        // A folder, by Open Folder or Recent in the asking window.
        let o2 = open_welcome(cx, &o1);
        let path = a.clone();
        assert_brought_forward(cx, &o1, &o2, |cx, o2| {
            let shell = o2.shell.clone();
            with(cx, o2.window, |w, cx| {
                shell.update(cx, |s, cx| s.open_path_or_notify(&path, w, cx))
            });
        });
        // A row of the welcome screen's recent list.
        assert_brought_forward(cx, &o1, &o2, |cx, o2| {
            crate::git_panel::tests::click(cx, o2.window, "welcome-recent-0")
        });
        // Ctrl+Enter in the Recent quick pick.
        let path = a.clone();
        assert_brought_forward(cx, &o1, &o2, |cx, o2| {
            let shell = o2.shell.clone();
            with(cx, o2.window, |w, cx| {
                shell.update(cx, |s, cx| s.open_recent(path, true, w, cx))
            });
        });
        // Opening it again in its own window changes nothing.
        let shell = o1.shell.clone();
        let tabs = cx.update(|cx| o1.shell.read(cx).center);
        with(cx, o1.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_path_or_notify(&a, w, cx))
        });
        assert_eq!(count(cx), 2);
        assert_eq!(cx.update(|cx| o1.shell.read(cx).center), tabs);
    }

    #[gpui_kit::test]
    fn a_workspace_file_and_its_folder_are_two_workspaces(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let file = o1.dir.path().join("w.coris-workspace");
        let mut with_a = Workspace::single(o1.proj());
        with_a.save_as(&file).unwrap();
        let o2 = open_welcome(cx, &o1);
        let shell = o2.shell.clone();
        with(cx, o2.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_path_or_notify(&file, w, cx))
        });
        cx.run_until_parked();
        assert!(!present(cx, o2.window, "welcome"));
        assert_eq!(count(cx), 2);
        cx.update(|cx| {
            assert_eq!(o2.shell.read(cx).workspace.projects[0].root, o1.proj());
            assert_ne!(
                o2.shell.read(cx).workspace.key(),
                o1.shell.read(cx).workspace.key()
            );
        });
    }

    #[gpui_kit::test]
    fn a_recent_workspace_shows_the_sessions_running_in_its_window(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_welcome(cx, &o1);
        assert!(!present(cx, o2.window, "welcome-recent-0-running"));
        let id = start(cx, &o1, "");
        wait_idle(cx, &o1, &id);
        assert_eq!(
            crate::git_panel::tests::label(cx, o2.window, "welcome-recent-0-running"),
            "1 agent running"
        );
    }
    fn dispatch(cx: &mut TestAppContext, o: &Opened, action: impl gpui_kit::Action) {
        with(cx, o.window, move |w, cx| {
            w.dispatch_action(action.boxed_clone(), cx)
        });
        cx.run_until_parked();
    }

    fn open_rows(cx: &mut TestAppContext, o: &Opened) -> Vec<coris_workspace::OpenWindow> {
        cx.update(|cx| o.shell.read(cx).state.open_windows().unwrap())
    }

    /// Opens `name` in `o` and types into it, so it has unsaved changes.
    fn modify(cx: &mut TestAppContext, o: &Opened, name: &str) {
        let path = o.proj().join(name);
        std::fs::write(&path, "// a\n").unwrap();
        let shell = o.shell.clone();
        with(cx, o.window, |w, cx| {
            shell.update(cx, |s, cx| s.open_file(path, w, cx))
        });
        cx.run_until_parked();
        let crate::CenterTab::File(id) = cx.update(|cx| o.shell.read(cx).center) else {
            panic!("no file is shown");
        };
        let doc = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        gpui_kit::AppContext::update_window(cx, o.window.into(), |_, window, cx| {
            doc.update(cx, |d, cx| d.insert("// edit\n", window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    /// The index of the one window of `all` showing a dialog.
    fn asking(cx: &mut TestAppContext, all: &[&Opened]) -> usize {
        let asking: Vec<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, o)| present(cx, o.window, "dialog"))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(asking.len(), 1, "one window asks at a time");
        asking[0]
    }

    fn live(cx: &mut TestAppContext, o: &Opened, id: &coris_agent::SessionId) -> bool {
        let list = agents(cx, o);
        cx.update(|cx| {
            list.read(cx)
                .session(id)
                .is_some_and(|s| s.info.connected && !s.info.state.is_ended())
        })
    }

    #[gpui_kit::test]
    fn closing_a_window_asks_about_itself_only_and_the_last_one_is_remembered(
        cx: &mut TestAppContext,
    ) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        let one = start(cx, &o1, "");
        wait_idle(cx, &o1, &one);
        let two = start(cx, &o2, "");
        wait_idle(cx, &o2, &two);
        let (key1, key2) = (key_of(cx, &o1), key_of(cx, &o2));

        dispatch(cx, &o2, crate::menus::CloseWindow);
        assert!(present(cx, o2.window, "dialog-confirm"));
        assert!(
            !present(cx, o1.window, "dialog"),
            "the other window is not asked"
        );
        crate::git_panel::tests::click(cx, o2.window, "dialog-cancel");
        assert_eq!(count(cx), 2);
        assert!(live(cx, &o2, &two));

        dispatch(cx, &o2, crate::menus::CloseWindow);
        crate::git_panel::tests::click(cx, o2.window, "dialog-confirm");
        assert_eq!(count(cx), 1);
        // Its session was saved under its workspace; the other window's runs on.
        let state = cx.update(|cx| o1.shell.read(cx).state.clone());
        assert_eq!(state.load_sessions(&key2).unwrap().len(), 1);
        assert!(live(cx, &o1, &one));
        // A window that is not the last leaves nothing to reopen.
        assert!(open_rows(cx, &o1).is_empty());

        // The last one is remembered, with itself focused or not as active.
        dispatch(cx, &o1, crate::menus::CloseWindow);
        crate::git_panel::tests::click(cx, o1.window, "dialog-confirm");
        assert_eq!(count(cx), 0);
        let rows = state.open_windows().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, key1);
    }

    #[gpui_kit::test]
    fn quitting_asks_window_by_window_then_once_for_everything_that_runs(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        let one = start(cx, &o1, "");
        wait_idle(cx, &o1, &one);
        let two = start(cx, &o2, "");
        wait_idle(cx, &o2, &two);
        modify(cx, &o1, "a.rs");
        modify(cx, &o2, "a.rs");
        let all = [&o1, &o2];
        let (key1, key2) = (key_of(cx, &o1), key_of(cx, &o2));

        // The first window asks; a second Quit while it waits asks nothing new.
        cx.update(quit);
        cx.run_until_parked();
        let first = asking(cx, &all);
        cx.update(quit);
        cx.run_until_parked();
        assert_eq!(asking(cx, &all), first);
        crate::git_panel::tests::click(cx, all[first].window, "dialog-discard");
        // Then the second; Cancel there keeps every window open and running.
        let second = asking(cx, &all);
        assert_ne!(first, second);
        crate::git_panel::tests::click(cx, all[second].window, "dialog-cancel");
        assert_eq!(count(cx), 2);
        assert!(live(cx, &o1, &one) && live(cx, &o2, &two));
        assert!(open_rows(cx, &o1).is_empty());

        // Again, answered through: one question for both running sessions.
        cx.update(quit);
        cx.run_until_parked();
        for _ in 0..2 {
            let n = asking(cx, &all);
            crate::git_panel::tests::click(cx, all[n].window, "dialog-discard");
        }
        let n = asking(cx, &all);
        assert!(present(cx, all[n].window, "dialog-confirm"));
        crate::git_panel::tests::click(cx, all[n].window, "dialog-confirm");
        cx.run_until_parked();
        let state = cx.update(|cx| o1.shell.read(cx).state.clone());
        assert_eq!(state.load_sessions(&key1).unwrap().len(), 1);
        assert_eq!(state.load_sessions(&key2).unwrap().len(), 1);
        let rows = state.open_windows().unwrap();
        let keys: Vec<_> = rows.iter().map(|r| r.key.clone()).collect();
        assert_eq!(keys, [key1, key2]);
    }

    #[gpui_kit::test]
    fn the_quit_key_asks_from_the_chat_and_always_names_what_runs(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let o = open_with(cx, Script::new(), "", |_| {});
        let one = start(cx, &o, "");
        wait_idle(cx, &o, &one);
        let two = start(cx, &o, "");
        wait_idle(cx, &o, &two);
        // The focused composer is left behind by switching sessions.
        crate::agent_sessions::window_tests::focus_composer(cx, &o, &two);
        crate::git_panel::tests::click(cx, o.window, &format!("session-{}", one.0));
        with(cx, o.window, |w, cx| w.press(crate::menus::QUIT_KEY, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-confirm"));
        // Something runs: no box to stop asking.
        assert!(!present(cx, o.window, "dialog-dont-ask"));
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        // Turned off, it still asks while sessions run (`036` FR-007).
        o.shell.update(cx, |shell, _| {
            shell
                .settings
                .write(
                    coris_settings::Scope::User,
                    "startup.confirm_quit",
                    false.into(),
                )
                .unwrap();
        });
        with(cx, o.window, |w, cx| w.press(crate::menus::QUIT_KEY, cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-confirm"));
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
    }

    #[gpui_kit::test]
    fn quit_asks_with_nothing_running_until_dont_ask_again_is_ticked(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let o = open_with(cx, Script::new(), "", |_| {});
        let confirm_quit = |cx: &mut TestAppContext| {
            cx.update(|cx| o.shell.read(cx).settings.resolve(None).startup.confirm_quit)
        };
        // The action, which the key sends on macOS and the menu everywhere.
        let quit_key = |cx: &mut TestAppContext| {
            cx.dispatch_action(o.window.into(), Quit);
            cx.run_until_parked();
        };
        // Nothing runs, and it still asks; Cancel keeps the window.
        quit_key(cx);
        assert!(present(cx, o.window, "dialog-dont-ask"));
        // Nothing is lost, so Quit is the default (`013`): the ring is on it.
        let ring_on_quit = with(cx, o.window, |w, _| {
            w.find("dialog-ring")
                .bounds()
                .contains(&w.find("dialog-confirm").bounds().center())
        });
        assert!(ring_on_quit);
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        assert!(confirm_quit(cx));
        // Ticked and cancelled: nothing is saved.
        quit_key(cx);
        crate::git_panel::tests::click(cx, o.window, "dialog-dont-ask");
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        assert!(confirm_quit(cx));
        // Space unticks it again: confirmed, nothing is saved.
        quit_key(cx);
        crate::git_panel::tests::click(cx, o.window, "dialog-dont-ask");
        with(cx, o.window, |w, cx| w.press("space", cx));
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(confirm_quit(cx));
        // Ticked and confirmed: the next quit does not ask.
        quit_key(cx);
        crate::git_panel::tests::click(cx, o.window, "dialog-dont-ask");
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(!confirm_quit(cx));
        quit_key(cx);
        assert!(!present(cx, o.window, "dialog-confirm"));
    }

    #[gpui_kit::test]
    fn with_every_window_closed_the_app_opens_windows_again(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let path = o1.proj();
        gpui_kit::AppContext::update_window(cx, o1.window.into(), |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
        assert_eq!(count(cx), 0);
        // The Dock icon, then a recent workspace chosen from the menu.
        cx.update(reopen);
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        cx.update(reopen);
        assert_eq!(count(cx), 1, "a window is open: nothing more opens");
        cx.update(|cx| open_in_new_window(path.clone(), cx));
        cx.run_until_parked();
        assert_eq!(count(cx), 2);
        cx.update(|cx| open_in_new_window(path.clone(), cx));
        cx.run_until_parked();
        assert_eq!(count(cx), 2, "shown already: brought forward, not opened");
    }

    fn modes(started: &std::sync::Mutex<Vec<coris_workspace::updates::Pending>>) -> Vec<ApplyMode> {
        started.lock().unwrap().iter().map(|p| p.mode).collect()
    }

    fn confirm_quit(cx: &mut TestAppContext, o: &Opened) -> bool {
        cx.update(|cx| o.shell.read(cx).settings.resolve(None).startup.confirm_quit)
    }

    fn ready(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| {
            matches!(
                UpdateModel::global(cx).unwrap().read(cx).state,
                UpdateState::Ready { .. }
            )
        })
    }

    #[gpui_kit::test]
    fn a_restart_with_nothing_running_does_not_ask(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        assert!(confirm_quit(cx, &o));
        cx.update(restart_for_update);
        cx.run_until_parked();
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(modes(&started), [ApplyMode::Restart]);
        // A Restart never turns off the Quit question.
        assert!(confirm_quit(cx, &o));
    }

    #[gpui_kit::test]
    fn a_restart_with_a_running_agent_asks_without_dont_ask_again(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let one = start(cx, &o, "");
        wait_idle(cx, &o, &one);
        let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        cx.update(restart_for_update);
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-confirm"));
        assert!(!present(cx, o.window, "dialog-dont-ask"));
        assert_eq!(
            crate::git_panel::tests::label(cx, o.window, "dialog-confirm"),
            "Restart"
        );
        // Cancel keeps everything, and the update stays ready.
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        assert!(modes(&started).is_empty());
        assert!(live(cx, &o, &one) && ready(cx));
        cx.update(restart_for_update);
        cx.run_until_parked();
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(modes(&started), [ApplyMode::Restart]);
    }

    #[gpui_kit::test]
    fn a_restart_asks_about_unsaved_files_first(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        modify(cx, &o, "a.rs");
        let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        cx.update(restart_for_update);
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog-discard"));
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        assert!(modes(&started).is_empty());
        cx.update(restart_for_update);
        cx.run_until_parked();
        crate::git_panel::tests::click(cx, o.window, "dialog-discard");
        cx.run_until_parked();
        assert_eq!(modes(&started), [ApplyMode::Restart]);
    }

    #[gpui_kit::test]
    fn a_quit_applies_the_ready_update_whatever_the_switch_says(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        // The switch only gates the checks: a ready update is one the user
        // asked for with Update (`047`).
        o.shell.update(cx, |shell, _| {
            shell
                .settings
                .write(
                    coris_settings::Scope::User,
                    "updates.auto_check",
                    false.into(),
                )
                .unwrap();
        });
        cx.update(quit);
        cx.run_until_parked();
        assert_eq!(
            crate::git_panel::tests::label(cx, o.window, "dialog-confirm"),
            "Quit"
        );
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(modes(&started), [ApplyMode::Quit]);

        // Also with no window open.
        gpui_kit::AppContext::update_window(cx, o.window.into(), |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
        cx.update(quit);
        assert_eq!(modes(&started), [ApplyMode::Quit, ApplyMode::Quit]);
    }

    #[gpui_kit::test]
    fn a_ready_update_shows_restart_in_every_title_bar_and_no_banner(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        assert!(!present(cx, o1.window, "title-update"));
        let started = crate::update_model::tests::ready_to_install(cx, &o1.proj().join(".."));
        cx.run_until_parked();
        for o in [&o1, &o2] {
            assert_eq!(
                crate::git_panel::tests::label(cx, o.window, "title-update"),
                "Restart to Update"
            );
            assert!(!present(cx, o.window, "banner-update"));
        }
        assert_eq!(
            cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).hint()),
            "Coris 1.1.0 is ready"
        );
        assert!(ready(cx));
        assert!(modes(&started).is_empty());
    }

    #[gpui_kit::test]
    fn restart_to_update_in_the_title_bar_restarts(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        cx.run_until_parked();
        crate::git_panel::tests::click(cx, o.window, "title-update");
        cx.run_until_parked();
        assert_eq!(modes(&started), [ApplyMode::Restart]);
    }

    /// Adds `other` to the window of `o`: an Untitled workspace (`060`).
    fn make_untitled(cx: &mut TestAppContext, o: &Opened) -> Workspace {
        let other = o.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        with(cx, o.window, |w, cx| {
            o.shell.update(cx, |s, cx| s.add_folder(other, w, cx))
        });
        cx.run_until_parked();
        let workspace = cx.update(|cx| o.shell.read(cx).workspace.clone());
        assert!(workspace.untitled);
        workspace
    }

    #[gpui_kit::test]
    fn closing_an_untitled_workspace_asks_and_dont_save_forgets_it(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", |_| {});
        let id = start(cx, &o, "");
        wait_idle(cx, &o, &id);
        let alone = key_of(cx, &o);
        let workspace = make_untitled(cx, &o);
        let (key, file) = (workspace.key().unwrap(), workspace.file.unwrap());
        let state = cx.update(|cx| o.shell.read(cx).state.clone());
        modify(cx, &o, "a.rs");

        // The file and the running session first; Cancel at the last
        // question keeps everything.
        dispatch(cx, &o, crate::menus::CloseWindow);
        crate::git_panel::tests::click(cx, o.window, "dialog-discard");
        assert!(!present(cx, o.window, "dialog-discard"));
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        assert!(present(cx, o.window, "dialog-discard"));
        crate::git_panel::tests::click(cx, o.window, "dialog-cancel");
        assert_eq!(count(cx), 1);
        assert!(file.exists() && live(cx, &o, &id));

        dispatch(cx, &o, crate::menus::CloseWindow);
        crate::git_panel::tests::click(cx, o.window, "dialog-discard");
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        crate::git_panel::tests::click(cx, o.window, "dialog-discard");
        assert_eq!(count(cx), 0);
        assert!(!file.exists());
        // A save that was still to come finds nothing to write to.
        flush(cx, &o);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(5));
        cx.run_until_parked();
        assert!(state.load_sessions(&key).unwrap().is_empty());
        assert!(state.load_layout(&key).unwrap().is_none());
        assert_eq!(state.load_sessions(&alone).unwrap().len(), 1);
    }

    #[gpui_kit::test]
    fn the_close_button_asks_and_save_closes_once_the_file_is_written(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let o = open_with(cx, Script::new(), "", |_| {});
        let untitled = make_untitled(cx, &o).file.unwrap();
        let close = |cx: &mut TestAppContext| {
            let now = with(cx, o.window, |w, cx| {
                o.shell.update(cx, |s, cx| s.close_requested(w, cx))
            });
            cx.run_until_parked();
            assert!(!now, "asks first");
            assert!(present(cx, o.window, "dialog-discard"));
        };
        close(cx);
        with(cx, o.window, |w, cx| w.press("escape", cx));
        cx.run_until_parked();
        assert_eq!(count(cx), 1);

        // No file picked, or one that cannot be written: the window stays.
        let missing = o.dir.path().join("missing/team");
        for answer in [None, Some(missing)] {
            close(cx);
            crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
            cx.simulate_new_path_selection(move |_| answer);
            cx.run_until_parked();
            assert_eq!(count(cx), 1);
            assert!(untitled.exists());
        }

        close(cx);
        crate::git_panel::tests::click(cx, o.window, "dialog-confirm");
        let file = o.dir.path().join("team.coris-workspace");
        let picked = file.clone();
        cx.simulate_new_path_selection(move |_| Some(picked));
        cx.run_until_parked();
        assert_eq!(count(cx), 0);
        assert!(file.exists() && !untitled.exists());
    }

    #[gpui_kit::test]
    fn quitting_keeps_untitled_workspaces_and_asks_nothing_about_them(cx: &mut TestAppContext) {
        let o1 = open_with(cx, Script::new(), "", |_| {});
        let o2 = open_second_with(cx, &o1, Script::new());
        let keys = [&o1, &o2].map(|o| {
            let workspace = make_untitled(cx, o);
            (workspace.key().unwrap(), workspace.file.unwrap())
        });
        let state = cx.update(|cx| o1.shell.read(cx).state.clone());
        cx.update(quit);
        cx.run_until_parked();
        // "Quit Coris?", as ever, and no other question.
        let n = asking(cx, &[&o1, &o2]);
        let asked = [&o1, &o2][n];
        assert!(!present(cx, asked.window, "dialog-discard"));
        crate::git_panel::tests::click(cx, asked.window, "dialog-confirm");
        cx.run_until_parked();
        let rows = state.open_windows().unwrap();
        assert_eq!(rows.len(), 2);
        for (row, (key, file)) in rows.iter().zip(&keys) {
            assert_eq!(&row.key, key);
            assert!(file.exists());
            assert!(state.load_layout(key).unwrap().is_some());
        }
    }

    /// US3.3 and R10: what ends every session of a window gives the number
    /// of tasks, also when no turn runs.
    #[gpui_kit::test]
    fn leaving_coris_gives_the_number_of_tasks(cx: &mut TestAppContext) {
        use crate::git_panel::tests::{click, label};
        let agent = "1 agent session is running and will be stopped.";
        let cases = [
            ((false, false), agent),
            ((true, false), agent),
            ((false, true), "1 background task runs and will stop."),
            (
                (true, true),
                "1 session is working and 1 background task runs. Both will stop.",
            ),
        ];
        for ((turn, task), text) in cases {
            let mut steps = Vec::new();
            if task {
                steps.push(Step::in_background("t", "pnpm dev"));
                steps.push(Step::background(&["t"]));
            }
            if turn {
                steps.push(Step::WaitCancel);
            }
            let mut script = Script::new().on_prompt("*", steps);
            script.v2 = true;
            let o = open_with(cx, script, "", |_| {});
            let id = start(cx, &o, "go");
            let sessions = agents(cx, &o);
            wait_until(cx, "the work", |cx| {
                let live = state(cx, &o, &id).is_live_turn();
                let tasks = cx.update(|cx| sessions.read(cx).task_count());
                live == turn && tasks == usize::from(task)
            });
            let started = crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
            let next = o.dir.path().join("next");
            std::fs::create_dir_all(&next).unwrap();
            type Leave<'a> = Box<dyn Fn(&mut TestAppContext) + 'a>;
            let shell = |cx: &mut TestAppContext,
                         f: &dyn Fn(&mut Shell, &mut Window, &mut gpui_kit::Context<Shell>)| {
                with(cx, o.window, |w, cx| o.shell.update(cx, |s, cx| f(s, w, cx)));
            };
            let leave: [Leave; 4] = [
                Box::new(|cx| cx.update(quit)),
                Box::new(|cx| cx.update(restart_for_update)),
                Box::new(|cx| shell(cx, &|s, w, cx| s.close_window(w, cx))),
                Box::new(|cx| shell(cx, &|s, w, cx| s.open_path_or_notify(&next, w, cx))),
            ];
            for (n, leave) in leave.iter().enumerate() {
                leave(cx);
                cx.run_until_parked();
                assert!(present(cx, o.window, "dialog-confirm"), "{n} {turn} {task}");
                // A restart says first what it installs.
                let shown = label(cx, o.window, "dialog-text");
                assert!(shown.ends_with(text), "{n}: {shown}");
                click(cx, o.window, "dialog-cancel");
                cx.run_until_parked();
                assert!(!present(cx, o.window, "dialog-confirm"));
                assert!(live(cx, &o, &id));
                assert_eq!(state(cx, &o, &id).is_live_turn(), turn);
                let tasks = cx.update(|cx| sessions.read(cx).task_count());
                assert_eq!(tasks, usize::from(task));
            }
            assert!(modes(&started).is_empty());

            // US3.5: saved with the time they stopped at.
            let (state, key) = (
                cx.update(|cx| o.shell.read(cx).state.clone()),
                key_of(cx, &o),
            );
            leave[0](cx);
            cx.run_until_parked();
            click(cx, o.window, "dialog-confirm");
            cx.run_until_parked();
            let saved = state.load_sessions(&key).unwrap();
            let json = format!("{saved:?}");
            assert_eq!(json.contains("CorisClosed"), task, "{json}");
            return_to_no_window(cx, &o);
        }
    }

    fn return_to_no_window(cx: &mut TestAppContext, o: &Opened) {
        let window = o.window.into();
        let _ = gpui_kit::AppContext::update_window(cx, window, |_, w, _| w.remove_window());
        cx.run_until_parked();
    }
}
