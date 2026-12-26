//! The one model of the built-in agents' adapters (`061`): it asks the npm
//! registry for newer releases (on its own while "Check for updates
//! automatically" is on, and on "Check now"), installs one after the user
//! confirmed it, and deletes the versions no process uses. What is
//! installed, offered and deleted is decided in `coris_agent::adapters`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use coris_agent::adapters::{self, AdapterInfo, AdapterState, Version};
use coris_agent::builtin_agents;
use coris_workspace::StateStore;
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task, Window};

use crate::agent_sessions::AgentSessions;
use crate::dialog;
use crate::windows::Windows;

/// The first automatic check, after the start settles.
const FIRST_CHECK: Duration = Duration::from_secs(10);
/// How often the model looks whether a check is due.
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Asks for a package's newest release; replaced in tests.
pub type LatestSource = Arc<dyn Fn(&str) -> Result<Option<Version>, String> + Send + Sync>;

/// An install, for every window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Install {
    Running(Version),
    Failed { version: Version, error: String },
}

pub(crate) struct AdapterUpdates {
    store: Rc<StateStore>,
    agents_dir: PathBuf,
    states: BTreeMap<String, AdapterState>,
    installs: BTreeMap<String, Install>,
    pub checking: bool,
    /// Why the last "Check now" got no answer.
    pub check_error: Option<String>,
    pub(crate) source: LatestSource,
}

struct Adapters(Entity<AdapterUpdates>);

impl Global for Adapters {}

impl AdapterUpdates {
    /// Creates the model and its global, before any window. `automatic`
    /// starts the timer and deletes what the last run left; it is off for a
    /// source build, which may share the folder with an installed Coris at
    /// work, and in tests.
    pub fn install_global(
        store: Rc<StateStore>,
        agents_dir: PathBuf,
        automatic: bool,
        cx: &mut App,
    ) {
        let states = builtin_agents()
            .into_iter()
            .map(|a| {
                let state = store
                    .adapter_state(&a.id)
                    .and_then(|json| serde_json::from_str(&json).ok())
                    .unwrap_or_default();
                (a.id, state)
            })
            .collect();
        let model = cx.new(|cx| {
            let mut model = Self {
                store,
                agents_dir,
                states,
                installs: BTreeMap::new(),
                checking: false,
                check_error: None,
                source: Arc::new(adapters::fetch_latest),
            };
            if automatic {
                model.clean_at_start(cx);
                model.schedule(cx);
            }
            model
        });
        cx.set_global(Adapters(model));
    }

    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Adapters>().map(|a| a.0.clone())
    }

    /// The versions the user went back from, for the agents' lookup.
    pub fn declined(&self) -> BTreeMap<String, Version> {
        self.states
            .iter()
            .filter_map(|(id, s)| Some((id.clone(), s.declined.clone()?)))
            .collect()
    }

    pub fn install_of(&self, id: &str) -> Option<&Install> {
        self.installs.get(id)
    }

    /// The release to offer for `id`, whose adapter is `info`.
    pub fn offer(&self, id: &str, info: &AdapterInfo) -> Option<Version> {
        info.offer(self.states.get(id)?)
    }

    /// A newer release waits for the user, for the Agent picker.
    pub fn has_offer(id: &str, cx: &App) -> bool {
        let Some(model) = Self::global(cx) else {
            return false;
        };
        Windows::agents(cx).first().is_some_and(|agents| {
            agents
                .read(cx)
                .adapter(id)
                .is_some_and(|info| model.read(cx).offer(id, info).is_some())
        })
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut wait = FIRST_CHECK;
            loop {
                cx.background_executor().timer(wait).await;
                wait = LOOK_EVERY;
                let alive = this.update(cx, |model, cx| {
                    if crate::update_model::user_update_settings(cx).is_some_and(|s| s.auto_check) {
                        model.check(false, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Asks for the newest releases in the background. `manual` is "Check
    /// now": it asks for every built-in at once and says why it failed; the
    /// automatic check asks once a day, where Coris could install one.
    pub fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        let Some(agents) = Windows::agents(cx).into_iter().next() else {
            return;
        };
        let now = crate::agent_sessions::now_ms() as i64;
        let wanted: Vec<(String, String)> = agents
            .read(cx)
            .adapters()
            .iter()
            .filter(|(id, info)| {
                manual
                    || info.current().is_some()
                        && self
                            .states
                            .get(*id)
                            .is_none_or(|s| adapters::check_due(s, now))
            })
            .map(|(id, info)| (id.clone(), info.package.clone()))
            .collect();
        if wanted.is_empty() {
            return;
        }
        self.checking = true;
        self.check_error = None;
        let source = self.source.clone();
        let task = cx.background_executor().spawn(async move {
            wanted
                .into_iter()
                .map(|(id, package)| (id, source(&package)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let replies = task.await;
            this.update(cx, |model, cx| {
                model.checking = false;
                for (id, reply) in replies {
                    match reply {
                        Ok(latest) => {
                            let state = model.states.entry(id.clone()).or_default();
                            state.checked_at = Some(now);
                            state.latest = latest;
                            model.save(&id);
                        }
                        Err(error) if manual => model.check_error = Some(error),
                        Err(_) => {}
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn save(&self, id: &str) {
        let Some(state) = self.states.get(id) else {
            return;
        };
        // Not saved, it is asked again after the next start.
        if let Ok(json) = serde_json::to_string(state) {
            let _ = self.store.save_adapter_state(id, &json);
        }
    }

    /// Installs `version` of `id`'s adapter, on the user's click only, and
    /// uses it from the next start of the agent's process. `leaving` is the
    /// newer version the user goes back from; it is declined once the
    /// install succeeded. None when an install of `id` runs already.
    pub fn install(
        &mut self,
        id: &str,
        version: Version,
        leaving: Option<Version>,
        agents: &Entity<AgentSessions>,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<(), String>>> {
        if matches!(self.installs.get(id), Some(Install::Running(_))) {
            return None;
        }
        let job = agents.read(cx).install_job(id, &version)?;
        self.installs
            .insert(id.to_owned(), Install::Running(version.clone()));
        cx.notify();
        let id = id.to_owned();
        let job = cx.background_executor().spawn(async move { job() });
        Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |model, cx| {
                match &result {
                    Ok(()) => {
                        model.installs.remove(&id);
                        let state = model.states.entry(id.clone()).or_default();
                        if leaving.is_some() {
                            state.declined = leaving;
                        } else if state.declined.as_ref().is_some_and(|d| version >= *d) {
                            state.declined = None;
                        }
                        model.save(&id);
                        let declined = model.declined();
                        for agents in Windows::agents(cx) {
                            agents.update(cx, |a, cx| {
                                a.set_declined(declined.clone());
                                cx.notify();
                            });
                        }
                        model.sweep(cx);
                    }
                    Err(error) => {
                        let error = error.clone();
                        model
                            .installs
                            .insert(id, Install::Failed { version, error });
                    }
                }
                cx.notify();
            })
            .ok();
            result
        }))
    }

    /// Deletes the adapter versions that are neither the active one nor
    /// used by a running process of any window (FR-013).
    pub fn sweep(&mut self, cx: &mut Context<Self>) {
        let windows = Windows::agents(cx);
        let mut unused = Vec::new();
        for agent in builtin_agents() {
            let Some(recipe) = &agent.install else {
                continue;
            };
            let in_use: Vec<PathBuf> = windows
                .iter()
                .filter_map(|a| a.read(cx).managed_in_use(&agent.id))
                .collect();
            let declined = self.states.get(&agent.id).and_then(|s| s.declined.as_ref());
            unused.extend(adapters::retire(
                &self.agents_dir,
                &agent.id,
                recipe,
                declined,
                &in_use,
            ));
        }
        delete(unused, cx);
    }

    /// No process runs yet: what an earlier run left goes.
    fn clean_at_start(&mut self, cx: &mut Context<Self>) {
        let left = builtin_agents()
            .iter()
            .flat_map(|a| adapters::leftovers(&self.agents_dir, &a.id))
            .collect();
        delete(left, cx);
        self.sweep(cx);
    }
}

fn delete(folders: Vec<PathBuf>, cx: &App) {
    if folders.is_empty() {
        return;
    }
    cx.background_executor()
        .spawn(async move {
            for folder in folders {
                // What stays is tried again at the next start.
                let _ = std::fs::remove_dir_all(folder);
            }
        })
        .detach();
}

/// An agent's process ended: its adapter may be free to delete. Later, since
/// the caller is still being updated.
pub(crate) fn sweep_later(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(model) = AdapterUpdates::global(cx) {
            model.update(cx, |m, cx| m.sweep(cx));
        }
    });
}

/// Asks before `version` replaces the one in use; `back` is "Use pinned
/// version". Nothing is downloaded before Install (FR-003).
pub(crate) fn ask_install(
    id: &str,
    version: Version,
    back: bool,
    agents: &Entity<AgentSessions>,
    window: &mut Window,
    cx: &mut App,
) {
    let (name, info) = {
        let agents = agents.read(cx);
        let Some(info) = agents.adapter(id).cloned() else {
            return;
        };
        let name = agents
            .registry()
            .get(id)
            .map_or_else(|| id.to_owned(), |e| e.definition.name.clone());
        (name, info)
    };
    let Some(current) = info.current().cloned() else {
        return;
    };
    let (id, agents) = (id.to_owned(), agents.clone());
    dialog::confirm(
        dialog::Confirm {
            title: format!("Install the {name} adapter {version}?").into(),
            body: format!(
                "npm installs {}@{version} in place of {current}. A running session keeps the \
                 adapter it started with.",
                info.package
            )
            .into(),
            confirm: "Install".into(),
            dont_ask: false,
            on_confirm: Rc::new(move |_, _, cx| {
                let Some(model) = AdapterUpdates::global(cx) else {
                    return;
                };
                let leaving = back.then(|| current.clone());
                let task = model.update(cx, |m, cx| {
                    m.install(&id, version.clone(), leaving, &agents, cx)
                });
                if let Some(task) = task {
                    task.detach();
                }
            }),
        },
        window,
        cx,
    );
}

impl crate::Shell {
    /// "Use pinned version" on a session that failed to start (US2.3).
    pub(crate) fn use_pinned_adapter(
        &mut self,
        session: &coris_agent::SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.clone();
        let found = agents.read(cx).session(session).and_then(|s| {
            let id = s.info.agent_id.clone();
            let pin = agents.read(cx).adapter(&id)?.pin.clone();
            Some((id, pin))
        });
        if let Some((id, pin)) = found {
            ask_install(&id, pin, true, &agents, window, cx);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use coris_agent::testing::{Script, fake_adapter};
    use coris_agent::{Command, InstallRecipe};
    use coris_settings::Scope;
    use gpui_kit::TestAppContext;
    use gpui_kit::WindowHandle;
    use gpui_kit::component::Root;

    use super::*;
    use crate::Shell;
    use crate::agent_sessions::Starter;
    use crate::git_panel::tests::{click, label, present};
    use crate::tests::{open_boot, open_second};

    const ID: &str = "claude-code";
    const NEW: &str = "99.0.0";

    struct Opened {
        window: WindowHandle<Root>,
        shell: Entity<Shell>,
        dir: PathBuf,
        /// The packages asked for, in order.
        asked: Arc<Mutex<Vec<String>>>,
        /// The versions npm was run for.
        installed: Rc<std::cell::RefCell<Vec<String>>>,
    }

    fn recipe() -> InstallRecipe {
        builtin_agents()[0].install.clone().unwrap()
    }

    fn pin() -> String {
        recipe().version
    }

    impl Opened {
        fn adapter_dir(&self, version: &str) -> PathBuf {
            self.agents_dir().join(ID).join(version)
        }

        fn agents_dir(&self) -> PathBuf {
            self.dir.join("agents")
        }
    }

    /// A window whose agents dir holds `versions`, with `npm` on `PATH` and
    /// a registry that answers `latest`.
    fn open(cx: &mut TestAppContext, versions: &[&str], latest: Result<&str, &str>) -> Opened {
        let dir = tempfile::tempdir().unwrap().keep();
        let folder = dir.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        for version in versions {
            fake_adapter(
                &dir.join("agents").join(ID).join(version),
                &recipe(),
                version,
            );
        }
        let boot = crate::Boot::for_test(coris_workspace::Workspace::single(folder), &dir);
        let (window, shell) = open_boot(cx, 1440., 900., boot);
        let mut o = Opened {
            window,
            shell: shell.clone(),
            dir,
            asked: Default::default(),
            installed: Default::default(),
        };
        prepare(cx, &mut o, &shell);
        reply(cx, &o, latest);
        o
    }

    /// Gives the window of `shell` a `PATH` with npm, and the fake install.
    fn prepare(cx: &mut TestAppContext, o: &mut Opened, shell: &Entity<Shell>) {
        let bin = o.dir.join("bin");
        exe(&bin, "npm");
        let installed = o.installed.clone();
        cx.update(|cx| {
            let agents = shell.read(cx).agents.clone();
            agents.update(cx, |a, _| {
                a.installer = Rc::new(move |recipe, version, into| {
                    installed.borrow_mut().push(version.to_string());
                    // What npm leaves appears when the command runs.
                    let made = tempfile::tempdir().unwrap().keep();
                    fake_adapter(&made, recipe, &version.to_string());
                    let from = format!("{}/.", made.display());
                    Command::new("/bin/cp", &["-R", &from, into.to_str().unwrap()])
                });
                a.starter = Starter::Fake(Rc::new(|_| Script::new()));
                a.set_env(vec![("PATH".into(), bin.into_os_string())]);
            })
        });
        cx.run_until_parked();
    }

    fn exe(dir: &Path, name: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn model(cx: &mut TestAppContext) -> Entity<AdapterUpdates> {
        cx.update(|cx| AdapterUpdates::global(cx).unwrap())
    }

    fn reply(cx: &mut TestAppContext, o: &Opened, latest: Result<&str, &str>) {
        let latest = latest
            .map(|v| Some(v.parse().unwrap()))
            .map_err(str::to_owned);
        let asked = o.asked.clone();
        model(cx).update(cx, |m, _| {
            m.source = Arc::new(move |package| {
                asked.lock().unwrap().push(package.to_owned());
                latest.clone()
            })
        });
    }

    fn check(cx: &mut TestAppContext, manual: bool) {
        model(cx).update(cx, |m, cx| m.check(manual, cx));
        cx.run_until_parked();
    }

    fn agents(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Entity<AgentSessions> {
        cx.update(|cx| shell.read(cx).agents.clone())
    }

    /// The version `shell`'s window starts next, when Coris installed it.
    fn in_use_next(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<String> {
        let agents = agents(cx, shell);
        cx.update(|cx| match &agents.read(cx).adapter(ID)?.source {
            adapters::AdapterSource::Managed(v) => Some(v.to_string()),
            _ => None,
        })
    }

    fn start_process(cx: &mut TestAppContext, shell: &Entity<Shell>, folder: &Path) {
        agents(cx, shell).update(cx, |a, cx| a.warm_up(ID, folder, Vec::new(), cx));
        cx.run_until_parked();
    }

    fn stop_process(cx: &mut TestAppContext, shell: &Entity<Shell>) {
        agents(cx, shell).update(cx, |a, cx| a.stop_idle(Duration::ZERO, cx));
        cx.run_until_parked();
    }

    fn settings(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
    }

    fn line(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "adapter-claude-code")
    }

    fn auto_check(cx: &mut TestAppContext, o: &Opened, on: bool) {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.settings
                    .write(Scope::User, "updates.auto_check", on.into())
                    .unwrap()
            })
        });
    }

    fn tick(cx: &mut TestAppContext, time: Duration) {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn an_update_is_installed_after_the_confirmation_only(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        settings(cx, &o);
        let current = format!("Installed by Coris \u{b7} {}", pin());
        assert_eq!(line(cx, &o), current);
        assert!(!present(cx, o.window, "adapter-claude-code-update"));

        click(cx, o.window, "adapters-check");
        assert_eq!(o.asked.lock().unwrap().len(), 2, "both built-ins");
        assert_eq!(line(cx, &o), format!("{current} \u{b7} {NEW} available"));
        click(cx, o.window, "adapter-claude-code-update");
        click(cx, o.window, "dialog-cancel");
        assert!(o.installed.borrow().is_empty());

        click(cx, o.window, "adapter-claude-code-update");
        // Another release meanwhile: the one shown is installed.
        reply(cx, &o, Ok("100.0.0"));
        check(cx, true);
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(*o.installed.borrow(), [NEW]);
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some(NEW));
        // No process used the old one.
        assert!(!o.adapter_dir(&pin()).exists());
    }

    #[gpui_kit::test]
    fn an_agent_fetched_with_npx_can_be_updated(cx: &mut TestAppContext) {
        let o = open(cx, &[], Ok(NEW));
        exe(&o.dir.join("bin"), "npx");
        agents(cx, &o.shell).update(cx, |a, _| a.rebuild_registry());
        settings(cx, &o);
        assert_eq!(line(cx, &o), format!("Fetched with npx \u{b7} {}", pin()));
        click(cx, o.window, "adapters-check");
        click(cx, o.window, "adapter-claude-code-update");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some(NEW));
        // Going back installs the pin.
        click(cx, o.window, "adapter-claude-code-pinned");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell), Some(pin()));
    }

    #[gpui_kit::test]
    fn a_version_in_use_stays_until_its_process_ends(cx: &mut TestAppContext) {
        let mut o = open(cx, &[&pin()], Ok(NEW));
        let other = o.dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let (_, second) = open_second(
            cx,
            &o.shell,
            coris_workspace::Workspace::single(other.clone()),
            &o.dir.clone(),
        );
        prepare(cx, &mut o, &second);
        start_process(cx, &second, &other);
        settings(cx, &o);
        check(cx, true);
        let first = agents(cx, &o.shell);
        model(cx).update(cx, |m, cx| {
            let task = m.install(ID, NEW.parse().unwrap(), None, &first, cx);
            // One install at a time, for every window.
            assert!(
                m.install(ID, NEW.parse().unwrap(), None, &first, cx)
                    .is_none()
            );
            task.unwrap().detach();
        });
        cx.run_until_parked();
        for shell in [&o.shell, &second] {
            assert_eq!(in_use_next(cx, shell).as_deref(), Some(NEW));
        }
        assert!(cx.update(|cx| second.read(cx).agents.read(cx).is_running(ID)));
        assert!(o.adapter_dir(&pin()).exists());
        assert!(line(cx, &o).ends_with("Used from the next session"));
        stop_process(cx, &second);
        assert!(!o.adapter_dir(&pin()).exists());
        assert_eq!(line(cx, &o), format!("Installed by Coris \u{b7} {NEW}"));
    }

    #[gpui_kit::test]
    fn a_failed_install_keeps_the_version_and_says_why(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        agents(cx, &o.shell).update(cx, |a, _| {
            a.installer =
                Rc::new(|_, _, _| Command::new("/bin/sh", &["-c", "echo npm ERR! 404; exit 1"]))
        });
        settings(cx, &o);
        click(cx, o.window, "adapters-check");
        click(cx, o.window, "adapter-claude-code-update");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        let error = label(cx, o.window, "adapter-claude-code-error");
        assert!(error.contains("npm ERR! 404"), "{error}");
        assert_eq!(in_use_next(cx, &o.shell), Some(pin()));
        assert!(present(cx, o.window, "adapter-claude-code-update"));
    }

    #[gpui_kit::test]
    fn without_npm_there_is_no_update(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        agents(cx, &o.shell).update(cx, |a, _| a.set_env(vec![("PATH".into(), "".into())]));
        settings(cx, &o);
        click(cx, o.window, "adapters-check");
        assert!(line(cx, &o).ends_with("npm not found"), "{}", line(cx, &o));
        click(cx, o.window, "adapter-claude-code-update");
        assert!(!present(cx, o.window, "dialog-confirm"));
    }

    #[gpui_kit::test]
    fn going_back_declines_the_newer_version(cx: &mut TestAppContext) {
        let o = open(cx, &[NEW], Ok(NEW));
        settings(cx, &o);
        check(cx, true);
        click(cx, o.window, "adapter-claude-code-pinned");
        click(cx, o.window, "dialog-cancel");
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some(NEW));

        // An install that fails changes nothing.
        let works = agents(cx, &o.shell).update(cx, |a, _| {
            std::mem::replace(
                &mut a.installer,
                Rc::new(|_, _, _| Command::new("/bin/sh", &["-c", "exit 1"])),
            )
        });
        click(cx, o.window, "adapter-claude-code-pinned");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some(NEW));

        agents(cx, &o.shell).update(cx, |a, _| a.installer = works);
        click(cx, o.window, "adapter-claude-code-pinned");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell), Some(pin()));
        assert!(!o.adapter_dir(NEW).exists());
        assert!(!present(cx, o.window, "adapter-claude-code-pinned"));
        // It is not offered again, a later one is.
        check(cx, true);
        assert!(!present(cx, o.window, "adapter-claude-code-update"));
        // The choice is kept over a restart.
        let store = cx.update(|cx| o.shell.read(cx).state.clone());
        let saved: AdapterState = serde_json::from_str(&store.adapter_state(ID).unwrap()).unwrap();
        assert_eq!(saved.declined, Some(NEW.parse().unwrap()));
        reply(cx, &o, Ok("99.0.1"));
        check(cx, true);
        click(cx, o.window, "adapter-claude-code-update");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some("99.0.1"));
        assert!(model(cx).read_with(cx, |m, _| m.declined().is_empty()));
    }

    #[gpui_kit::test]
    fn check_now_says_why_it_failed_and_keeps_the_last_answer(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        settings(cx, &o);
        check(cx, true);
        reply(cx, &o, Err("no network"));
        check(cx, false);
        assert!(!present(cx, o.window, "adapters-check-error"));
        check(cx, true);
        let error = label(cx, o.window, "adapters-check-error");
        assert!(error.contains("no network"), "{error}");
        assert!(present(cx, o.window, "adapter-claude-code-update"));
    }

    #[gpui_kit::test]
    fn the_automatic_check_follows_the_switch_once_a_day(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Err("no network"));
        auto_check(cx, &o, false);
        model(cx).update(cx, |m, cx| m.schedule(cx));
        tick(cx, FIRST_CHECK);
        assert!(o.asked.lock().unwrap().is_empty());
        auto_check(cx, &o, true);
        tick(cx, LOOK_EVERY);
        // Codex is missing here: there is nothing to update.
        assert_eq!(*o.asked.lock().unwrap(), [recipe().npm_package]);
        // No answer: it is asked again. An answer holds for a day.
        reply(cx, &o, Ok(NEW));
        tick(cx, LOOK_EVERY);
        assert_eq!(o.asked.lock().unwrap().len(), 2);
        tick(cx, LOOK_EVERY);
        assert_eq!(o.asked.lock().unwrap().len(), 2);
    }

    #[gpui_kit::test]
    fn a_users_own_adapter_is_shown_and_left_alone(cx: &mut TestAppContext) {
        let o = open(cx, &[], Ok(NEW));
        exe(&o.dir.join("bin"), "claude-agent-acp");
        agents(cx, &o.shell).update(cx, |a, _| a.rebuild_registry());
        settings(cx, &o);
        check(cx, false);
        assert!(o.asked.lock().unwrap().is_empty());
        click(cx, o.window, "adapters-check");
        assert_eq!(line(cx, &o), "On your search path");
        assert!(!present(cx, o.window, "adapter-claude-code-update"));
        // One that replaces the built-in is not Coris's to name.
        let user = serde_json::from_value(serde_json::json!({
            ID: { "name": "Mine", "acp": { "program": "/bin/sh" } }
        }))
        .unwrap();
        agents(cx, &o.shell).update(cx, |a, _| a.set_user_agents(user));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "adapter-claude-code"));
        o.asked.lock().unwrap().clear();
        check(cx, true);
        assert_eq!(o.asked.lock().unwrap().len(), 1, "Codex only");
    }

    #[gpui_kit::test]
    fn an_old_version_on_path_is_named(cx: &mut TestAppContext) {
        let o = open(cx, &[], Ok(NEW));
        let prefix = o.dir.join("lib");
        fake_adapter(&prefix, &recipe(), "0.0.1");
        let main = prefix
            .join("node_modules")
            .join(recipe().npm_package)
            .join("index.js");
        exe(main.parent().unwrap(), "index.js");
        std::os::unix::fs::symlink(&main, o.dir.join("bin/claude-agent-acp")).unwrap();
        agents(cx, &o.shell).update(cx, |a, _| a.rebuild_registry());
        settings(cx, &o);
        assert_eq!(
            line(cx, &o),
            format!(
                "On your search path \u{b7} 0.0.1 \u{b7} Older than the version Coris pins ({})",
                pin()
            )
        );
    }

    #[gpui_kit::test]
    fn the_agent_picker_marks_an_update(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        click(cx, o.window, "new-session");
        click(cx, o.window, "draft-agent");
        assert!(!present(cx, o.window, "draft-agent-claude-code-update"));
        check(cx, true);
        assert!(present(cx, o.window, "draft-agent-claude-code-update"));
    }

    #[gpui_kit::test]
    fn the_start_deletes_what_was_left(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin(), NEW], Ok(NEW));
        let part = o.adapter_dir(".100.0.0.part");
        std::fs::create_dir_all(&part).unwrap();
        model(cx).update(cx, |m, cx| m.clean_at_start(cx));
        cx.run_until_parked();
        assert!(!part.exists());
        assert!(!o.adapter_dir(&pin()).exists());
        assert!(o.adapter_dir(NEW).exists());
    }

    /// Opens a session of Claude Code in the window's folder.
    fn start_session(cx: &mut TestAppContext, o: &Opened, task: &str) -> coris_agent::SessionId {
        let folder = o.dir.join("project");
        let agents = agents(cx, &o.shell);
        let id = cx
            .update_window(o.window.into(), |_, window, cx| {
                let composer =
                    cx.new(|cx| gpui_kit::component::input::TextareaState::new(window, cx));
                let start = crate::agent_sessions::StartSession {
                    agent_id: ID.into(),
                    folder: folder.clone(),
                    workdir: coris_agent::SessionWorkdir::Project(folder),
                    run_mode: coris_agent::RunMode::Chat,
                    task: task.to_owned(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
                    .unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        id
    }

    /// The session shows that it could not start.
    fn fail(cx: &mut TestAppContext, o: &Opened, id: coris_agent::SessionId) {
        let agents = agents(cx, &o.shell);
        let notice = coris_agent::Entry::Notice(coris_agent::Notice::Failed {
            reason: "exited".into(),
            stderr_hint: None,
        });
        let changes = vec![(coris_agent::Change::Appended(0), notice)];
        agents.update(cx, |a, cx| {
            let event = coris_agent::SessionEvent::Conversation(changes);
            a.on_event(
                ID,
                0,
                coris_agent::AgentEvent::Session { session: id, event },
                cx,
            );
            cx.notify();
        });
        click(cx, o.window, "center-tab-Chat");
    }

    #[gpui_kit::test]
    fn a_failed_start_offers_the_way_back(cx: &mut TestAppContext) {
        let o = open(cx, &[NEW], Ok(NEW));
        let id = start_session(cx, &o, "");
        fail(cx, &o, id);
        click(cx, o.window, "notice-pinned-0");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell), Some(pin()));
        // At the pin there is nothing to go back to, nor with the option of
        // `062` off.
        assert!(!present(cx, o.window, "notice-own-claude-0"));
        assert!(present(cx, o.window, "notice-retry-0"));
        assert!(!present(cx, o.window, "notice-pinned-0"));
    }

    const CLAUDE: &str = coris_agent::CLAUDE_EXECUTABLE;

    /// Counts the processes started, by the `claude` each was given.
    fn count_starts(
        cx: &mut TestAppContext,
        o: &Opened,
        script: Script,
    ) -> Rc<std::cell::RefCell<Vec<Option<String>>>> {
        let started: Rc<std::cell::RefCell<Vec<Option<String>>>> = Default::default();
        let seen = started.clone();
        agents(cx, &o.shell).update(cx, |a, _| {
            a.starter = Starter::Fake(Rc::new(move |agent| {
                seen.borrow_mut().push(agent.env.get(CLAUDE).cloned());
                script.clone()
            }))
        });
        started
    }

    fn settle(cx: &mut TestAppContext, o: &Opened, id: &coris_agent::SessionId, what: &str) {
        let agents = agents(cx, &o.shell);
        crate::agent_sessions::window_tests::wait_until(cx, what, |cx| {
            cx.update(|cx| {
                let state = &agents.read(cx).session(id).unwrap().info.state;
                format!("{state:?}") == what
            })
        });
    }

    #[gpui_kit::test]
    fn the_installed_claude_is_used_from_the_next_session(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        exe(&o.dir.join("bin"), "claude");
        let claude = o.dir.join("bin/claude").display().to_string();
        let started = count_starts(cx, &o, Script::new().supports_load(true, Vec::new()));
        let first = start_session(cx, &o, "");
        settle(cx, &o, &first, "Idle");
        assert_eq!(*started.borrow(), [None]);

        settings(cx, &o);
        assert_eq!(label(cx, o.window, "installed-claude"), "Off");
        click(cx, o.window, "installed-claude");
        assert_eq!(label(cx, o.window, "installed-claude"), "On");
        assert_eq!(label(cx, o.window, "installed-claude-text"), claude);
        assert!(line(cx, &o).ends_with("Used from the next session"));

        // Nothing is at work: a new session gets a new process.
        let second = start_session(cx, &o, "");
        settle(cx, &o, &second, "Idle");
        assert_eq!(*started.borrow(), [None, Some(claude.clone())]);
        assert!(!line(cx, &o).contains("next session"));
        let connected = |cx: &mut TestAppContext, id: &coris_agent::SessionId| {
            let agents = agents(cx, &o.shell);
            cx.update(|cx| agents.read(cx).session(id).unwrap().info.connected)
        };
        assert!(connected(cx, &second));
        assert!(!connected(cx, &first));
        // The other one opens again in the same process.
        let all = agents(cx, &o.shell);
        all.update(cx, |a, cx| a.reconnect(&first, false, cx).unwrap());
        settle(cx, &o, &first, "Idle");
        assert!(connected(cx, &first));
        assert_eq!(started.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn a_turn_at_work_keeps_its_process(cx: &mut TestAppContext) {
        use coris_agent::testing::Step;
        let o = open(cx, &[&pin()], Ok(NEW));
        exe(&o.dir.join("bin"), "claude");
        // Commands are refused, not asked for, in a restricted folder.
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                let root = s.workspace.projects[0].root.clone();
                s.state.set_trusted(&root, true).unwrap();
                s.refresh_policies(cx);
            })
        });
        let script = Script::new().on_prompt("*", vec![Step::ask_command("t1", "ls")]);
        let started = count_starts(cx, &o, script);
        let first = start_session(cx, &o, "go");
        settle(cx, &o, &first, "NeedsApproval");
        settings(cx, &o);
        click(cx, o.window, "installed-claude");
        let second = start_session(cx, &o, "");
        settle(cx, &o, &second, "Idle");
        assert_eq!(*started.borrow(), [None]);
        settle(cx, &o, &first, "NeedsApproval");
        assert!(line(cx, &o).ends_with("Used from the next session"));
    }

    /// `073` US3.4: the new version waits for the background tasks, also
    /// when the user asked for it.
    #[gpui_kit::test]
    fn a_background_task_keeps_its_process(cx: &mut TestAppContext) {
        use coris_agent::testing::Step;
        let o = open(cx, &[&pin()], Ok(NEW));
        let mut script = Script::new().supports_load(true, Vec::new()).on_prompt(
            "*",
            vec![
                Step::in_background("t", "pnpm dev"),
                Step::background(&["t"]),
            ],
        );
        script.v2 = true;
        let started = count_starts(cx, &o, script);
        let first = start_session(cx, &o, "go");
        let all = agents(cx, &o.shell);
        let tasks = |cx: &mut TestAppContext| cx.update(|cx| all.read(cx).task_count());
        crate::agent_sessions::window_tests::wait_until(cx, "the task", |cx| tasks(cx) == 1);
        settle(cx, &o, &first, "Idle");
        settings(cx, &o);
        click(cx, o.window, "adapters-check");
        click(cx, o.window, "adapter-claude-code-update");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(in_use_next(cx, &o.shell).as_deref(), Some(NEW));
        let second = start_session(cx, &o, "");
        settle(cx, &o, &second, "Idle");
        assert_eq!((started.borrow().len(), tasks(cx)), (1, 1));

        // It ends: the next session starts the new version.
        cx.update(|cx| {
            let all = all.read(cx);
            let task = all.session(&first).unwrap().tasks.running()[0].id.clone();
            all.stop_task(&first, &task);
        });
        crate::agent_sessions::window_tests::wait_until(cx, "the end", |cx| tasks(cx) == 0);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let third = start_session(cx, &o, "");
        settle(cx, &o, &third, "Idle");
        assert_eq!(started.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn without_claude_the_adapters_own_is_used(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        let started = count_starts(cx, &o, Script::new());
        settings(cx, &o);
        click(cx, o.window, "installed-claude");
        let text = label(cx, o.window, "installed-claude-text");
        assert!(text.starts_with("claude not found"), "{text}");
        let id = start_session(cx, &o, "");
        settle(cx, &o, &id, "Idle");
        assert_eq!(*started.borrow(), [None]);
    }

    #[gpui_kit::test]
    fn a_failed_session_goes_back_to_the_adapters_claude(cx: &mut TestAppContext) {
        let o = open(cx, &[&pin()], Ok(NEW));
        exe(&o.dir.join("bin"), "claude");
        let started = count_starts(cx, &o, Script::new());
        settings(cx, &o);
        click(cx, o.window, "installed-claude");
        let id = start_session(cx, &o, "");
        settle(cx, &o, &id, "Idle");
        fail(cx, &o, id.clone());
        click(cx, o.window, "notice-own-claude-0");
        settle(cx, &o, &id, "Idle");
        assert_eq!(started.borrow().len(), 2);
        assert_eq!(started.borrow()[1], None);
        assert!(!present(cx, o.window, "notice-own-claude-0"));
        settings(cx, &o);
        assert_eq!(label(cx, o.window, "installed-claude"), "Off");
    }
}
